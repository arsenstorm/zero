import { describe, expect, test } from "bun:test";
import {
  asShown,
  linkOpens,
  linkShown,
  poller,
  type Server,
  serverNote,
  serversOf,
  serverTip,
  stateLook,
} from "./servers";

// A page's visibility, switched by hand.
function page(visible = true) {
  const doc = new EventTarget() as EventTarget & {
    visibilityState: DocumentVisibilityState;
  };
  doc.visibilityState = visible ? "visible" : "hidden";
  const show = (on: boolean) => {
    doc.visibilityState = on ? "visible" : "hidden";
    doc.dispatchEvent(new Event("visibilitychange"));
  };
  return { doc, show };
}

// A clock run by hand: `tick` fires every interval set.
function clock() {
  const live = new Map<number, () => void>();
  let next = 0;
  return {
    timers: {
      set: (f: () => void) => {
        next += 1;
        live.set(next, f);
        return next;
      },
      clear: (id: number) => live.delete(id),
    },
    tick: () => {
      for (const f of live.values()) {
        f();
      }
    },
    live: () => live.size,
  };
}

describe("the servers poll", () => {
  test("reads at once and every interval while viewed and visible", () => {
    const { doc } = page();
    const c = clock();
    let reads = 0;
    const poll = poller({
      read: () => {
        reads += 1;
      },
      doc,
      timers: c.timers,
    });
    expect(reads).toBe(0);
    const stop = poll.view();
    expect(reads).toBe(1);
    c.tick();
    c.tick();
    expect(reads).toBe(3);
    stop();
    c.tick();
    expect(reads).toBe(3);
    expect(c.live()).toBe(0);
  });

  test("stops while hidden and reads again as it shows", () => {
    const { doc, show } = page();
    const c = clock();
    let reads = 0;
    const poll = poller({
      read: () => {
        reads += 1;
      },
      doc,
      timers: c.timers,
    });
    poll.view();
    show(false);
    expect(c.live()).toBe(0);
    c.tick();
    expect(reads).toBe(1);
    show(true);
    expect(reads).toBe(2);
    expect(c.live()).toBe(1);
  });

  test("never starts while hidden", () => {
    const { doc } = page(false);
    const c = clock();
    let reads = 0;
    poller({
      read: () => {
        reads += 1;
      },
      doc,
      timers: c.timers,
    }).view();
    expect(reads).toBe(0);
    expect(c.live()).toBe(0);
  });

  test("runs once for many viewers, until the last goes", () => {
    const { doc, show } = page();
    const c = clock();
    let reads = 0;
    const poll = poller({
      read: () => {
        reads += 1;
      },
      doc,
      timers: c.timers,
    });
    const a = poll.view();
    const b = poll.view();
    expect(reads).toBe(1);
    expect(c.live()).toBe(1);
    a();
    expect(c.live()).toBe(1);
    b();
    expect(c.live()).toBe(0);
    // No viewer: showing the page again reads nothing.
    show(false);
    show(true);
    expect(reads).toBe(1);
  });
});

const server = (over: Partial<Server>): Server => ({
  id: "x",
  name: "web",
  task: "s-1",
  cwd: "/repo",
  command: "bun run dev --port {port}",
  port: 41_000,
  link: "http://localhost:41000",
  hosts: [],
  state: "running",
  restarts: 0,
  since: 0,
  ...over,
});

describe("a server's task", () => {
  const all = [
    server({ id: "a", task: "s-1" }),
    server({ id: "b", task: "s-2" }),
    server({ id: "c", task: "s-3" }),
  ];
  test("its own task's", () => {
    expect(serversOf(all, ["s-2"]).map((s) => s.id)).toEqual(["b"]);
  });
  test("a lead's and its workers'", () => {
    expect(serversOf(all, ["s-1", "s-3"]).map((s) => s.id)).toEqual(["a", "c"]);
  });
  test("none for another task", () => {
    expect(serversOf(all, ["s-9"])).toEqual([]);
  });
});

describe("a server's state", () => {
  test("in words", () => {
    expect(stateLook("starting").word).toBe("Starting");
    expect(stateLook("running").word).toBe("Running");
    expect(stateLook("failed").word).toBe("Failed");
    expect(stateLook("stopping").word).toBe("Stopping");
    expect(stateLook("exposed").word).toBe("Exposed");
  });
  test("in colours: green running, red failed, orange starting, grey else", () => {
    expect(stateLook("running").tint).toBe("text-green");
    expect(stateLook("failed").tint).toBe("text-state-red");
    expect(stateLook("starting").tint).toBe("text-state-orange");
    expect(stateLook("stopping").tint).toBe("text-muted");
    expect(stateLook("exposed").tint).toBe("text-muted");
  });
  test("an unknown state reads as starting", () => {
    expect(stateLook("new" as Server["state"]).word).toBe("Starting");
  });
});

describe("a server asleep", () => {
  const named = { state: "starting", link: "https://web.mac.zero.test" };
  // zerod says starting, with `asleep`: a page that read the state alone said it was starting for as long as it slept.
  test("is asleep, not starting", () => {
    const [slept, up] = asShown([
      { ...named, asleep: true },
      { ...named, asleep: false },
    ] as Server[]);
    expect(slept.state).toBe("asleep");
    expect(up.state).toBe("starting");
    expect(stateLook("asleep")).toMatchObject({
      word: "Asleep",
      tint: "text-muted",
    });
  });
  test("opens by its name, which wakes it, not by its port, which nothing answers", () => {
    const asleep = { ...named, state: "asleep" } as Server;
    expect(linkOpens(asleep)).toBe(true);
    expect(linkOpens({ ...asleep, link: "http://localhost:41000" })).toBe(
      false
    );
    expect(
      linkOpens({ ...asleep, state: "running", link: "http://localhost:41000" })
    ).toBe(true);
    expect(linkOpens({ ...asleep, state: "stopping" })).toBe(false);
  });
});

describe("a server's link", () => {
  test("without its scheme", () => {
    expect(linkShown("http://localhost:41000")).toBe("localhost:41000");
    expect(linkShown("https://web.zero.test/")).toBe("web.zero.test");
  });
});

describe("a server's row", () => {
  const at = (state: Server["state"], link: string) =>
    ({ name: "web", state, link }) as Server;
  const named = "https://web.box.zero.test/";
  const local = "http://localhost:41003";

  test("says its state only when it isn't running", () => {
    expect(serverNote(at("running", local))).toBe("");
    expect(serverNote(at("failed", local))).toBe("Failed");
    expect(serverNote(at("asleep", named), "Build box")).toBe("Asleep");
  });

  test("names its machine only when its link doesn't", () => {
    expect(serverNote(at("running", named), "Build box")).toBe("");
    expect(serverNote(at("running", local), "Build box")).toBe("on Build box");
  });

  test("has the whole of it in its tip", () => {
    expect(serverTip(at("running", named), "Build box")).toBe(
      "web · Running · web.box.zero.test"
    );
    expect(serverTip(at("failed", local), "Build box")).toBe(
      "web · Failed · localhost:41003 on Build box"
    );
  });
});
