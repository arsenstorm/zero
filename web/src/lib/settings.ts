// Settings a browser reads and sets in zerod: zerod's own (server.rs Settings, `settings` and `configure`), its MCP
// servers (mcp_servers.rs) and its connections (server/integrations.rs). What the Mac keeps in its own defaults (the
// bar, the hot key, notifications) isn't zerod's, so it isn't here. Pure: the calls are zero.ts's.
import type { RunRules } from "./run-rules";
import type { Provider } from "./zero";

const NEEDS_QUOTES = /[\s"']/u;

// What Zero does about a command that looks stuck (stuck.rs Settings), sent whole: zerod fills a field left out with its
// default, so a change sent alone would reset the rest.
export interface Stuck {
  floorMinutes: number;
  hungMinutes: number;
  never: string[];
  times: number;
  when: "tell" | "stop" | "never";
}
export const stuckDefaults: Stuck = {
  when: "tell",
  hungMinutes: 3,
  times: 3,
  floorMinutes: 3,
  never: [],
};

// A model the user added for an agent: the pickers list it after the CLI's own.
export interface CustomModel {
  cli: Provider;
  id: string;
  name: string;
}
// The list `configure` gets when one is added (it replaces the whole list; the same id again replaces that model): null
// while zerod's list was never read, as a list made from nothing would drop every model kept.
export const withModel = (
  kept: CustomModel[] | undefined,
  model: CustomModel
) =>
  kept
    ? [
        ...kept.filter((m) => !(m.cli === model.cli && m.id === model.id)),
        model,
      ]
    : null;

// `settings`' answer: each unset field is zerod's default (below). Times in seconds.
export interface ZeroSettings {
  // A done task stays this long before it's archived: 0 never, -1 once the user has read it (a day unset).
  archiveCompleted?: number;
  buildCache?: boolean;
  // What the shared build cache needs, and whether this machine has it.
  buildCacheTools?: { tool: string; for: string; found: boolean }[];
  // Tokens agents compact at; 0 or unset, the CLIs' own.
  compactWindow?: number;
  // Who agents commit as (git.rs AgentGit): sent whole to `configure`, so every field read is sent back.
  git?: AgentGit;
  // The agents' signing key, chosen on zerod's machine only (gitKey isn't open to a browser).
  gitPublicKey?: string;
  linearChanges?: boolean;
  models?: CustomModel[];
  // A command printing where tasks run by ticket.
  places?: string;
  plainAnswers?: boolean;
  // The user's rules for agents' commands; null while Zero's vault can't be read (run_rules.rs).
  runRules?: RunRules | null;
  // Whether agents may post to Slack, change Linear (each still approved by the user).
  slackPosts?: boolean;
  stuck?: Partial<Stuck>;
  subagents?: boolean;
  // An answer can be taken back this long (2 s unset).
  takeBack?: number;
  // The terminal app a task opens in; `terminalApp`, the one it opens in now.
  terminal?: string;
  terminalApp?: string;
  // An ask without its own expiry waits this long (an hour unset).
  ttl?: number;
}

export interface AgentGit {
  email: string;
  enabled: boolean;
  // GitHub over HTTPS with the GitHub CLI's sign-in, not SSH (git.rs `httpsPush`); with or without agents' account.
  httpsPush?: boolean;
  login: string;
  name: string;
  // Agents' own GitHub token: it pushes over HTTPS itself (git.rs `scopedToken`).
  scopedToken?: boolean;
  [kept: string]: unknown;
}
export const gitOf = (settings: ZeroSettings): AgentGit => ({
  enabled: false,
  login: "",
  name: "",
  email: "",
  ...settings.git,
});

// What a page sends to `configure`: only the fields that changed (zerod keeps the rest), an off one said as false, 0 or "".
export type SettingsChange = Partial<
  Omit<
    ZeroSettings,
    "buildCacheTools" | "terminalApp" | "stuck" | "gitPublicKey"
  >
> & { stuck?: Stuck };

export const stuckOf = (settings: ZeroSettings): Stuck => ({
  ...stuckDefaults,
  ...settings.stuck,
});

// Settings › Inbox (the Mac's words and choices).
export const takeBackOf = (settings: ZeroSettings) => settings.takeBack ?? 2;
export const takeBackChoices = (kept: number) =>
  [...new Set([0, 1, 2, 3, 5, kept])].sort((a, b) => a - b);
export const takeBackTitle = (seconds: number) =>
  seconds === 0 ? "Off" : `${seconds} s`;

// An ask's expiry in minutes, as the Mac keeps it: "never" is ten years.
export const NEVER = 10 * 365 * 1440;
export const ttlOf = (settings: ZeroSettings) =>
  Math.round((settings.ttl ?? 3600) / 60);
export const ttlChoices = (kept: number) =>
  [...new Set([15, 60, 240, 1440, NEVER, kept])].sort((a, b) => a - b);
export function duration(minutes: number) {
  if (minutes >= NEVER) {
    return "Never";
  }
  if (minutes % 1440 === 0) {
    return minutes === 1440 ? "1 day" : `${minutes / 1440} days`;
  }
  if (minutes % 60 === 0) {
    return `${minutes / 60} h`;
  }
  return `${minutes} min`;
}

// The Agents page's defaults.
export const archiveChoices: [string, number][] = [
  ["Once you've read it", -1],
  ["After an hour", 3600],
  ["After a day", 86_400],
  ["After a week", 7 * 86_400],
  ["Never", 0],
];
export const archiveOf = (settings: ZeroSettings) => {
  const kept = settings.archiveCompleted ?? 86_400;
  return archiveChoices.some(([, value]) => value === kept) ? kept : 86_400;
};
export const compactSizes = [200_000, 400_000, 600_000, 800_000];
// A size the user typed, "350k" or "350000", in tokens; null when it isn't one.
export function tokens(typed: string): number | null {
  const text = typed.trim().toLowerCase();
  const thousands = text.endsWith("k");
  const number = Number(thousands ? text.slice(0, -1) : text);
  if (!(Number.isInteger(number) && number > 0)) {
    return null;
  }
  return thousands ? number * 1000 : number;
}
export const stuckWhen: [string, Stuck["when"]][] = [
  ["Tell me", "tell"],
  ["Stop it", "stop"],
  ["Never check", "never"],
];

// An MCP server (mcp_servers.rs McpServer). A value is kept in the Keychain (the Mac's: a browser can't set one), in
// Zero's file, or fetched by the server's own command. Listed to a browser without any value (devices.rs hide_values).
export interface McpValue {
  from?: "keychain" | "command" | "file";
  name: string;
  value?: string | null;
}
export interface McpServer {
  args: string[];
  command?: string | null;
  enabled: boolean;
  env: McpValue[];
  headers: McpValue[];
  id: string;
  lazy?: boolean;
  name: string;
  notNow?: boolean;
  // A server at a URL with no Authorization of its own (mcp_servers.rs): whether Zero holds its sign-in, knows it
  // wants one, or was told Not now. All false: Zero knows nothing, and it may need none. Never sent back.
  signedIn?: boolean;
  url?: string | null;
  waiting?: boolean;
  // None: every workspace.
  workspaces: string[];
}
export const blankServer = (): McpServer => ({
  id: "",
  name: "",
  command: "",
  args: [],
  url: null,
  env: [],
  headers: [],
  workspaces: [],
  enabled: true,
  lazy: false,
});
// What runs it, as its row says it.
export const invoked = (server: McpServer) =>
  server.url || [server.command ?? "", ...server.args].join(" ").trim();
// Arguments typed as one line, split on spaces as a shell does: "…" (with \" and \\ in it) and '…' keep their spaces,
// and join what they touch (--header="X: a b").
// Last, a quote that is never closed: itself.
const piece =
  /"(?<quoted>(?:[^"\\]|\\.)*)"|'(?<single>[^']*)'|(?<bare>[^\s"']+|["'])/gu;
