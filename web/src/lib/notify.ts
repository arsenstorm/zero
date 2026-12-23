import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useEffectEvent, useRef, useSyncExternalStore } from "react";
import {
  type Alert,
  type AlertKind,
  ASK,
  announced,
  askAlert,
  changes,
  kindKey,
  needingYou,
  noteData,
  ownAsk,
  wanted,
} from "./alerts";
import { inMac } from "./app-shell";
import { taskIn } from "./task-path";
import { taskHref } from "./task-url";
import { type BoardRow, useZero, zero } from "./zero";

// Chrome's notifications from an open page (the Web Notifications API): no service worker, so none while no Zero page
// is open. Told only while the user isn't looking at this page; one per task (its tag), replaced by its next, closed
// once it's out of date or the task is seen. Several tabs show the same tag once.
const KEY = "zero.notifications";
const supported = () => typeof Notification !== "undefined";
// "on" (allowed and wanted), "off" (allowed, turned off here), "ask" (not asked yet), "blocked", "unsupported".
export type Permission = "on" | "off" | "ask" | "blocked" | "unsupported";
const listeners = new Set<() => void>();
const changed = () => {
  for (const l of listeners) {
    l();
  }
};
function permission(): Permission {
  if (!supported()) {
    return "unsupported";
  }
  if (Notification.permission === "denied") {
    return "blocked";
  }
  if (Notification.permission === "default") {
    return "ask";
  }
  return localStorage.getItem(KEY) === "off" ? "off" : "on";
}
// Allowed or blocked in the browser's site settings while the page is open: heard where the browser says it, so the
// switch follows.
if (typeof navigator !== "undefined") {
  navigator.permissions?.query({ name: "notifications" }).then(
    (status) => status.addEventListener("change", changed),
    () => undefined
  );
}
export const usePermission = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    permission,
    () => "unsupported" as Permission
  );
export async function allow() {
  if (supported()) {
    await Notification.requestPermission();
  }
  localStorage.removeItem(KEY);
  changed();
}
// One kind of notification, on or off in this browser (lib/alerts.ts `wanted`).
export const useKind = (kind: AlertKind) =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => supported() && wanted({ kind }, (k) => localStorage.getItem(k)),
    () => false
  );
export function turnKind(kind: AlertKind, on: boolean) {
  if (on) {
    localStorage.removeItem(kindKey(kind));
  } else {
    localStorage.setItem(kindKey(kind), "off");
  }
  changed();
}
export function turn(on: boolean) {
  if (on) {
    localStorage.removeItem(KEY);
  } else {
    localStorage.setItem(KEY, "off");
  }
  changed();
}

const shown = new Map<string, Notification>();
function close(tag: string) {
  shown.get(tag)?.close();
  shown.delete(tag);
}
export const looking = () =>
  document.visibilityState === "visible" && document.hasFocus();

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

  // Called from the watches below only.
  // In Zero for Mac, `data` gives its notification an ask's options as buttons and a Reply (lib/mac-only.ts answers).
  const show = useEffectEvent((alert: Alert, to: string, data: object) => {
    if (
      permission() !== "on" ||
      !wanted(alert, (k) => localStorage.getItem(k)) ||
      looking()
    ) {
      return;
    }
    close(alert.session);
    let note: Notification;
    // Chrome on Android shows them only through a service worker: its constructor throws there.
    try {
      note = new Notification(alert.title || "Zero", {
        body: alert.body,
        tag: alert.session,
        data: inMac ? data : undefined,
      });
    } catch {
      return;
    }
    note.onclick = () => {
      window.focus();
      note.close();
      navigate({ to });
    };
    note.onclose = () =>
      shown.get(alert.session) === note && shown.delete(alert.session);
    shown.set(alert.session, note);
  });

  useEffect(() => {
    if (!ready) {
      return;
    }
    // The first board is what stood when the page opened: none of it is news.
    if (!last.current) {
      said.current = announced(rows);
      last.current = rows;
      return;
    }
    const { alerts, cleared } = changes(last.current, rows, said.current);
    last.current = rows;
    for (const tag of cleared) {
      close(tag);
    }
    for (const alert of alerts) {
      // A worker's ask, told as its lead's: the click opens the worker, where its card is.
      const row = rows.find((r) => r.session === alert.session);
      const worker =
        row && (row.own ?? row.state) !== "needsYou"
          ? row.team?.find((m) => m.asks?.length)
          : undefined;
      show(alert, taskHref(worker?.session ?? alert.session), noteData(alert));
    }
  }, [rows, ready]);

  useEffect(() => {
    if (!ready) {
      return;
    }
    const known = new Set([
      ...zero.state.tasks.map((t) => t.id),
      ...rows.map((r) => r.session),
    ]);
    const open = asks.filter((a) => ownAsk(a, (id) => known.has(id)));
    // Asks waiting when the page opened were there before: told only those that come after.
    if (!told.current) {
      told.current = new Set(open.map((a) => a.id));
      return;
    }
    for (const ask of open) {
      if (!told.current.has(ask.id)) {
        told.current.add(ask.id);
        const alert = askAlert(ask);
        show(alert, "/inbox", noteData(alert, ask));
      }
    }
    for (const id of told.current) {
      if (!open.some((a) => a.id === id)) {
        told.current.delete(id);
        close(ASK + id);
      }
    }
  }, [asks, ready, rows]);

  // Seen: the task's page open (its own notification closes), or the inbox (the asks' close).
  useEffect(() => {
    const opened = taskIn(path);
    if (opened) {
      const id = decodeURIComponent(opened);
      close(id);
      // A worker opened: its lead's notification told of it.
      const lead = zero.state.rows.find((r) =>
        r.team?.some((m) => m.session === id)
      );
      if (lead) {
        close(lead.session);
      }
    }
    if (path.startsWith("/inbox")) {
      for (const tag of shown.keys()) {
        if (tag.startsWith(ASK)) {
          close(tag);
        }
      }
    }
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
