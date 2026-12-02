// Stop and Take over, kept in this browser first (build-dev/web/remote-browser.md, item 3): they hold while Zero is
// unreachable, and Zero is told after. In the session's storage, as the worker comes and goes (Zero Browser's shim has
// local storage only). Stop is the task's, until the user writes to it (zerod's `resume`); Take over is a tab's, until
// the user hands it back or closes it.

const area = () => chrome.storage.session ?? chrome.storage.local;

async function marks() {
  const { control } = await area().get("control");
  return { stopped: {}, held: {}, ...control };
}

async function change(edit) {
  const kept = await marks();
  edit(kept);
  await area().set({ control: kept });
}

export const STOPPED =
  "The user pressed Stop for this task in this browser. Don't use the browser: end your turn. It acts for you again once the user writes to you.";

export const held = (tabId) =>
  `The user took over tab ${tabId}. Don't act in it until they hand it back: work in another tab, or end your turn. Zero tells you when they hand it back.`;

/** Whether the user stopped this task (its own session, or its lead's group) in this browser. */
export async function isStopped(task) {
  const { stopped } = await marks();
  return !!(stopped[task.session] || stopped[task.group]);
}

export const setStopped = (session, on) =>
  change((kept) => {
    if (on) kept.stopped[session] = Date.now();
    else delete kept.stopped[session];
  });

/** The user's hold on a tab: who it was taken from, and where it went meanwhile. */
export async function holdOf(tabId) {
  return (await marks()).held[tabId] || null;
}

export async function heldTabs() {
  return (await marks()).held;
}

export const setHeld = (tabId, hold) =>
  change((kept) => {
    if (hold) kept.held[tabId] = hold;
    else delete kept.held[tabId];
  });

/** A page a held tab went to, or a tab opened from it: by origin and path only (a query or fragment is what the user
 * typed), and never a site the user blocks here (`hidden`). */
export async function noted(tabId, field, url, hidden) {
  let shown;
  try {
    const parsed = new URL(url);
    if (!/^https?:$/.test(parsed.protocol) || hidden(url)) return;
    shown = parsed.origin + parsed.pathname;
  } catch {
    return;
  }
  await change((kept) => {
    const hold = kept.held[tabId];
    if (!hold) return;
    const list = (hold[field] ||= []);
    if (list.at(-1) !== shown && list.length < 50) list.push(shown);
  });
}