export const argsOf = (line: string) =>
  [...line.matchAll(/(?:"(?:[^"\\]|\\.)*"|'[^']*'|[^\s"']+|["'])+/gu)].map(
    ([token]) =>
      [...token.matchAll(piece)]
        .map((m) => m[1]?.replace(/\\(?<escaped>.)/gu, "$1") ?? m[2] ?? m[3])
        .join("")
  );
// The line for arguments as kept: argsOf gives them back as they were.
export const argsLine = (args: string[]) =>
  args
    .map((a) =>
      a && !NEEDS_QUOTES.test(a) ? a : `"${a.replace(/[\\"]/gu, "\\$&")}"`
    )
    .join(" ");
// What a save sends: a URL's or a command's fields only, and no value kept in the Keychain unless it was there already
// (zerod drops a Keychain value it's given; only the Mac writes the Keychain).
export function toSave(server: McpServer, remote: boolean): McpServer {
  const values = (list: McpValue[]) =>
    list
      .filter((v) => v.name.trim())
      .map((v) => ({ ...v, name: v.name.trim(), from: v.from ?? "keychain" }));
  return remote
    ? {
        ...server,
        command: null,
        args: [],
        env: [],
        url: server.url?.trim() || null,
        headers: values(server.headers),
        lazy: false,
      }
    : {
        ...server,
        url: null,
        headers: [],
        command: server.command?.trim() || null,
        env: values(server.env),
      };
}

