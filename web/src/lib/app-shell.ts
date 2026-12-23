import { useNavigate, useRouter, useRouterState } from "@tanstack/react-router";
import { useEffect } from "react";
import { ASK } from "./alerts";
import { useDrawer } from "./drawer";
import { parentOf } from "./stack";
import { taskTo } from "./task-url";

// Zero for iPhone shows this page in a web view: its user agent ends `ZeroApp/1` and its bridge,
// window.webkit.messageHandlers.zero, is there from the first script. Zero for Mac does too, with `ZeroMac/1` and the
// same bridge (lib/mac-only.ts). Outside them, every call here does nothing.

export type Haptic = "selection" | "light" | "medium" | "success" | "error";
type Message =
  | { type: "ready" }
  | { type: "haptic"; style: Haptic }
  // Whether the page has a parent to go back up to (the app's back swipe works only then), in Zero for Mac whether
  // history has an entry before this one (View › Back): on ready and each page.
  | { type: "parent"; has: boolean }
  // The page drawn again after a back swipe given up, so the app can take its picture away.
  | { type: "shown" }
  // The Macs this browser is paired with (their static keys, base64): whose sealed notifications the app opens.
  // `machines`: each one's relay, id and key, which the app dials itself (Siri and the Watch).
  | {
      type: "macs";
      keys: string[];
      machines: { relay: string; mac: string; key: string }[];
    }
  // The app's own key's pair link (pairNative), which the app takes as a browser's.
  | { type: "nativeCode"; link: string }
  // A share's files are in hand, or the user dropped it: the app deletes its copy.
  | { type: "shared"; id: string }
  // Zero for Mac: this page isn't paired yet; the app answers with zerod's code (`pair`, components/pairing.tsx).
  | { type: "needPair" }
  // Zero for Mac's Dock menu: the tasks waiting on the user, in the sidebar's order; `id` what `open` opens.
  | { type: "needs"; tasks: { id: string; title: string }[] }
  // Zero for Mac's ⌘1-9 and ⌃1-9: how many tasks the sidebar lists and how many workspaces the rail has.
  | { type: "counts"; tasks: number; workspaces: number };
interface Bridge {
  postMessage: (message: Message) => void;
}
type WithBridge = Window & {
  webkit?: { messageHandlers?: { zero?: Bridge } };
};

// The mock's stand-in for the app (`?app=1`, kept for the tab): the posts go to the console. Not in a build.
if (
  import.meta.env.DEV &&
  typeof window !== "undefined" &&
  (new URLSearchParams(location.search).has("app") ||
    sessionStorage.getItem("zero.fakeApp"))
) {
  sessionStorage.setItem("zero.fakeApp", "1");
  (window as WithBridge).webkit = {
    messageHandlers: {
      zero: {
        postMessage: (m) => console.info("zero app ←", JSON.stringify(m)),
      },
    },
  };
  // What the app tells the page, fired from the console: zeroApp.push(), zeroApp.answer("a1", 0), zeroApp.reply("s1", "Go on"),
  // zeroApp.share() (3 pictures, a movie and one the app can't give), zeroApp.share(1, false).
  const tell = (detail: Record<string, unknown>) =>
    dispatchEvent(new CustomEvent("zero-shell", { detail }));
  // The app's zero-share: files, from memory, each a little slow; one not there answers 404.
  const shared = new Map<string, Blob>();
  const address = (id: string, name: string) =>
    `zero-share://${encodeURIComponent(id)}/${encodeURIComponent(name)}`;
  const real = window.fetch.bind(window);
  window.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
    const url = input instanceof Request ? input.url : String(input);
    if (!url.startsWith("zero-share:")) {
      return real(input, init);
    }
    const blob = shared.get(url);
    return new Promise((done) =>
      setTimeout(
        () =>
          done(
            blob
              ? new Response(blob, { headers: { "Content-Type": blob.type } })
              : new Response(null, { status: 404 })
          ),
        400 + Math.random() * 1200
      )
    );
  }) as typeof fetch;
  const picture = (n: number) =>
    new Promise<Blob>((done) => {
      const canvas = document.createElement("canvas");
      canvas.width = 480;
      canvas.height = 360;
      const g = canvas.getContext("2d");
      if (g) {
        g.fillStyle = `hsl(${n * 70} 60% 55%)`;
        g.fillRect(0, 0, 480, 360);
        g.fillStyle = "#fff";
        g.font = "bold 120px system-ui";
        g.fillText(String(n), 200, 220);
      }
      canvas.toBlob((b) => done(b ?? new Blob()), "image/jpeg", 0.8);
    });
  const share = async (pictures = 3, extra = true) => {
    const id = crypto.randomUUID();
    const items: { name: string; type: string; size: number }[] = [];
    const blobs = await Promise.all(
      Array.from({ length: pictures }, (_, i) => picture(i + 1))
    );
    for (const [i, blob] of blobs.entries()) {
      const name = `IMG_00${41 + i}.jpg`;
      shared.set(address(id, name), blob);
      items.push({ name, type: blob.type, size: blob.size });
    }
    if (extra) {
      const movie = new Blob([new Uint8Array(3_400_000)], {
        type: "video/quicktime",
      });
      shared.set(address(id, "IMG_0050.MOV"), movie);
      items.push({ name: "IMG_0050.MOV", type: movie.type, size: movie.size });
      items.push({ name: "IMG 0051.jpg", type: "image/jpeg", size: 81_000 });
    }
    tell({ type: "share", id, items });
    return id;
  };
  Object.assign(window, {
    zeroApp: {
      share,
      push: (token = "00ab", note = "bm90ZQ==") =>
        tell({ type: "push", token, note }),
      answer: (ask: string, option?: number, text?: string) =>
        tell({ type: "answer", ask, option, text }),
      reply: (session: string, text: string) =>
        tell({ type: "reply", session, text }),
    },
  });
}

