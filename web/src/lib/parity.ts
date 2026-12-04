// The hosted console is no different from the machine's own page (the user, 2026-12-04). On, every place the page
// limited itself through the relay acts as on the machine, and zerod's refusal, if any, is said as it comes. Off
// until zerod's side is installed. Once on and settled, delete this file and the fenced arm of each reader
// (`grep -rn "fenced\|PARITY" src`).
export const PARITY = false;

/** Whether the page keeps a relay-only limit: reached through the relay, with parity off. */
export const fenced = (relayed: boolean | undefined, parity = PARITY) =>
  !parity && !!relayed;
