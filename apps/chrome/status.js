// What the extension shows of its tasks: each one's last step and last refusal (for the popup and the page's card),
// the toolbar's badge, and a tab group's colour. Kept in the session's storage, as the worker comes and goes.

const area = () => chrome.storage.session ?? chrome.storage.local;

/** A call as one short line, in the extension's words. The agent's own summary only for browser_computer (its
 * action_summary, said to be free of secrets); what it types is never shown. */
export function stepWords(tool, args = {}) {
  const summary = String(args.action_summary || "")
    .replace(/\s+/g, " ")
    .trim();
  if (tool === "browser_computer" && summary) return clip(summary);
  const host = (url) => {
    try {
      return new URL(/^[a-z]+:/i.test(url) ? url : `https://${url}`).host;
    } catch {
      return "";
    }
  };
  switch (tool) {
    case "browser_navigate":
      if (args.url === "back") return "Goes back";
      if (args.url === "forward") return "Goes forward";
      return host(args.url || "") ? `Opens ${host(args.url)}` : "Opens a page";
    case "browser_tab_new":
      return "Opens a tab";
    case "browser_read":
    case "browser_text":
    case "browser_find":
      return "Reads the page";
    case "browser_form":
    case "browser_select":
      return "Fills in a form";
    case "browser_upload":
      return "Uploads a file";
    case "browser_js":
      return "Runs a script on the page";
    case "browser_dialog":
      return "Answers a dialog";
    case "browser_record":
      return args.action === "stop" ? "Stops recording" : "Records the tab";
    case "browser_console":
    case "browser_network":
      return "Reads the page's logs";
    case "browser_computer":
      return (
        {
          screenshot: "Looks at the page",
          zoom: "Looks at the page",
          scroll: "Scrolls",
          scroll_to: "Scrolls",
          type: "Types",
          key: "Presses keys",
          wait: "Waits for the page",
        }[args.action] || "Clicks on the page"
      );
    default:
      return "";
  }
}

const clip = (words) =>
  words.length > 80 ? `${words.slice(0, 79).trimEnd()}…` : words;

/** A refusal as one short line: the first sentence of its reason. */
export function refusedWords(error) {
  const first = String(error?.message || error || "")
    .split(/(?<=[.:])\s/)[0]
    .replace(/[.:]$/, "");
  return clip(first ? `Refused: ${first}` : "Refused");
}

/** zerod's reasons for a call it refused before it came here (its `browserRefused` event). */
export function zerodRefusedWords({ why, site, tool } = {}) {
  const what = tool === "browser_computer" ? "an action" : "a call";
  switch (why) {
    case "lookOnly":
      return `Refused ${what}: this Chrome is Look only`;
    case "blocked":
      return site
        ? `Refused: ${site} is blocked here`
        : "Refused: a blocked site";
    case "console":
      return "Refused: Zero's own page";
    case "reviewer":
      return site
        ? `Refused: Zero's reviewer advised against ${site}`
        : "Refused by Zero's reviewer";
    case "stopped":
      return "Refused: you stopped this task here";
    default:
      return `Refused ${what}`;
  }
}

async function activity() {
  const { activity = {} } = await area().get("activity");
  return activity;
}

/** What a task last did here, or was refused, and its name: by its group's key, as openCounts() counts tabs. */
export async function noted(key, change) {
  if (!key) return;
  const kept = await activity();
  kept[key] = { ...kept[key], ...change };
  await area().set({ activity: kept });
}

/** Always a promise, a step without words too: the worker chains on it. */
export async function noteStep(key, name, words) {
  if (words)
    await noted(key, { name, step: words, at: Date.now(), refused: null });
}

export const noteRefused = (key, name, words) =>
  noted(key, { name, refused: words, refusedAt: Date.now() });

export { activity };

/** The task states zerod sends (setLight), most urgent first. */
const URGENT = ["needs", "blocked", "working", "done"];

/** The toolbar's badge: how many tasks have tabs here, in the most urgent one's colour; "off" with agents off; "!"
 * when Zero isn't connected. `icon`: the mark, the eye for Look only, or the mark dimmed. */
export function badgeOf({
  connected,
  agents,
  lookOnly,
  counts = {},
  lights = {},
}) {
  if (!connected) return { text: "!", color: "#ff383c", icon: "dim" };
  if (!agents) return { text: "off", color: "#78787c", icon: "dim" };
  const keys = Object.keys(counts).filter((k) => counts[k] > 0);
  const text = keys.length ? String(keys.length) : "";
  if (lookOnly) return { text, color: "#00c3d0", icon: "eye" };
  const top = URGENT.find((light) => keys.some((k) => lights[k] === light));
  const color =
    {
      needs: "#0088ff",
      blocked: "#ff383c",
      working: "#ff8d28",
      done: "#cb30e0",
    }[top] || "#ff8d28";
  return { text, color, icon: "mark" };
}

/** A tab group's colour, Chrome's own palette: the task's state, the user's hand first. */
export function groupColor(light, held, idle = "grey") {
  if (held) return "cyan";
  return { needs: "blue", blocked: "red", done: "purple" }[light] || idle;
}