// The mock's stand-in for Zero for Mac (`?mac=1`, kept for the tab): the same console bridge, and the app's events
// fired from the console: zeroMac.menu("find"), zeroMac.menu("back"), zeroMac.go("/later"), zeroMac.open("s1"),
// zeroMac.answer("a1", 0), zeroMac.answer("a1", undefined, "Later"), zeroMac.reply("s1", "Go on") (a notification's),
// zeroMac.fullscreen(true), zeroMac.chrome(52, 20) (the window measured another way), zeroMac.key(false) (the window in the back), zeroMac.pair() (within 3 s of the page's
// needPair; zeroMac.pair("000000") for a code refused). Behind the page, a picture of a desktop as the window's
// sidebar material blurs it, so the page's see-through places show.
if (
  import.meta.env.DEV &&
  typeof window !== "undefined" &&
  (new URLSearchParams(location.search).has("mac") ||
    sessionStorage.getItem("zero.fakeMac"))
) {
  sessionStorage.setItem("zero.fakeMac", "1");
  (window as WithBridge).webkit = {
    messageHandlers: {
      zero: {
        postMessage: (m) => {
          console.info("zero mac ←", JSON.stringify(m));
          // As the app: the window's chrome measured, after each ready.
          if (m.type === "ready") {
            setTimeout(() => tell({ type: "chrome", ...chrome }));
          }
        },
      },
    },
  };
  const tell = (detail: Record<string, unknown>) =>
    dispatchEvent(new CustomEvent("zero-shell", { detail }));
  // Where the lights are painted and the band ends, sent as the app's `chrome`; zeroMac.chrome(52, 20) tries others.
  const chrome = { band: 38, lights: { x: 13, y: 13, width: 52, height: 12 } };
  // The window's traffic lights, painted where the app's sit (centred in its 38 px compact band, 13 to 65 px in), gone
  // in full screen.
  const lights = document.createElement("div");
  lights.style.cssText =
    "position:fixed;left:var(--fake-x,13px);top:var(--fake-y,13px);z-index:9999;display:flex;gap:8px;pointer-events:none";
  const desktop = document.createElement("div");
  desktop.style.cssText =
    "position:fixed;inset:0;z-index:-1;pointer-events:none;background:linear-gradient(120deg,#c56b3e,#3e6bc5 55%,#6bc59a);filter:blur(40px) saturate(0.6)";
  for (const colour of ["#ff5f57", "#febc2e", "#28c840"]) {
    const light = document.createElement("span");
    light.style.cssText = `width:12px;height:12px;border-radius:50%;background:${colour}`;
    lights.append(light);
  }
  if (document.readyState === "complete") {
    document.body.append(lights, desktop);
  } else {
    addEventListener("load", () => document.body.append(lights, desktop));
  }
  addEventListener("zero-shell", (e) => {
    const { detail } = e as CustomEvent<{ type?: string; on?: boolean }>;
    if (detail?.type === "fullscreen") {
      lights.hidden = !!detail.on;
    }
    // The window in the back: its lights grey, as a Mac's.
    if (detail?.type === "key") {
      lights.style.filter = detail.on ? "" : "grayscale(1) opacity(0.5)";
    }
  });
  Object.assign(window, {
    zeroMac: {
      // zeroMac.menu("task", 0) opens the first task listed (-1 the last), zeroMac.menu("workspace", 1) the 2nd workspace.
      menu: (item: string, index?: number) =>
        tell({ type: "menu", item, index }),
      go: (to: string) => tell({ type: "go", to }),
      open: (session: string) => tell({ type: "open", session }),
      fullscreen: (on: boolean) => tell({ type: "fullscreen", on }),
      // Another band and lights' place (a regular toolbar's 52 px, lights 20 px in), as the app would measure them.
      chrome: (band = 38, x = 13) => {
        chrome.band = band;
        chrome.lights = { x, y: band / 2 - 6, width: 52, height: 12 };
        lights.style.setProperty("--fake-x", `${x}px`);
        lights.style.setProperty("--fake-y", `${band / 2 - 6}px`);
        tell({ type: "chrome", ...chrome });
      },
      key: (on: boolean) => tell({ type: "key", on }),
      // The mock's code, as the app reads it from zerod after the page's needPair.
      pair: (code = "483920") => tell({ type: "pair", code }),
      answer: (ask: string, option?: number, text?: string) =>
        tell({ type: "answer", ask, option, text }),
      reply: (session: string, text: string) =>
        tell({ type: "reply", session, text }),
    },
  });
}

