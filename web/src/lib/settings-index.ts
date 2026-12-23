import { formatting } from "./format";
import { keys, type Shortcut } from "./keys";

const NOT_WORD_CHARS = /[^\p{L}\p{N}]+/u;

// Every setting Settings' search finds, as the Mac's SettingsSearch has them: its page, section, name and line, and
// other words people use for it. Rows in settings.tsx take their name and line from here (`setting("terminalApp")`),
// so the search can't say what the page doesn't; settings-index.test.ts checks the other pages still show each title.
// A list (devices, servers) is found by its section: its entry's title is the section's.

export interface SettingsEntry {
  // Where it lands when its title's anchor isn't it (Apps' sections take their app's name first).
  anchor?: string;
  detail: string;
  id: string;
  keywords: string[];
  page: string;
  section: string;
  title: string;
}

// The pages, by route: their titles as the sidebar shows them, and the line under each that says what it's for.
export const pageTitles: Record<string, string> = {
  "/settings/account": "Account",
  "/settings/general": "General",
  "/settings/notifications": "Notifications",
  "/settings/devices": "Your devices",
  "/settings/agents": "Agents",
  "/settings/machines": "Machines",
  "/settings/browsers": "Browsers",
  "/settings/apps": "Apps",
  "/settings/tools": "Tools",
  "/settings/commands": "Commands",
  "/settings/projects": "Projects",
  "/settings/disk": "Disk space",
  "/settings/advanced": "Advanced",
  "/settings/shortcuts": "Keyboard shortcuts",
};
export const pageLines: Record<string, string> = {
  "/settings/account": "Your Zero sign-in, passkeys",
  "/settings/general": "Theme, typing, terminal app",
  "/settings/notifications": "How Zero reaches you",
  "/settings/devices": "Phones and browsers you use",
  "/settings/agents": "Sign-ins, models, how they work",
  "/settings/machines": "Where agents run",
  "/settings/browsers": "Which Chrome agents use",
  "/settings/apps": "GitHub, Linear, Slack",
  "/settings/tools": "MCP servers",
  "/settings/commands": "When commands run unasked",
  "/settings/projects": "Workspaces and their folders",
  "/settings/disk": "What Zero keeps",
  "/settings/advanced": "Restart, repair, agent internals",
};

