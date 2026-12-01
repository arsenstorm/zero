import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useRef, useSyncExternalStore } from "react";
import { type Alert, ASK, announced, askAlert, changes, needingYou, ownAsk } from "./alerts";
import { type BoardRow, useZero, zero } from "./zero";

// Chrome's notifications from an open page (the Web Notifications API): no service worker, so none while no Zero page
// is open. Told only while the user isn't looking at this page; one per task (its tag), replaced by its next, closed
// once it's out of date or the task is seen. Several tabs show the same tag once.
const KEY = "zero.notifications";
export const supported = () => typeof Notification !== "undefined";
// "on" (allowed and wanted), "off" (allowed, turned off here), "ask" (not asked yet), "blocked", "unsupported".
export type Permission = "on" | "off" | "ask" | "blocked" | "unsupported";
const listeners = new Set<() => void>();
const changed = () => listeners.forEach((l) => l());
function permission(): Permission {
  if (!supported()) return "unsupported";
  if (Notification.permission === "denied") return "blocked";
  if (Notification.permission === "default") return "ask";
  return localStorage.getItem(KEY) === "off" ? "off" : "on";
}
export const usePermission = () =>
  useSyncExternalStore(
    (l) => (listeners.add(l), () => listeners.delete(l)),
    permission,
    () => "unsupported" as Permission,
  );
export async function allow() {
  if (supported()) await Notification.requestPermission();
  localStorage.removeItem(KEY);
  changed();
}
export function turn(on: boolean) {
  if (on) localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, "off");
  changed();
}

const shown = new Map<string, Notification>();
function close(tag: string) {
  shown.get(tag)?.close();
  shown.delete(tag);
}
const looking = () => document.visibilityState === "visible" && document.hasFocus();

// Mounted once, under the router: watches the board and the asks, and keeps the tab's title counting what needs you.
export function useNotifications() {
  const navigate = useNavigate();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const rows = useZero((s) => s.rows);
  const asks = useZero((s) => s.asks);
  const ready = useZero((s) => s.status === "ready");
  const last = useRef<BoardRow[] | null>(null);
  const said = useRef(new Map<string, string>());
  const told = useRef<Set<string> | null>(null);

  function show(alert: Alert, to: string) {
    if (permission() !== "on" || looking()) return;
    close(alert.session);
    const note = new Notification(alert.title || "Zero", { body: alert.body, tag: alert.session });
    note.onclick = () => {
      window.focus();
      note.close();
      navigate({ to });
    };
    note.onclose = () => shown.get(alert.session) === note && shown.delete(alert.session);
    shown.set(alert.session, note);
  }

  useEffect(() => {
    if (!ready) return;
    // The first board is what stood when the page opened: none of it is news.
    if (!last.current) {
      said.current = announced(rows);
      last.current = rows;
      return;
    }
    const { alerts, cleared } = changes(last.current, rows, said.current);
    last.current = rows;
    cleared.forEach(close);
    for (const alert of alerts) show(alert, `/t/${alert.session}`);
  }, [rows, ready]);

  useEffect(() => {
    if (!ready) return;
    const open = asks.filter(ownAsk);
    // Asks waiting when the page opened were there before: told only those that come after.
    if (!told.current) return void (told.current = new Set(open.map((a) => a.id)));
    for (const ask of open) if (!told.current.has(ask.id)) {
      told.current.add(ask.id);
      show(askAlert(ask), "/inbox");
    }
    for (const id of told.current) if (!open.some((a) => a.id === id)) {
      told.current.delete(id);
      close(ASK + id);
    }
  }, [asks, ready]);

  // Seen: the task's page open (its own notification closes), or the inbox (the asks' close).
  useEffect(() => {
    const opened = path.match(/^\/t\/([^/]+)/)?.[1];
    if (opened) close(decodeURIComponent(opened));
    if (path.startsWith("/inbox")) for (const tag of shown.keys()) if (tag.startsWith(ASK)) close(tag);
  }, [path]);
  useEffect(() => {
    const seen = (e: Event) => close((e as CustomEvent<string>).detail);
    zero.events.addEventListener("seen", seen);
    return () => zero.events.removeEventListener("seen", seen);
  }, []);

  const count = needingYou(rows);
  useEffect(() => {
    document.title = count ? `(${count}) Zero` : "Zero";
  }, [count]);
}
