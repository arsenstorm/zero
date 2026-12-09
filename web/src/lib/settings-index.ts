import { formatting } from "./format";
import { keys, type Shortcut } from "./keys";

const NOT_WORD_CHARS = /[^\p{L}\p{N}]+/u;

// Every setting Settings' search finds, as the Mac's SettingsSearch has them: its page, section, name and line, and
// other words people use for it. Rows in settings.tsx take their name and line from here (`setting("terminalApp")`),
// so the search can't say what the page doesn't; settings-index.test.ts checks the other pages still show each title.
// A list (devices, servers) is found by its section: its entry's title is the section's.

export interface SettingsEntry {
  detail: string;
  id: string;
  keywords: string[];
  page: string;
  section: string;
  title: string;
}

// The pages, by route: their titles as the sidebar shows them.
export const pageTitles: Record<string, string> = {
  "/settings/general": "General",
  "/settings/workspaces": "Workspaces",
  "/settings/inbox": "Inbox",
  "/settings/storage": "Storage",
  "/settings/worktrees": "Worktrees",
  "/settings/shortcuts": "Keyboard shortcuts",
  "/settings/devices": "Devices",
  "/settings/browsers": "Browsers",
  "/settings/mcp": "MCP servers",
  "/settings/github": "GitHub",
  "/settings/linear": "Linear",
  "/settings/slack": "Slack",
  "/settings/account": "Zero account",
  "/agents": "Agents",
};

type Parts = [
  page: string,
  section: string,
  title: string,
  detail: string,
  keywords?: string[],
];
const accountWords = [
  "sign in",
  "login",
  "account",
  "api key",
  "model",
  "subscription",
];