type Parts = [
  page: string,
  section: string,
  title: string,
  detail: string,
  keywords?: string[],
  anchor?: string,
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
    "Look",
    "Theme",
    "Light, dark, or the system's. Kept in this browser.",
    ["dark mode", "light mode", "appearance", "colour"],
  ],
  terminalApp: [
    "/settings/general",
    "Typing and opening",
    "Terminal app",
    "Where a task and a running command's output open, on Zero's machine.",
    ["iterm", "ghostty", "warp"],
  ],
  suggestFiles: [
    "/settings/general",
    "Typing and opening",
    "Suggest files after @",
    "Files from the task's folder as you type. Kept in this browser.",
    ["mention", "autocomplete"],
  ],
  pausedSend: [
    "/settings/general",
    "Typing and opening",
    "Sending to a paused task",
    "Ask each time, resume it, or queue the message for Resume. Kept in this browser.",
    ["queue", "resume", "don't ask again"],
  ],
  shortcuts: [
    "/settings/general",
    "Typing and opening",
    "Keyboard shortcuts",
    "Every key Zero has.",
    ["keys", "shortcut", "hotkey"],
  ],
  restart: [
    "/settings/advanced",
    "Repair",
    "Restart Zero",
    "Running agents pause between steps, then carry on. This page connects again.",
    ["health", "daemon", "zerod", "reload"],
  ],
  freshPage: [
    "/settings/advanced",
    "Repair",
    "Clear cache and reload",
    "Loads this page again with none of its files from the browser's cache. Your pairing and sign-in stay.",
    ["cache", "reload", "refresh", "stuck", "blank"],
  ],
  notifyNeeds: [
    "/settings/notifications",
    "Notifications",
    "When a task needs you",
    "An ask, an approval or a question, while you're away from this page.",
    ["alert", "notify", "sound", "ask", "approval"],
  ],
  notifyDone: [
    "/settings/notifications",
    "Notifications",
    "When a task finishes",
    "A task done, replied or waiting.",
    ["alert", "notify", "done", "finished", "complete"],
  ],
  notifyStuck: [
    "/settings/notifications",
    "Notifications",
    "When a task gets stuck",
    "A task in trouble, or a command that looks hung.",
    ["alert", "notify", "error", "failed", "trouble"],
  ],
  undoAnswer: [
    "/settings/notifications",
    "Answers",
    "Undo an answer",
    "Esc takes it back within this time.",
    ["take back", "escape"],
  ],
  askExpiry: [
    "/settings/notifications",
    "Answers",
    "Unanswered asks expire after",
    "When the agent didn't set its own expiry.",
    ["timeout", "ttl"],
  ],
  runRules: [
    "/settings/commands",
    "Run without asking",
    "Run without asking",
    "Commands agents run with no card, by their first words.",
    ["approve", "allow", "auto", "commands", "zero run", "permission"],
  ],
  askRules: [
    "/settings/commands",
    "Always ask",
    "Always ask",
    "Commands that always get a card, whatever else allows them.",
    ["deny", "approve", "commands", "zero run", "permission", "card"],
  ],
  storage: [
    "/settings/disk",
    "What Zero keeps",
    "What Zero keeps",
    "Tasks' records, rewind snapshots, files sent from devices, browser pictures and logs, with a clear for each.",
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
    "/settings/disk",
    "Project copies",
    "Project copies",
    "The copies of projects (worktrees) that tasks ran in; an archived task's can be removed.",
    ["git", "branches", "checkout", "disk", "clean"],
  ],
  workspaces: [
    "/settings/projects",
    "Workspaces",
    "Workspaces",
    "Each workspace in the rail, with its own tasks, folders and settings.",
    ["workspaces", "add", "rail"],
  ],
  projects: [
    "/settings/projects",
    "Projects",
    "Projects",
    "The folders tasks start in.",
    ["folders", "repositories", "repos"],
  ],
  network: [
    "/settings/devices",
    "Phones and browsers",
    "Phones and browsers",
    "The phones and browsers you use Zero from: add one, rename it, remove it.",
    ["devices", "phone", "iphone", "browser", "pair", "add"],
  ],
  machines: [
    "/settings/machines",
    "Machines",
    "Machines",
    "The Macs and computers agents run on: add one, rename it, remove it.",
    ["mac", "computer", "link", "pair", "add a mac", "devices"],
  ],
  machineLimits: [
    "/settings/machines",
    "Memory and heavy work",
    "Memory and heavy work",
    "How much memory a machine's tasks may use, and where their heavy work runs.",
    ["memory", "ram", "budget", "limit", "browsers", "tests", "builds"],
  ],
  terminalAccess: [
    "/settings/machines",
    "Terminal on this Mac",
    "Terminal on this Mac",
    "Which of your devices may open a shell on this Mac.",
    ["terminal", "shell", "remote", "ssh"],
  ],
  tailnet: [
    "/settings/machines",
    "Remote access",
    "Remote access",
    "This page on your tailnet, and a code for a browser there.",
    ["tailscale", "remote", "anywhere", "vpn", "tailnet"],
  ],
  agentBrowsers: [
    "/settings/browsers",
    "Agents' Chromes",
    "Agents' Chromes",
    "The Chromes agents work in, in the order they're used; Look only for each.",
    [
      "chrome",
      "browser",
      "extension",
      "tabs",
      "order",
      "first",
      "default",
      "look only",
    ],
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
    "/settings/tools",
    "MCP servers",
    "MCP servers",
    "The MCP servers your agents use, and the workspaces they're in.",
    ["tools", "add", "mcp"],
  ],
  openGitHub: [
    "/settings/apps",
    "GitHub",
    "GitHub links",
    "Repositories only; pull requests, issues and files stay in the browser. Kept in this browser.",
    ["github desktop", "desktop app", "browser"],
  ],
  githubConnection: [
    "/settings/apps",
    "GitHub",
    "Connection",
    "Through the GitHub CLI, signed in as it already is.",
    ["gh", "pull requests"],
    "github-connection",
  ],
  openLinear: [
    "/settings/apps",
    "Linear",
    "Linear links",
    "Issues, projects and views. Kept in this browser.",
    ["desktop app", "linear://", "browser"],
  ],
  linearConnection: [
    "/settings/apps",
    "Linear",
    "Connection",
    "Linear, connected and kept on Zero's machine.",
    ["issues", "tickets"],
    "linear-connection",
  ],
  linearWrites: [
    "/settings/apps",
    "Linear",
    "Let agents make changes",
    "Each needs your approval.",
    ["write"],
  ],
  openSlack: [
    "/settings/apps",
    "Slack",
    "Slack links",
    "A connected workspace's channels; a message opens its channel. Kept in this browser.",
    ["desktop app", "slack://", "browser"],
  ],
  slackConnection: [
    "/settings/apps",
    "Slack",
    "Workspaces",
    "Slack workspaces, their #channels and message links.",
    ["channels"],
    "slack-workspaces",
  ],
  slackPosts: [
    "/settings/apps",
    "Slack",
    "Let agents post",
    "Each needs your approval.",
    ["write", "message"],
  ],
  archiveDone: [
    "/settings/agents",
    "How agents work",
    "Archive done tasks",
    "How long a done task stays in the list.",
    ["put away", "finished"],
  ],
  plainAnswers: [
    "/settings/agents",
    "How agents work",
    "Plain answers",
    "Agents reply in short, plain sentences.",
    ["simplified english", "ste", "writing"],
  ],
  stuckCommands: [
    "/settings/agents",
    "How agents work",
    "When a command looks stuck",
    "Zero can tell you, or stop the command.",
    ["hung", "hang", "timeout", "kill"],
  ],
  stuckThresholds: [
    "/settings/agents",
    "How agents work",
    "What counts as stuck",
    "How long Zero waits, and the commands it never stops.",
    ["hung", "minutes"],
  ],
  subagents: [
    "/settings/advanced",
    "Agent internals",
    "Let agents use their own subagents",
    "Off: they hand work to Zero workers, which you can see and stop. From each task's next start.",
    ["workers"],
  ],
  compactWindow: [
    "/settings/advanced",
    "Agent internals",
    "Summarise conversations at",
    "Smaller turns, less usage. Claude Code and Codex, from each task's next start.",
    ["compact", "context", "tokens", "summarize"],
  ],
  buildCache: [
    "/settings/advanced",
    "Agent internals",
    "Shared build cache",
    "Agents' copies of a project reuse each other's compiled dependencies.",
    ["sccache", "compile"],
  ],
  placesCommand: [
    "/settings/advanced",
    "Agent internals",
    "Task places command",
    "A command that tells Zero which folder each ticket's task runs in.",
    ["worktree", "folder"],
  ],
  commitAsAgent: [
    "/settings/agents",
    "Git",
    "Agents commit as their own account",
    "Agents sign commits with their own key, not yours.",
    ["github account", "verified"],
  ],
  httpsPush: [
    "/settings/agents",
    "Git",
    "Push with the GitHub CLI's sign-in",
    "Rather than SSH, which may wait on your own key.",
    ["https", "push", "ssh", "gh"],
  ],
  signingKey: [
    "/settings/agents",
    "Git",
    "Signing key",
    "The key agents sign their commits with.",
    ["ssh", "verified", "private key"],
  ],
  accounts: [
    "/settings/agents",
    "Accounts",
    "Accounts",
    "Each agent's accounts and models.",
    [...accountWords, "claude", "codex"],
  ],
  models: [
    "/settings/agents",
    "Models",
    "Models",
    "The model each agent's new tasks start with.",
    ["model", "default model", "opus", "sonnet", "gpt", "glm"],
  ],
  activity: [
    "/settings/agents",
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
    ([id, [page, section, title, detail, keywords = [], anchor]]: [
      string,
      Parts,
    ]) => ({
      anchor,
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

// Whether every word typed starts a word of these: how Settings' search keeps a row, a section or a page.
export function matches(query: string, fields: string[]) {
  const typed = words(query);
  const have = words(fields.join(" "));
  return (
    typed.length > 0 && typed.every((w) => have.some((h) => h.startsWith(w)))
  );
}

// A setting's words besides its name and line, and those of a list found by its section's title.
export const keywordsOf = (idOrTitle: string) =>
  settingsIndex.find((e) => e.id === idOrTitle || e.title === idOrTitle)
    ?.keywords ?? [];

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
  `${entry.page}#${entry.anchor ?? slug(entry.title)}`;

// Where a link to a setting by its id lands (/settings?row=<id>, zero://settings/<id>): its href, or null when no
// setting has that id (renamed or gone). Ids are the index's keys, which stay as titles change.
// Ids that moved or split keep landing: links already sent name them.
const aliases: Record<string, SettingId> = { notifications: "notifyNeeds" };

export function rowHref(id: string) {
  const known = aliases[id] ?? id;
  const entry = settingsIndex.find((e) => e.id === known);
  return entry ? href(entry) : null;
}
