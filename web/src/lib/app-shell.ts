import { useNavigate, useRouter, useRouterState } from "@tanstack/react-router";
import { useEffect } from "react";
import { ASK } from "./alerts";
import { parentOf } from "./stack";

// Zero for iPhone shows this page in a web view: its user agent ends `ZeroApp/1` and its bridge,
// window.webkit.messageHandlers.zero, is there from the first script. Outside it, every call here does nothing.

export type Haptic = "selection" | "light" | "medium" | "success" | "error";
type Message =
  | { type: "ready" }
  | { type: "haptic"; style: Haptic }
  // Whether the page has a parent to go back up to (the app's back swipe works only then): on ready and each page.
  | { type: "parent"; has: boolean }
  // The page drawn again after a back swipe given up, so the app can take its picture away.
  | { type: "shown" }
  // The Macs this browser is paired with (their static keys, base64): whose sealed notifications the app opens.
  | { type: "macs"; keys: string[] };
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
  // What the app tells the page, fired from the console: zeroApp.push(), zeroApp.answer("a1", 0), zeroApp.reply("s1", "Go on").
  const tell = (detail: Record<string, unknown>) =>
    dispatchEvent(new CustomEvent("zero-shell", { detail }));
  Object.assign(window, {
    zeroApp: {
      push: (token = "00ab", note = "bm90ZQ==") =>
        tell({ type: "push", token, note }),
      answer: (ask: string, option?: number, text?: string) =>
        tell({ type: "answer", ask, option, text }),
      reply: (session: string, text: string) =>
        tell({ type: "reply", session, text }),
    },
  });
}

export const isApp = (agent: string, handler: unknown) =>
  agent.includes("ZeroApp/") && !!handler;

const bridge = () =>
  typeof window === "undefined"
    ? undefined
    : (window as WithBridge).webkit?.messageHandlers?.zero;

export const inApp =
  typeof navigator !== "undefined" &&
  isApp(
    import.meta.env.DEV && bridge()
      ? `${navigator.userAgent} ZeroApp/1`
      : navigator.userAgent,
    bridge()
  );

export function post(message: Message) {
  if (inApp) {
    bridge()?.postMessage(message);
  }
}

// A native app's tick, at the few places one ticks: an answer sent, a message sent, a task started, a switch, a refusal.
export const haptic = (style: Haptic) => post({ type: "haptic", style });

// Where the app's `open` (a notification tapped) goes: an ask's id opens the Inbox on that ask, else the task's page.
export function openTarget(
  session: unknown
):
  | { to: "/inbox"; search: { ask: string } }
  | { to: "/t/$id"; params: { id: string } }
  | null {
  if (typeof session !== "string" || !session) {
    return null;
  }
  return session.startsWith(ASK)
    ? { to: "/inbox", search: { ask: session.slice(ASK.length) } }
    : { to: "/t/$id", params: { id: session } };
}

// Mounted once, under the router: the app's `open` and `back` heard, then `ready` told (once a load), so the app sends
// what it held; then, on each page, whether it has a parent.
export function useAppShell() {
  const navigate = useNavigate();
  const router = useRouter();
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => {
    if (!inApp) {
      return;
    }
    // The app's own code, loaded only here (lib/app-only.ts).
    let off: (() => void) | undefined;
    let gone = false;
    import("./app-only").then((app) => {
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
    post({ type: "parent", has: parentOf(path) !== null });
  }, [path]);
}