const settings = {
  theme: [
    "/settings/general",
    "Appearance",
    "Theme",
    "Light, dark, or the system's. Kept in this browser.",
    ["dark mode", "light mode", "appearance", "colour"],
  ],
  terminalApp: [
    "/settings/general",
    "Tasks",
    "Terminal app",
    "Where a task and a running command's output open, on Zero's machine.",
    ["iterm", "ghostty", "warp"],
  ],
  suggestFiles: [
    "/settings/general",
    "Tasks",
    "Suggest files after @",
    "Files from the task's folder as you type. Kept in this browser.",
    ["mention", "autocomplete"],
  ],
  pausedSend: [
    "/settings/general",
    "Tasks",
    "Sending to a paused task",
    "Ask each time, resume it, or queue the message for Resume. Kept in this browser.",
    ["queue", "resume", "don't ask again"],
  ],
  restart: [
    "/settings/general",
    "Health",
    "Restart Zero",
    "Running agents pause between steps, then carry on. This page connects again.",
    ["health", "daemon", "zerod", "reload"],
  ],
  freshPage: [
    "/settings/general",
    "Health",
    "Clear cache and reload",
    "Loads this page again with none of its files from the browser's cache. Your pairing and sign-in stay.",
    ["cache", "reload", "refresh", "stuck", "blank"],
  ],
  notifications: [
    "/settings/inbox",
    "Notifications",
    "Show notifications",
    "When a task needs you, finishes or gets stuck, while you're away from this page.",
    ["alert", "notify", "sound"],
  ],
  undoAnswer: [
    "/settings/inbox",
    "Answers",
    "Undo an answer",
    "Esc takes it back within this time.",
    ["take back", "escape"],
  ],
  askExpiry: [
    "/settings/inbox",
    "Answers",
    "Unanswered asks expire after",
    "When the agent didn't set its own expiry.",
    ["timeout", "ttl"],
  ],
  storage: [
    "/settings/storage",
    "What Zero keeps",
    "What Zero keeps",
    "Tasks' folders, rewind snapshots, files sent from devices, browser pictures and logs, with a clear for each.",
    [
      "disk",
      "space",
      "size",
      "clean",
      "delete",
      "uploads",
      "logs",
      "snapshots",
    ],
  ],
  worktrees: [
    "/settings/worktrees",
    "Worktrees",
    "Worktrees",
    "The worktrees of the projects tasks ran in; an archived task's can be removed.",
    ["git", "branches", "checkout", "disk", "clean"],
  ],
  workspaces: [
    "/settings/workspaces",
    "In the rail",
    "In the rail",
    "Each workspace with its own tasks, folders and settings.",
    ["workspaces", "add", "rail"],
  ],
  projects: [
    "/settings/workspaces",
    "Projects",
    "Projects",
    "The folders tasks start in.",
    ["folders", "repositories", "repos"],
  ],
  network: [
    "/settings/devices",
    "In this network",
    "In this network",
    "Add a machine, a phone or a browser to this network, or remove one.",
    ["devices", "phone", "mac", "pair", "add"],
  ],
  agentBrowsers: [
    "/settings/browsers",
    "Agents' browsers",
    "Agents' browsers",
    "The browsers agents use, each task in tabs of its own.",
    ["chrome", "extension", "tabs"],
  ],
  pageDialogs: [
    "/settings/browsers",
    "Dialogs",
    "Replace pages' dialogs in agents' tabs",
    "Alerts and prompts answer at once; the agent is told.",
    ["popup", "alert"],
  ],
  blockedSites: [
    "/settings/browsers",
    "Blocked sites",
    "Blocked sites",
    "Sites no task may open.",
    ["block", "deny", "domains"],
  ],
  chromeExtension: [
    "/settings/browsers",
    "Zero for Chrome",
    "Zero for Chrome",
    "The extension that gives agents a browser on a machine.",
    ["extension", "install", "chrome"],
  ],
  mcpServers: [
    "/settings/mcp",
    "Zero's servers",
    "Zero's servers",
    "The MCP servers your agents use, and the workspaces they're in.",
    ["tools", "add", "mcp"],
  ],
  openGitHub: [
    "/settings/github",
    "Links",
    "GitHub links",
    "Repositories only; pull requests, issues and files stay in the browser. Kept in this browser.",
    ["github desktop", "desktop app", "browser"],
  ],
  githubConnection: [
    "/settings/github",
    "Connection",
    "Connection",
    "Through the GitHub CLI, signed in as it already is.",
    ["gh", "pull requests"],
  ],
  openLinear: [
    "/settings/linear",
    "Links",
    "Linear links",
    "Issues, projects and views. Kept in this browser.",
    ["desktop app", "linear://", "browser"],
  ],
  linearConnection: [
    "/settings/linear",
    "Connection",
    "Connection",
    "Linear, connected and kept on Zero's machine.",
    ["issues", "tickets"],
  ],
  linearWrites: [
    "/settings/linear",
    "Agents",
    "Let agents make changes",
    "Each needs your approval.",
    ["write"],
  ],
  openSlack: [
    "/settings/slack",
    "Links",
    "Slack links",
    "A connected workspace's channels; a message opens its channel. Kept in this browser.",
    ["desktop app", "slack://", "browser"],
  ],
  slackConnection: [
    "/settings/slack",
    "Workspaces",
    "Workspaces",
    "Slack workspaces, their #channels and message links.",
    ["channels"],
  ],
  slackPosts: [
    "/settings/slack",
    "Agents",
    "Let agents post",
    "Each needs your approval.",
    ["write", "message"],
  ],
  archiveDone: [
    "/agents",
    "Tasks",
    "Archive done tasks",
    "How long a done task stays in the list.",
    ["put away", "finished"],
  ],
  plainAnswers: [
    "/agents",
    "Tasks",
    "Plain answers",
    "Agents reply in short, plain sentences.",
    ["simplified english", "ste", "writing"],
  ],
  stuckCommands: [
    "/agents",
    "Tasks",
    "When a command looks stuck",
    "Zero can tell you, or stop the command.",
    ["hung", "hang", "timeout", "kill"],
  ],
  stuckThresholds: [
    "/agents",
    "Tasks",
    "What counts as stuck",
    "How long Zero waits, and the commands it never stops.",
    ["hung", "minutes"],
  ],
  subagents: [
    "/agents",
    "Advanced",
    "Let agents use their own subagents",
    "Off: they hand work to Zero workers, which you can see and stop. From each task's next start.",
    ["workers"],
  ],
  compactWindow: [
    "/agents",
    "Advanced",
    "Summarise conversations at",
    "Smaller turns, less usage. Claude Code and Codex, from each task's next start.",
    ["compact", "context", "tokens", "summarize"],
  ],
  buildCache: [
    "/agents",
    "Advanced",
    "Shared build cache",
    "Agents' copies of a project reuse each other's compiled dependencies.",
    ["sccache", "compile"],
  ],
  placesCommand: [
    "/agents",
    "Advanced",
    "Task places command",
    "A command that tells Zero which folder each ticket's task runs in.",
    ["worktree", "folder"],
  ],
  commitAsAgent: [
    "/agents",
    "Git",
    "Agents commit as their own account",
    "Agents sign commits with their own key, not yours.",
    ["github account", "verified"],
  ],
  httpsPush: [
    "/agents",
    "Git",
    "Push with the GitHub CLI's sign-in",
    "Rather than SSH, which may wait on your own key.",
    ["https", "push", "ssh", "gh"],
  ],
  signingKey: [
    "/agents",
    "Git",
    "Signing key",
    "The key agents sign their commits with.",
    ["ssh", "verified", "private key"],
  ],
  accounts: [
    "/agents",
    "Accounts",
    "Accounts",
    "Each agent's accounts and models.",
    [...accountWords, "claude", "codex"],
  ],
  activity: [
    "/agents",
    "Activity",
    "Activity",
    "Every account's turns by day.",
    ["usage", "graph"],
  ],
} satisfies Record<string, Parts>;

