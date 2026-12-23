// What the page showed when it was last hidden (the list, the rail, the open task's newest items), kept in this
// browser so a reload (Update, a phone woken) draws it at once while the link comes up; zerod's answers then take its
// place. Nothing the page didn't show. Forgotten when this browser is unpaired or signed out.

const KEY = "zero.shown";
// At most this many characters (localStorage keeps about 5 MB a site): past it the open task goes, then all of it.
const MOST = 1_000_000;

export interface Shown<Row, Task, Space, Talk> {
  conversations: Record<string, Talk>;
  earlier: Record<string, number>;
  // Other machines' workspaces, by machine: their tasks go in this machine's workspace of the same name (homeOf).
  macSpaces?: Record<string, Space[]>;
  rows: Row[];
  tasks: Task[];
  workspaces: Space[];
}

/** The text to keep: within MOST, the conversations dropped first; null when even the list is too long. */
export function shownText<R, T, S, C>(shown: Shown<R, T, S, C>) {
  const whole = JSON.stringify(shown);
  if (whole.length <= MOST) {
    return whole;
  }
  const list = JSON.stringify({ ...shown, conversations: {}, earlier: {} });
  return list.length <= MOST ? list : null;
}

/** What was kept, if it has the list's shape. */
export function shownOf<R, T, S, C>(
  text: string | null
): Shown<R, T, S, C> | null {
  try {
    const shown = text && JSON.parse(text);
    return shown &&
      Array.isArray(shown.rows) &&
      Array.isArray(shown.tasks) &&
      Array.isArray(shown.workspaces) &&
      typeof shown.conversations === "object" &&
      typeof shown.earlier === "object"
      ? shown
      : null;
  } catch {
    return null;
  }
}

// A browser that keeps nothing (storage off, full): the page reads as it did before, from zerod alone.
export function keepShown<R, T, S, C>(shown: Shown<R, T, S, C>) {
  try {
    const text = shownText(shown);
    if (text === null) {
      localStorage.removeItem(KEY);
    } else {
      localStorage.setItem(KEY, text);
    }
  } catch {
    forgetShown();
  }
}

export function keptShown<R, T, S, C>() {
  try {
    return shownOf<R, T, S, C>(localStorage.getItem(KEY));
  } catch {
    return null;
  }
}

export function forgetShown() {
  try {
    localStorage.removeItem(KEY);
    localStorage.removeItem(MACHINES);
  } catch {
    // Nothing kept.
  }
}

// The other machines' leads as last drawn (lib/network.ts withKept), apart from the list above: kept across reloads
// until each machine answers, which the list above isn't. Forgotten with it.
const MACHINES = "zero.machines";
export function keptMachines<K>(): K | Record<string, never> {
  try {
    return JSON.parse(localStorage.getItem(MACHINES) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
export function keepMachines(kept: object) {
  try {
    if (Object.keys(kept).length) {
      localStorage.setItem(MACHINES, JSON.stringify(kept));
    } else {
      localStorage.removeItem(MACHINES);
    }
  } catch {
    // Nothing kept.
  }
}