// Connections (server/integrations.rs `state_of`): who each is connected as; never a token.
export interface SlackTeam {
  channels?: unknown;
  team: { id: string; name: string; domain: string };
}
export interface Integrations {
  github: string | null;
  /** "owner/repo" names the GitHub connection can see (zerod asks gh at most once a day). Older zerod: left out. */
  githubRepos?: string[];
  linear: string | null;
  linearTeams?: unknown;
  slack: SlackTeam[];
}

// hello's own copy of what ids link by (zerod's last known), so an id is a link at first paint, before integrations.
export interface LinkHints {
  githubRepos?: string[];
  linearTeams?: Record<string, string>;
  /** The connected Slack workspaces, so a Slack link opens in the app from the first paint. */
  slackTeams?: { id: string; domain: string }[];
}

// Slack's page for making Zero's app in a workspace, filled in from its manifest (ZeroCore's Slack.createAppURL), with
// chat:write only when agents may post.
export function slackAppUrl(posts: boolean) {
  const manifest = {
    display_information: {
      background_color: "#1d1c1d",
      description:
        "Lets Zero open channels and threads in Slack, and agents follow them.",
      name: "Zero",
    },
    oauth_config: {
      scopes: {
        user: [
          "channels:read",
          "groups:read",
          "im:read",
          "mpim:read",
          "channels:history",
          "groups:history",
          "im:history",
          "mpim:history",
          "users:read",
          "search:read",
          "team:read",
          ...(posts ? ["chat:write"] : []),
        ],
      },
    },
    settings: {
      org_deploy_enabled: false,
      socket_mode_enabled: false,
      token_rotation_enabled: false,
    },
  };
  return `https://api.slack.com/apps?new_app=1&manifest_json=${encodeURIComponent(JSON.stringify(manifest))}`;
}

// A browser or phone paired with zerod (devices.rs): `you` is the one asking. Times in seconds.
export interface Device {
  addedAt: number;
  key: string;
  kind: "browser" | "phone" | "mac" | "extension";
  lastSeen?: number | null;
  level: string;
  // A Mac's tunnel id, as the Zero account names its machines (Machine.mac).
  mac?: string | null;
  name: string;
  // A Mac's SSH host set here (deviceSsh), over the one it says: how its tasks open here over SSH.
  ssh?: string | null;
  state: "online" | "offline";
  // A browser that may open a terminal on this Mac, with its passkey (lib/terminal.ts).
  terminal?: boolean;
  via?: string | null;
  you: boolean;
}
// A pair link for one more browser (`pairBrowser`): once, until `until` (seconds); `console`, the console's URL for it.
// A `device` event: one paired or removed, said to every device (`at` in seconds).
export interface DeviceNotice {
  at: number;
  change: "added" | "removed";
  kind: "browser" | "phone" | "mac" | "extension";
  name: string;
}
// Linking another zerod as a Mac: a link for it (`pairCode`), and a pairing waiting on the user to compare its
// check code (`tunnel`; `pairWith` gives the same, as `pairing`).
export interface MacLink {
  code: string;
  link: string;
  until: number;
}
export interface MacPairing {
  check: string;
  id: string;
  name: string;
  /** What this machine gives the other once linked ('API keys', 'Claude logins'…); empty or left out when nothing. */
  shares?: string[];
}
export interface PairLink {
  code: string;
  console?: string | null;
  link: string;
  until: number;
}

const text = (e: unknown) => (e instanceof Error ? e.message : String(e));
/** A call for a page with one error line: zerod's refusal said there, the line cleared once a call lands; whether it held. */
export const outcome = (
  work: Promise<unknown>,
  what: string,
  say: (error: string | null) => void
): Promise<boolean> =>
  work.then(
    () => {
      say(null);
      return true;
    },
    (e) => {
      say(`Zero couldn't ${what}: ${text(e)}`);
      return false;
    }
  );
/** A restart's refusal, for the page; the connection it closes (zero.ts) is the restart itself. */
export const restartRefused = (e: unknown) =>
  text(e) === "Zero closed the connection"
    ? null
    : `Zero couldn't restart: ${text(e)}`;