export type SettingId = keyof typeof settings;

// A row's name and line, as the index has them.
export function setting(id: SettingId) {
  const [, , title, detail] = settings[id] as Parts;
  return { title, detail: detail || undefined };
}

// The shortcuts page's rows: one per key, found by what it does.
export const shortcutGroups: [section: string, shortcuts: Shortcut[]][] = [
  ["Everywhere", [keys.sidebar, keys.goTo]],
  ["Composer", [keys.send, keys.sendNow, keys.newLine, keys.stop]],
  ["Tasks", [keys.nextTask, keys.previousTask, keys.workspace]],
  [
    "Conversation",
    [
      keys.rewind,
      keys.rewindBefore,
      keys.rewindAfter,
      keys.rewindGo,
      keys.rewindCancel,
      keys.pick,
      keys.takeBack,
    ],
  ],
  ["Later", [keys.saveLater]],
  ["Scratchpads", formatting],
  ["Settings", [keys.searchBefore, keys.searchAfter, keys.searchOpen]],
];

export const settingsIndex: SettingsEntry[] = [
  ...Object.entries(settings).map(
    ([id, [page, section, title, detail, keywords = []]]: [string, Parts]) => ({
      id,
      page,
      section,
      title,
      detail,
      keywords,
    })
  ),
  ...shortcutGroups.flatMap(([section, list]) =>
    list.map((s) => ({
      id: `key-${slug(`${section} ${s.does}`)}`,
      page: "/settings/shortcuts",
      section,
      title: s.does,
      detail: "",
      keywords: ["key", "shortcut", "keyboard"],
    }))
  ),
];

// A row's or a section's anchor on its page, from its title.
export function slug(title: string) {
  return title
    .toLowerCase()
    .normalize("NFD")
    .replace(/[^a-z0-9]+/gu, "-")
    .replace(/^-|-$/gu, "");
}

const words = (text: string) =>
  text
    .normalize("NFD")
    .replace(/[̀-ͯ]/gu, "")
    .toLowerCase()
    .split(NOT_WORD_CHARS)
    .filter(Boolean);

// How well `query` finds an entry, best first: each word typed starts a word of its title (0); of its title, section,
// page or keywords (1); or of those or its line (2). Null when it doesn't. The Mac's SettingsEntry.rank.
export function rank(entry: SettingsEntry, query: string): number | null {
  const typed = words(query);
  if (!typed.length) {
    return null;
  }
  const named = [
    entry.title,
    entry.section,
    pageTitles[entry.page] ?? "",
    ...entry.keywords,
  ];
  const found = [[entry.title], named, [...named, entry.detail]].findIndex(
    (fields) => {
      const have = words(fields.join(" "));
      return typed.every((w) => have.some((h) => h.startsWith(w)));
    }
  );
  return found < 0 ? null : found;
}

// What `query` finds, by page: the page of the best match first, and in a page the best first; equal matches in the
// index's order.
export function search(
  query: string,
  entries = settingsIndex
): { page: string; entries: SettingsEntry[] }[] {
  const ranked = entries
    .map((entry, index) => ({ entry, index, rank: rank(entry, query) }))
    .filter(
      (r): r is { entry: SettingsEntry; index: number; rank: number } =>
        r.rank !== null
    )
    .sort((a, b) => a.rank - b.rank || a.index - b.index)
    .map((r) => r.entry);
  const pages = [...new Set(ranked.map((e) => e.page))];
  return pages.map((page) => ({
    page,
    entries: ranked.filter((e) => e.page === page),
  }));
}

// Where an entry lands: its page, at its row (or its section, for a list).
export const href = (entry: SettingsEntry) =>
  `${entry.page}#${slug(entry.title)}`;

// Where a link to a setting by its id lands (/settings?row=<id>, zero://settings/<id>): its href, or null when no
// setting has that id (renamed or gone). Ids are the index's keys, which stay as titles change.
export function rowHref(id: string) {
  const entry = settingsIndex.find((e) => e.id === id);
  return entry ? href(entry) : null;
}
