import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

// public/guard.js run against a stand-in for the page: what it reloads, what it reads again, and when it draws.
const code = readFileSync(
  new URL("../../public/guard.js", import.meta.url),
  "utf8"
);

function page(kept: Record<string, string> | null = {}, links: any[] = []) {
  const heard: Record<string, ((event: any) => void)[]> = {};
  const fetched: string[] = [];
  const timers: (() => void)[] = [];
  const drawn: any[] = [];
  const element = () => {
    const made: any = {
      style: {},
      children: [] as any[],
      isConnected: false,
      attributes: {} as Record<string, string>,
    };
    made.setAttribute = (name: string, value: string) => {
      made.attributes[name] = value;
      return made.attributes[name];
    };
    made.append = (...nodes: any[]) => made.children.push(...nodes);
    made.addEventListener = (name: string, run: () => void) => {
      made[`on${name}`] = run;
      return made[`on${name}`];
    };
    made.focus = () => undefined;
    return made;
  };
  const state = { reloads: 0 };
  const window: any = {};
  const document = {
    addEventListener: (name: string, run: (event: any) => void) => {
      heard[name] ??= [];
      heard[name].push(run);
    },
    querySelectorAll: () => links,
    documentElement: {
      dataset: { theme: "dark" },
      append: (node: any) => {
        node.isConnected = true;
        return drawn.push(node);
      },
    },
    createElement: element,
  };
  const sessionStorage = {
    getItem: (key: string) => {
      if (!kept) {
        throw new Error("no storage");
      }
      return kept[key] ?? null;
    },
    setItem: (key: string, value: string) => {
      if (!kept) {
        throw new Error("no storage");
      }
      kept[key] = value;
    },
  };
  const location = {
    href: "https://zero.example/t/1",
    origin: "https://zero.example",
    reload: () => {
      state.reloads += 1;
    },
  };
  const fetch = (url: string) => {
    fetched.push(url);
    return Promise.resolve({});
  };
  const addEventListener = (name: string, run: (event: any) => void) => {
    heard[name] ??= [];
    heard[name].push(run);
  };
  new Function(
    "window",
    "document",
    "sessionStorage",
    "location",
    "fetch",
    "addEventListener",
    "setTimeout",
    "MutationObserver",
    code
  )(
    window,
    document,
    sessionStorage,
    location,
    fetch,
    addEventListener,
    (run: () => void) => timers.push(run),
    class {
      observed: unknown[] = [];
      observe(target: unknown) {
        this.observed.push(target);
      }
    }
  );
  const fire = (name: string, event: any) => {
    for (const run of heard[name]) {
      run(event);
    }
  };
  return { fire, fetched, drawn, state, window, kept };
}
const settle = () => new Promise((done) => setTimeout(done, 0));
const script = (src: string) => ({ target: { tagName: "SCRIPT", src } });

test("a script of the page's own that fails: the page and the file read again past the cache, then one reload", async () => {
  const p = page();
  p.fire("error", script("https://zero.example/assets/index-abc.js"));
  await settle();
  expect(p.fetched).toEqual([
    "https://zero.example/t/1",
    "https://zero.example/assets/index-abc.js",
  ]);
  expect(p.state.reloads).toBe(1);
  expect(p.drawn.length).toBe(0);
  // More failures on the same page change nothing: one act a page.
  p.fire("error", script("https://zero.example/assets/other.js"));
  await settle();
  expect(p.state.reloads).toBe(1);
});

test("a failure again within a minute of that reload draws the plain page, with Reload, and never reloads by itself", async () => {
  const p = page({ "zero.guard": String(Date.now() - 5000) });
  p.fire("error", {
    target: { tagName: "LINK", href: "/assets/styles-abc.css" },
  });
  await settle();
  expect(p.state.reloads).toBe(0);
  expect(p.drawn.length).toBe(1);
  const [title, words, button] = p.drawn[0].children;
  expect(title.textContent).toBe("Zero couldn't load this page");
  expect(words.textContent).toContain("Reload");
  expect(button.textContent).toBe("Reload");
  button.onclick();
  await settle();
  expect(p.state.reloads).toBe(1);
});

test("a browser that keeps nothing never reloads by itself: it draws the plain page at once", async () => {
  const p = page(null);
  p.fire("error", script("/assets/index-abc.js"));
  await settle();
  expect(p.state.reloads).toBe(0);
  expect(p.drawn.length).toBe(1);
});

test("only the page's own built files count: another site's script, an image, a plain error do nothing", async () => {
  const p = page();
  p.fire("error", script("https://other.example/assets/x.js"));
  p.fire("error", script("https://zero.example/theme.js"));
  p.fire("error", {
    target: { tagName: "IMG", src: "https://zero.example/assets/a.png" },
  });
  p.fire("error", { message: "ResizeObserver loop completed", target: {} });
  p.fire("unhandledrejection", {
    reason: new Error("Zero closed the connection"),
  });
  await settle();
  expect(p.state.reloads).toBe(0);
  expect(p.drawn.length).toBe(0);
});

test("a lazy chunk gone: Vite's event and an uncaught import both count, with the file they name", async () => {
  const a = page();
  a.fire("vite:preloadError", {
    payload: new Error(
      "Failed to fetch dynamically imported module: https://zero.example/assets/Later-1.js"
    ),
  });
  await settle();
  expect(a.fetched).toContain("https://zero.example/assets/Later-1.js");
  expect(a.state.reloads).toBe(1);
  const b = page();
  b.fire("unhandledrejection", {
    reason: new TypeError(
      "error loading dynamically imported module: https://zero.example/assets/Pads-2.js"
    ),
  });
  await settle();
  expect(b.state.reloads).toBe(1);
  expect(b.window.zeroGuard.missing("Importing a module script failed.")).toBe(
    true
  );
  expect(b.window.zeroGuard.missing("No such task")).toBe(false);
});

test("a stylesheet that loads with no rule in it (a missing one answered as HTML) counts; a real one doesn't", async () => {
  const p = page();
  p.fire("load", {
    target: {
      tagName: "LINK",
      rel: "stylesheet",
      href: "/assets/styles-1.css",
      sheet: { cssRules: { length: 412 } },
    },
  });
  p.fire("load", { target: {} });
  await settle();
  expect(p.state.reloads).toBe(0);
  p.fire("load", {
    target: {
      tagName: "LINK",
      rel: "stylesheet",
      href: "/assets/styles-1.css",
      sheet: { cssRules: { length: 0 } },
    },
  });
  await settle();
  expect(p.fetched).toContain("https://zero.example/assets/styles-1.css");
  expect(p.state.reloads).toBe(1);
});

test("a hollow stylesheet already in when the guard starts counts too (it comes first in the head)", async () => {
  const p = page({}, [
    {
      tagName: "LINK",
      rel: "stylesheet",
      href: "/assets/styles-1.css",
      sheet: { cssRules: { length: 0 } },
    },
  ]);
  await settle();
  expect(p.state.reloads).toBe(1);
});
