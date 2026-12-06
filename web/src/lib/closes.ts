// The link's last closes, newest first, with their times: who closed each one ("It closed (1000: Ended by Zero)" from
// zerod, 1006 from the network, or the page's own words), for /diag. Kept across reloads, as /diag is opened by one.
const KEY = "zero.closes";
const MOST = 20;

export interface Close {
  at: string;
  why: string;
}

export function closes(): Close[] {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(kept) ? kept : [];
  } catch {
    return [];
  }
}

export function keepClose(why: string, at = new Date()) {
  if (typeof localStorage === "undefined") {
    return;
  }
  const all = [{ at: at.toISOString(), why }, ...closes()].slice(0, MOST);
  localStorage.setItem(KEY, JSON.stringify(all));
}