export const isApp = (agent: string, handler: unknown) =>
  agent.includes("ZeroApp/") && !!handler;
export const isMac = (agent: string, handler: unknown) =>
  agent.includes("ZeroMac/") && !!handler;

const bridge = () =>
  typeof window === "undefined"
    ? undefined
    : (window as WithBridge).webkit?.messageHandlers?.zero;

// The mock's stand-ins say which app they are by the token the real one's user agent ends with.
function userAgent() {
  if (typeof navigator === "undefined") {
    return "";
  }
  if (!(import.meta.env.DEV && bridge())) {
    return navigator.userAgent;
  }
  const mac = sessionStorage.getItem("zero.fakeMac");
  return `${navigator.userAgent} ${mac ? "ZeroMac/1" : "ZeroApp/1"}`;
}

// The iPhone app alone: its look (data-app, sheets, iOS sizes, touch, the back swipe) never on the Mac.
export const inApp = isApp(userAgent(), bridge());
export const inMac = isMac(userAgent(), bridge());
// Zero for Mac's chrome (styles.css [data-mac]) from the first paint, not once its own code has loaded.
if (inMac) {
  document.documentElement.dataset.mac = "";
}

export function post(message: Message) {
  if (inApp || inMac) {
    bridge()?.postMessage(message);
  }
}

// Zero for Mac pairs its own page (components/pairing.tsx's MacPair): the splash holds while it does, until the page is
// paired or a pairing step shows (this event).
export const PAIR_STEP = "zero-pair-step";

// The Go to palette (components/go-to.tsx, mounted by the root): opened by ⌘K and by Zero for Mac's View › Go To.
export const GO_TO = "zero-go-to";
export const openGoTo = () => dispatchEvent(new Event(GO_TO));

// A native app's tick, at the few places one ticks: an answer sent, a message sent, a task started, a switch, a refusal.
export const haptic = (style: Haptic) => post({ type: "haptic", style });

// Where the app's `open` (a notification tapped) goes: an ask's id opens the Inbox on that ask, else the task's page.
export function openTarget(
  session: unknown
):
  | { to: "/inbox"; search: { ask: string } }
  | ReturnType<typeof taskTo>
  | null {
  if (typeof session !== "string" || !session) {
    return null;
  }
  return session.startsWith(ASK)
    ? { to: "/inbox", search: { ask: session.slice(ASK.length) } }
    : taskTo(session);
}

// Mounted once, under the router: the app's events heard, then `ready` told (once a load), so the app sends what it
// held; then, on each page, whether it has a parent.
export function useAppShell() {
  const navigate = useNavigate();
  const router = useRouter();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const drawer = useDrawer();
  const entry = useRouterState({ select: (s) => s.location.state.__TSR_index });
  useEffect(() => {
    if (!(inApp || inMac)) {
      return;
    }
    // The app's own code, loaded only there (lib/app-only.ts, lib/mac-only.ts).
    let off: (() => void) | undefined;
    let gone = false;
    (inApp ? import("./app-only") : import("./mac-only")).then((app) => {
      if (!gone) {
        off = app.shell(navigate, router);
      }
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [navigate, router]);
  useEffect(() => {
    post({
      type: "parent",
      // None under the open drawer, the app's root: the swipe there does nothing.
      has: inMac ? (entry ?? 0) > 0 : !drawer && parentOf(path) !== null,
    });
  }, [path, entry, drawer]);
}
