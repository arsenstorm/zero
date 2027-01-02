// A stand-in for zerod while it's built: the ops the web UI uses, answered as zerod answers a device, and an agent
// that streams a reply to every message. `bun mock` (port 5198); the dev server proxies /ws here.

import {
  file as bunFile,
  hash as bunHash,
  type ServerWebSocket,
  serve,
} from "bun";
import { declines } from "../src/lib/answers";
import type { Left, Uses } from "../src/lib/details";
import { inTurn } from "../src/lib/in-turn";
import type { Permissions } from "../src/lib/models";
import { must } from "../src/lib/must";
import { sectionsOf } from "../src/lib/pads";
import type { Server } from "../src/lib/servers";
import type { Integrations } from "../src/lib/settings";
import type {
  Approval,
  Ask,
  AskState,
  Change,
  Conversation,
  Issue,
  IssueState,
  Item,
  ItemKind,
  LaterItem as Later,
  SessionStatus,
  TaskUsage,
  Workspace,
} from "../src/lib/zero";
import {
  accountOps,
  keep as keepAccount,
  thisMachine as THIS_MACHINE,
} from "./account";
import { answerWords, hugeTurn, outputLines, SHOTS } from "./huge";
import {
  fieldsOf,
  type Json,
  maybeTextOf,
  oneOf,
  recordsOf,
  textOf,
  textsOf,
} from "./json";
import { png } from "./png";
import { edit, fileOps, sampleChanges } from "./repo";

const FRACTION_Z = /\.\d+Z$/u;
const AFTER_SPACE = /(?<= )/u;
const APPROVE_MY_EDIT = /approve my edit/iu;
const APPROVE_ME = /approve me/iu;
const MARKDOWN = /markdown/iu;
const CODE_BLOCK = /code block/iu;
const MATH_REPLY = /\bmath\b/iu;
const LONG_REPLY = /long reply(?: (?<times>\d+))?/iu;
const LONG_COMMAND = /long command/iu;
const SLOW = /slow/iu;
const ASK_ME = /ask me/iu;
const HEX_16 = /^[0-9a-f]{16}$/u;
const ZERO_PAD = /^zero:\/\/pad\//u;
const PATH_SEPARATOR = /[/\\]/u;
const WHITESPACE = /\s+/u;
const LEADING_AT = /^@/u;
const ZEROD = /^zerod-/u;
const ID_SLUG = /^[a-z0-9-]{1,64}$/u;
const FROM = /^<!-- from: /u;
const USERS_YOU_ZERO = /^\/Users\/you\/Zero\/[^/]+$/u;
const CANT_UNQUEUE = /can't unqueue/iu;
const KEBAB_ID = /^[a-z0-9]+(?<part>-[a-z0-9]+)*$/u;
const SLASHES_AFTER_CHAR = /(?<kept>.)\/+$/u;
const PRINTF = /printf '(?<text>[^']*)'/u;
const AFTER_NEWLINE = /(?<=\n)/u;
const SLEEP = /sleep (?<seconds>\d+)/u;
const EXIT = /exit (?<status>\d+)/u;

const CODE = "483920";
// The paired browsers' public keys (base64 of the raw P-256 point), as zerod keeps them.
const keys = new Set<string>();
const sockets = new Set<ServerWebSocket<Socket>>();
let linkDown = false;
// zerod's saved secrets unreadable (mockDamaged): each socket gets only the `damaged` frame, then a close.
let damagedSecrets: string | null = null;
let silent = new Set<string>();
let memoryShort: Json | null = null;
const OWN_KEY = "own-machine";
const machineLimits = new Map<string, Json>([
  [
    OWN_KEY,
    { device: OWN_KEY, me: true, memoryBudget: null, heavyWorkOn: null },
  ],
]);
let tries = 0;

// The mock's clock: from a fixed moment, running on as it runs, so its seeds read the same in every run's shots. A
// test's browser takes its clock from here (GET /now): the flow's runs on from `now`, the shots' stays at `epoch`.
const epoch = Date.parse("2026-11-30T15:00:00Z");
const booted = Date.now();
// `ahead`: how far a check moved the clock on (mockClock), as it moves the page's.
let ahead = 0;
const now = () => epoch + (Date.now() - booted) + ahead;
const minutes = (n: number) => now() - n * 60_000;
// A pairing link's end, in real time as zerod's: the page counts it down on the browser's clock, so the fixed clock
// above would end it before it showed.
const linkUntil = () => Math.round(Date.now() / 1000) + 300;
// An ask's createdAt, as zerod writes it (ISO 8601, to the second).
const iso = (ms: number) => new Date(ms).toISOString().replace(FRACTION_Z, "Z");

// A message queued for a task's next turn (board.rs `queued`).
interface Queued {
  id: string;
  images?: string[];
  text: string;
}
// A task as the mock keeps it: its conversation as zerod sends it, and what zerod's board and queue keep beside it.
type CommandKind = Extract<ItemKind, { type: "command" }>;
// A command's item with its kind changed (its output, its exit), as zerod sends it again.
const ranWith = (item: Item, more: Partial<Omit<CommandKind, "type">>): Item =>
  item.kind.type === "command"
    ? { ...item, kind: { ...item.kind, ...more } }
    : item;
// zerod's approval names the item it's for.
type MockApproval = Approval & { item?: string | null };
interface Session extends Omit<Conversation, "approvals"> {
  approvals: MockApproval[];
  done?: boolean;
  held?: boolean;
  mark?: string;
  next?: {
    provider?: string;
    model?: string | null;
    effort?: string | null;
    permissions?: Permissions;
    advisor?: string;
  };
  parent?: string | null;
  paused?: boolean;
  questions: Json[];
  queue?: Queued[];
  rewound?: Item[];
  savedForLater?: boolean;
  seen?: string;
  turns?: number;
  wakes?: number;
}
const sessions = new Map<string, Session>();
// zerod's ask, its agent's host as asks.rs keeps it.
const PERMISSIONS: Permissions[] = ["auto", "unrestricted", "full"];
const ISSUE_STATES: IssueState[] = [
  "you",
  "over",
  "working",
  "waiting",
  "parked",
  "done",
];
const ASK_STATES: AskState[] = [
  "waiting",
  "pending",
  "running",
  "answered",
  "declined",
  "expired",
];
// A note's `needs` hands its task over (board.rs).
// A run's ask stopped by the user (cancelRun); an MCP server's ask, the server whole.
type MockAsk = Omit<Ask, "agent" | "mcp"> & {
  agent: Ask["agent"] & { host?: string };
  needs?: string | null;
  stopped?: boolean;
  mcp?: Json | null;
};
const asks: MockAsk[] = [];
// An ask as an agent's CLI sends it (`zero ask`, `zero note`): zerod's fields read, the rest kept as sent.
function askOf(a: Json): MockAsk {
  const agent = fieldsOf(a, "agent");
  return {
    ...a,
    id: textOf(a, "id"),
    kind: textOf(a, "kind"),
    title: textOf(a, "title"),
    body: textOf(a, "body"),
    options: textsOf(a, "options") ?? [],
    state: oneOf(a, "state", ASK_STATES),
    agent: { ...agent, name: textOf(agent, "name") },
    // Asked with --async unless it says it waits: its answer comes to its task as Zero's message.
    waits: a.waits === true,
  };
}

function session(
  id: string,
  label: string,
  status: SessionStatus,
  items: Item[]
): Session {
  const s: Session = {
    id,
    provider: "claude",
    cwd: "/Users/you/Zero",
    permissions: "auto",
    label,
    status,
    items,
    approvals: [],
    questions: [],
    seq: 1,
    workspace: "zero",
    thread: id,
  };
  sessions.set(id, s);
  return s;
}

const user = (
  id: string,
  text: string,
  at: number,
  images?: string[]
): Item => ({
  id,
  kind: { type: "user", text, ...(images && { images }) },
  status: "done",
  at,
});
const agent = (
  id: string,
  text: string,
  at: number,
  finalAnswer = true
): Item => ({
  id,
  kind: { type: "agent", text, finalAnswer },
  status: "done",
  at,
});
const command = (
  id: string,
  line: string,
  at: number,
  status: Item["status"] = "done"
): Item => ({
  id,
  kind: {
    type: "command",
    command: line,
    cwd: "/Users/you/Zero",
    output: "",
    exitCode: status === "done" ? 0 : null,
  },
  status,
  at,
});

session("s-dark", "Add dark mode to Settings", "idle", [
  user("d1", "Add a dark mode switch to Settings.", minutes(12)),
  {
    id: "d2",
    kind: {
      type: "reasoning",
      text: "Looking at how Settings stores its preferences.",
    },
    status: "done",
    at: minutes(11),
  },
  command("d3", "rg -n theme src/settings", minutes(10)),
  {
    id: "d3e",
    kind: { type: "fileChange", changes: sampleChanges },
    status: "done",
    at: minutes(6),
  },
  agent(
    "d4",
    "The switch is in. One thing first: should the old toggle in the header stay as well?",
    minutes(4)
  ),
]);
asks.push({
  id: "ask-1",
  kind: "choice",
  title: "Keep the old toggle in the header?",
  body: "Settings has the new switch. The header's toggle does the same thing.",
  options: ["Keep it", "Remove it", "Something else…"],
  consequences: [
    "Both stay; Settings' switch comes first",
    "One switch, in Settings",
  ],
  why: "People have it in muscle memory",
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-dark", host: "mac" },
  createdAt: iso(minutes(4)),
  about: {
    item: "d4",
    title: "The switch is in. One thing first: should the old toggle in…",
  },
});
asks.push({
  id: "ask-run",
  kind: "run",
  title: "Run a command",
  body: "To see whether the pull request's checks pass before the merge. The branch was pushed four minutes ago, so the unit and lint jobs should be done by now; the end-to-end job may still be running, and its state decides whether the merge waits. Nothing is changed by this: it only reads.",
  command:
    "gh pr checks 151 --repo example/shop --json name,state,bucket,completedAt,link --jq 'map(select(.bucket != \"pass\")) | sort_by(.completedAt) | .[] | [.name, .state, .link] | @tsv' && gh pr view 151 --repo example/shop --json mergeable,mergeStateStatus,reviewDecision",
  // zerod's own sentence (inbox.rs, create_as), with a folder as long as a real one.
  terms:
    "Runs as you, outside the task's limits, in /Users/sam/Documents/work/shop. Its output goes to the task: the task can do and read what you can.",
  options: ["Run", "Reject", "Something else…"],
  review: "Not one plain command: Zero asks you about every one of these",
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-dark", host: "mac" },
  createdAt: iso(minutes(3)),
  about: {
    item: "d2",
    title: "Looking at how Settings stores its preferences.",
  },
});
session("s-spec", "Fix the flaky checkout spec", "working", [
  user(
    "f1",
    "The checkout spec fails one run in five. Find out why and fix it.",
    minutes(17)
  ),
  command("f2", "bin/rspec spec/checkout_spec.rb --seed 4821", minutes(15)),
  user(
    "f2z",
    "<!-- from: zero -->\nZero ran your command ask-ruled (`bin/rspec spec/checkout_spec.rb --seed 4821`) without a card (Ran by your rule `bin/rspec`). It succeeded (exit 0). Last of its output:\n```\n12 examples, 0 failures\n```",
    minutes(15)
  ),
  agent(
    "f3",
    "It's a race on the cart's total: the spec reads it before the recalculation lands. The fix is on the branch.",
    minutes(3)
  ),
  user("f4", "Nice. Run the whole suite.", minutes(2)),
  agent(
    "f5",
    "Running the whole suite now; it takes about four minutes.",
    minutes(1),
    false
  ),
  command("f6", "bin/rspec", minutes(1), "running"),
]);
// Stopped mid-turn with a message queued: held until the user lets it go on.
Object.assign(
  session("s-held", "Rename the billing tables", "idle", [
    user(
      "h1",
      "Rename the billing tables to the new names in the plan.",
      minutes(9)
    ),
    // The step that asked the user to run it (ask-running): its ask in the step's place.
    command(
      "h2a",
      "zero run 'bin/rails db:migrate' --why 'Rename the tables' --async",
      minutes(8)
    ),
    agent(
      "h2",
      "Renaming invoices to billing_invoices first, then the",
      minutes(8),
      false
    ),
    {
      id: "h3",
      kind: { type: "notice", text: "Interrupted", error: false },
      status: "done",
      at: minutes(8),
    },
  ]),
  {
    queue: [
      { id: "q-held", text: "Keep the old names as views for a release." },
    ],
    held: true,
  }
);
// A command the user is running for it, its output so far.
asks.push({
  id: "ask-running",
  kind: "run",
  title: "Run the migration",
  body: "",
  command: "bin/rails db:migrate",
  options: ["Run", "Reject", "Something else…"],
  state: "running",
  output:
    "== 20261130 RenameBillingTables: migrating ==\n-- rename_table(:invoices, :billing_invoices)\n   -> 0.0123s\n",
  agent: { name: "zerod-s-held", host: "mac" },
  createdAt: iso(minutes(8)),
});
// A plain run Zero's reviewer turned down (inbox.rs `review`): its card offers a rule for its first words.
asks.push({
  id: "ask-plain",
  kind: "run",
  title: "Run a command",
  body: "To run the checkout spec with the fix.",
  command: "bench run spec/checkout_spec.rb --seed 4821",
  terms:
    "Runs as you, outside the task's limits, in /Users/you/Zero. Its output goes to the task.",
  review:
    "Zero's reviewer: it judges only commands in the task's own repository",
  options: ["Run", "Reject", "Something else…"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-spec", host: "mac" },
  createdAt: iso(minutes(2)),
});
// A launcher's run: never without a card, zerod's reason naming the program.
asks.push({
  id: "ask-launcher",
  kind: "run",
  title: "Run a command",
  body: "To rename the tables with the migration script.",
  command: "bash scripts/rename-tables.sh",
  terms:
    "Runs as you, outside the task's limits, in /Users/you/Zero. Its output goes to the task.",
  review: "`bash` runs other programs: Zero asks you about these",
  options: ["Run", "Reject", "Something else…"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-held", host: "mac" },
  createdAt: iso(minutes(2)),
});
// A build tool's run, which the reviewer never allows: its card still offers a rule (the user's word runs it).
asks.push({
  id: "ask-build",
  kind: "run",
  title: "Run a command",
  body: "To migrate the test database.",
  command: "make db-migrate",
  terms:
    "Runs as you, outside the task's limits, in /Users/you/Zero. Its output goes to the task.",
  review:
    "`make` runs the task's own code: Zero asks you about these, unless your rule names it",
  options: ["Run", "Reject", "Something else…"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-held", host: "mac" },
  createdAt: iso(minutes(2)),
});
// Git told to change its config: never offered as a rule.
asks.push({
  id: "ask-git",
  kind: "run",
  title: "Run a command",
  body: "To stop git paging its output.",
  command: "git config core.pager cat",
  terms:
    "Runs as you, outside the task's limits, in /Users/you/Zero. Its output goes to the task.",
  review:
    "git told to run a program, or to change its config: Zero asks you about these",
  options: ["Run", "Reject", "Something else…"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-held", host: "mac" },
  createdAt: iso(minutes(2)),
});
// One Zero ran by the user's rule, no card (inbox.rs `review`): the Inbox's Answered list and the task's line say so.
asks.push({
  id: "ask-ruled",
  kind: "run",
  title: "Run a command",
  body: "",
  command: "bin/rspec spec/checkout_spec.rb --seed 4821",
  options: ["Run", "Reject", "Something else…"],
  approvedBy: "rule",
  answer: "Ran by your rule `bin/rspec`",
  choice: 0,
  state: "answered",
  exitCode: 0,
  output: "12 examples, 0 failures\n",
  agent: { name: "zerod-s-spec", host: "mac" },
  createdAt: iso(minutes(15)),
  answeredAt: iso(minutes(15)),
});
// One that prints, takes a while and fails: a run's whole life, and its line in the conversation once it ends.
asks.push({
  id: "ask-slow",
  kind: "run",
  title: "Run a command",
  body: "To see the suite fail before the fix.",
  command:
    "printf 'lint ok\\nunit ok\\nsystem: 1 failure\\n  checkout_spec.rb:41\\n' && sleep 6 && exit 1",
  options: ["Run", "Reject", "Something else…"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-held", host: "mac" },
  createdAt: iso(minutes(1)),
});
// Linear writes waiting for their approval, said in words (server/integrations.rs `linear`): a comment and a move, a
// move, a comment. The call stays behind "Show the call".
const linearCall = (query: string, variables: Json) =>
  `${query}\n\nvariables: ${JSON.stringify(variables)}`;
const linearIssue = {
  id: "WEB-231",
  title: "CSV export drops rows past the first 10,000 when a filter is set",
  url: "https://linear.app/acme/issue/WEB-231",
};
const linearState = {
  started: { name: "In Progress", type: "started", color: "#f2c94c" },
  review: { name: "In Review", type: "started", color: "#0f783c" },
  done: { name: "Done", type: "completed", color: "#5e6ad2" },
  backlog: { name: "Backlog", type: "backlog", color: "#bec2c8" },
  todo: { name: "Todo", type: "unstarted", color: "#e2e2e2" },
  canceled: { name: "Canceled", type: "canceled", color: "#95a2b3" },
  triage: { name: "Triage", type: "triage", color: "#fc7840" },
};
const linearComment =
  "Fixed in [web#412](https://github.com/acme/web/pull/412): the export now pages through the filtered rows instead of stopping at the first page.\n\n**Checked**\n\n- 25,000 rows with a date filter: all 25,000 in the file\n- No filter: unchanged\n- An empty filter result: the header row alone\n\n+++ Further details for humans\n\nThe slow query it ran before is gone too, so large exports finish in about a third of the time.\n+++";
session("s-linear", "Hand off the CSV export fix", "idle", [
  user("l1", "Post the QA notes on WEB-231 and move it to review.", minutes(5)),
  {
    id: "l2",
    kind: {
      type: "command",
      command: "zero linear 'mutation { commentCreate issueUpdate }'",
      cwd: "/Users/you/Zero",
      // zerod's refusal names the approval it asked for: the step shows that ask.
      output:
        "It's a mutation, so it needs the user's approval: asked them (ask lnboth).",
      exitCode: 1,
    },
    status: "done",
    at: minutes(4),
  },
]);
for (const [id, linear, query, variables] of [
  [
    "lnboth",
    {
      issue: linearIssue,
      comment: linearComment,
      state: { from: linearState.started, to: linearState.review },
    },
    "mutation($i: String!, $b: String!, $s: String!) { commentCreate(input: { issueId: $i, body: $b }) { success } issueUpdate(id: $i, input: { stateId: $s }) { success } }",
    {
      i: "6c1f0d2e-9b8a-4c3d-a1e2-f3b4c5d6e7f8",
      b: linearComment,
      s: "2b9e1c4d-7a6f-4e5d-b3c2-a1f0e9d8c7b6",
    },
  ],
  [
    "lnmove",
    {
      issue: {
        ...linearIssue,
        id: "WEB-198",
        title: "Settings' theme switch flickers on load",
        url: "https://linear.app/acme/issue/WEB-198",
      },
      state: { from: linearState.triage, to: linearState.canceled },
    },
    "mutation($i: String!, $s: String!) { issueUpdate(id: $i, input: { stateId: $s }) { success } }",
    {
      i: "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
      s: "5d4c3b2a-1f0e-4d9c-8b7a-6f5e4d3c2b1a",
    },
  ],
  [
    "lncomm",
    {
      issue: linearIssue,
      comment: "Deployed. The nightly export ran with all rows.",
    },
    "mutation($i: String!, $b: String!) { commentCreate(input: { issueId: $i, body: $b }) { success } }",
    {
      i: "6c1f0d2e-9b8a-4c3d-a1e2-f3b4c5d6e7f8",
      b: "Deployed. The nightly export ran with all rows.",
    },
  ],
  // A field change zerod names (action, fields).
  [
    "lnupd",
    {
      issue: linearIssue,
      action: "update",
      fields: [
        {
          name: "Title",
          from: "CSV export drops rows",
          to: "Export drops rows after midnight",
        },
        { name: "Assignee", from: null, to: "Sam Rivera" },
        { name: "Priority", from: "Medium", to: "High" },
        {
          name: "Description",
          from: "Rows go missing.",
          to: "## Cause\n\nThe export reads `since` in local time.\n\n## Fix\n\nRead it in UTC.",
        },
      ],
    },
    "mutation($i: String!, $input: IssueUpdateInput!) { issueUpdate(id: $i, input: $input) { success } }",
    {
      i: "6c1f0d2e-9b8a-4c3d-a1e2-f3b4c5d6e7f8",
      input: { title: "Export drops rows after midnight" },
    },
  ],
  // A new issue, its ids named by zerod.
  [
    "lncreate",
    {
      issue: null,
      action: "create",
      fields: [
        { name: "Team", from: null, to: "WEB · Acme Web" },
        { name: "Parent", from: null, to: "WEB-231 CSV export drops rows" },
        { name: "Assignee", from: null, to: "Sam Rivera" },
        { name: "State", from: null, to: "Triage" },
        { name: "Priority", from: null, to: "High" },
        { name: "Title", from: null, to: "Export drops rows after midnight" },
      ],
    },
    "mutation($input: IssueCreateInput!) { issueCreate(input: $input) { success } }",
    { input: { title: "Export drops rows after midnight" } },
  ],
  // One zerod can't say in words: the card reads the call back.
  [
    "lnraw",
    null,
    'mutation($id: String!, $input: IssueUpdateInput!, $b: String!) { issueUpdate(id: $id, input: $input) { success } commentCreate(input: { issueId: $id, parentId: "c-9", body: $b }) { success } }',
    {
      id: "WEB-212",
      input: {
        title: "Export drops rows after midnight",
        description:
          "## Cause\n\nThe export reads `since` in local time, so rows written between 00:00 and 01:00 UTC are left out.\n\n## Fix\n\nRead it in UTC.",
        priority: 2,
        labelIds: ["bug", "export"],
      },
      b: "Fixed in #431: the export now reads `since` in UTC.",
    },
  ],
] as const) {
  asks.push({
    id,
    kind: "approve",
    title: "Change Linear?",
    body: "The task makes this call through Zero's connection once you approve it.",
    command: linearCall(query, variables),
    linear: linear as Ask["linear"],
    options: ["Yes", "Reject", "Something else…"],
    state: "waiting",
    output: "",
    waits: false,
    agent: { name: "zerod-s-linear", host: "mac" },
    createdAt: iso(minutes(4)),
  });
}
// Written while it works: for after its turn.
task("s-spec").queue = [
  {
    id: "q-pr",
    text: "Then open a PR against main,\nand link it in the ticket.",
  },
];
session("s-migrate", "Add the appearance column", "waiting", [
  user("m1", "Add an appearance column to users, and migrate.", minutes(6)),
  command("m2", "rg -n appearance db/schema.rb", minutes(5)),
]).approvals.push({
  id: "ap-seed",
  item: null,
  kind: "command",
  title: "Run the migration",
  cwd: "/Users/you/Zero",
  command:
    "set -e\nbin/rails db:migrate\nbin/rails db:schema:dump\ngit add db/schema.rb\nbin/rails runner 'User.update_all(appearance: \"system\")'\nbin/rspec spec/models/user_spec.rb\nbin/rspec spec/requests/settings_spec.rb\ngit status --short\necho done\nexit 0",
  reason: "Add the appearance column before the deploy",
  changes: [],
  choices: [
    { id: "allow", label: "Allow", kind: "allow" },
    { id: "deny", label: "Deny", kind: "deny" },
    { id: "stop", label: "Deny and stop", kind: "stop" },
  ],
});
copy(task("s-migrate"), task("s-migrate").approvals[0], minutes(5));
session("s-index", "Rebuild the search index", "waiting", [
  user("x1", "Rebuild the search index for the archive.", minutes(8)),
]).approvals.push({
  id: "ap-wide",
  item: null,
  kind: "command",
  title: "Run the reindex",
  cwd: "/Users/you/Zero",
  reason: "",
  changes: [],
  command: `bin/rails runner 'Search::Index.rebuild!(scope: Archive.where(created_at: 2.years.ago..), batch_size: 500, concurrency: 4, dry_run: false, notify: "ops@example.com", skip_callbacks: true)' --environment=production`,
  choices: [
    { id: "allow", label: "Allow", kind: "allow" },
    { id: "deny", label: "Deny", kind: "deny" },
    { id: "stop", label: "Deny and stop", kind: "stop" },
  ],
});
// The conversation's rows (the Mac's Timeline): a command with output, one that failed, one running and printing; a
// turn that ended on a failure with no answer; a worker's report, another task's message, Zero's note, quiet turns
// folded; a message received, one the model never got. Long enough to scroll, for the way down.
const cmd = (
  id: string,
  line: string,
  at: number,
  more: Partial<Omit<CommandKind, "type">> = {},
  status: Item["status"] = "done"
): Item => ({
  id,
  kind: {
    type: "command",
    command: line,
    cwd: "/Users/you/Zero",
    output: "",
    exitCode: status === "done" ? 0 : null,
    ...more,
  },
  status,
  at,
});
session("s-rows", "Conversation rows", "working", [
  {
    ...user(
      "w1",
      "Run the suite, then tell me what the workers found.",
      minutes(60)
    ),
    kind: {
      type: "user",
      text: "Run the suite, then tell me what the workers found.",
      delivery: { written: minutes(60), received: minutes(60) + 1000 },
    },
  },
  cmd("w2", "cd web && bun test src", minutes(59), {
    description: "Run the unit tests",
    output: `${Array.from(
      { length: 40 },
      (_, n) =>
        `ok ${n + 1} - src/lib/case-${n + 1}.test.ts (a long line that runs past the box so it scrolls sideways, ${n * 37} ms)`
    ).join("\n")}\n`,
  }),
  cmd(
    "w3",
    "python3 - <<'EOF'\nimport json\nprint(json.dumps({'ok': True}))\nEOF",
    minutes(58),
    { output: '{"ok": true}\n' }
  ),
  cmd(
    "w4",
    "bin/rspec spec/checkout_spec.rb",
    minutes(57),
    {
      exitCode: 1,
      output:
        "F\n\nFailures:\n  1) checkout totals the cart\n     expected: 12\n          got: 10\n",
    },
    "failed"
  ),
  {
    id: "w4a",
    kind: {
      type: "reasoning",
      text: "The cart's total is read before the recalculation lands.\nSo the spec races the job; a wait on the total fixes it.",
    },
    status: "done",
    at: minutes(57),
  },
  {
    id: "w4b",
    kind: {
      type: "tool",
      name: "mcp__linear-server__get_issue",
      detail:
        '{"id":"ENG-9737","includeComments":"a long value that says what the tool was asked to read"}',
    },
    status: "done",
    at: minutes(57),
  },
  {
    id: "w4c",
    kind: { type: "tool", name: "Read", detail: "spec/checkout_spec.rb" },
    status: "declined",
    at: minutes(57),
  },
  {
    id: "w4d",
    kind: {
      type: "plan",
      text: "1. Wait on the total\n2. Run the spec 20 times\n3. Open the pull request",
    },
    status: "done",
    at: minutes(57),
  },
  {
    id: "w4e",
    kind: { type: "fileChange", changes: sampleChanges },
    status: "done",
    at: minutes(56),
  },
  cmd("w5", "zero note 'Suite run; one spec fails'", minutes(56)),
  cmd(
    "w5c",
    "zero spawn 'Fix the parser for GFM tables' --label Parser",
    minutes(56)
  ),
  cmd("w5d", 'zero issue ENG-9737 waiting "on the review"', minutes(56)),
  cmd(
    "w5e",
    "zero follow https://github.com/example/shop/pull/151",
    minutes(56)
  ),
  {
    id: "w5f",
    kind: {
      type: "tool",
      name: "WebFetch",
      detail:
        '{"url":"https://docs.example.com/guides/checkout/totals","prompt":"How is the total rounded?"}',
    },
    status: "done",
    at: minutes(56),
  },
  {
    id: "w5g",
    kind: { type: "tool", name: "advisor", detail: "" },
    status: "done",
    at: minutes(56),
  },
  agent(
    "w5h",
    "Advisor: wait on the job, not on a sleep; a sleep only hides the race.",
    minutes(56),
    false
  ),
  {
    id: "w5i",
    kind: { type: "tool", name: "advisor", detail: "" },
    status: "failed",
    at: minutes(56),
  },
  {
    id: "w5j",
    kind: {
      type: "tool",
      name: "advisor",
      detail: "Check the lock before the read.",
    },
    status: "done",
    at: minutes(56),
  },
  cmd("w5b", "git status --short", minutes(56)),
  agent(
    "w6",
    "The suite ran: **228 pass**, one spec fails in checkout. The workers are on it.",
    minutes(55)
  ),
  {
    id: "w6a",
    kind: {
      type: "table",
      title: "Where the workers stand",
      columns: ["Issue", "State", "Merge risk", "PR"],
      rows: [
        [
          "ENG-9737 the cart's total",
          "Working",
          "low",
          "[#151](https://github.com/example/shop/pull/151)",
        ],
        [
          "ENG-9790 `GFM` tables in the parser",
          "needs you",
          "medium. No dry run for the backfill",
          "—",
        ],
        ["ENG-9801", "Merged", "Merge risk: high, touches billing", "-"],
      ],
    },
    status: "done",
    at: minutes(54),
  },
  {
    id: "w6b",
    kind: { type: "table", title: "", columns: ["Nothing"], rows: [] },
    status: "done",
    at: minutes(54),
  },
  user(
    "w7",
    '<!-- from: s-w-ui -->\nWorker Parser, level 2 finished: **The parser is in.**\n\nIt reads `GFM` tables now.\n\n- 14 tests added\n- No change to the public API\n\n(It is session s-w-ui; reply with `zero send s-w-ui "..."`.)',
    minutes(50)
  ),
  cmd("w8", "git log --oneline -3", minutes(50), {
    output: "a1 parser\na2 tests\na3 docs\n",
  }),
  agent("w9", "[zero: waiting]", minutes(49)),
  user(
    "w10",
    "<!-- from: s-w-beta -->\nWorker Docs looks stuck: no word for 10 minutes\n\nIts last step was `bun run build`.",
    minutes(45)
  ),
  agent("w11", "[zero: waiting]", minutes(44)),
  user(
    "w12",
    "<!-- from: zero -->\nScheduled: look at the checks again",
    minutes(40)
  ),
  user(
    "w12a",
    "<!-- from: zero -->\n3 events on what you follow:\n\ngithub/example/shop/151  —  Fix the cart's total before the recalculation lands\nhttps://github.com/example/shop/pull/151\n  sam approved these changes (you: possibly your own action echoing back)\n    https://github.com/example/shop/pull/151#pullrequestreview-1\n  CI failed: system specs\n    2 specs failed in spec/system/checkout_spec.rb\n    see the log for the seed\n    https://github.com/example/shop/actions/runs/9\nslack/C02P3BXEXV2\n  Julie: 151 is on staging, testing now",
    minutes(40)
  ),
  agent("w12b", "[zero: waiting]", minutes(39)),
  agent("w13", "[zero: waiting]", minutes(39)),
  user(
    "w14",
    "<!-- from: s-spec -->\nThe checkout fix is on my branch `fix/cart-total`.\n\nRebase on it before you run the suite again:\n\n```\ngit rebase fix/cart-total\n```",
    minutes(35)
  ),
  agent(
    "w15",
    "Rebased on the checkout fix. Running the suite again.",
    minutes(34)
  ),
  user(
    "w16",
    "<!-- from: zero -->\nThe user moved this task under Ship the web slice (s-lead): you're its worker now, and you report to it.",
    minutes(33)
  ),
  agent("w16a", "[zero: waiting]", minutes(32)),
  user(
    "w17",
    "<!-- from: s-w-ui -->\nWorker Parser, level 2 finished: one more fix\n\n<!-- from: s-w-beta -->\nWorker Docs failed: the build broke\n\nSee the log.",
    minutes(31)
  ),
  agent("w17a", "Docs failed its build; I am looking at it.", minutes(30)),
  {
    ...user("w18", "Try the deploy.", minutes(20)),
    kind: {
      type: "user",
      text: "Try the deploy.",
      delivery: { written: minutes(20), received: minutes(20) + 1000 },
    },
  },
  {
    id: "w19",
    kind: { type: "reasoning", text: "The deploy needs the token." },
    status: "done",
    at: minutes(19),
  },
  cmd(
    "w20",
    "bin/deploy staging",
    minutes(19),
    { exitCode: 2, output: "error: no token\n" },
    "failed"
  ),
  agent("w21", "The deploy needs a token I do not have.", minutes(18), false),
  {
    id: "w22",
    kind: {
      type: "notice",
      text: "The turn failed: Claude Code's process ended (exit 1). Its last lines: connection reset",
      error: true,
    },
    status: "done",
    at: minutes(18),
  },
  {
    ...user("w23", "And this one never got there.", minutes(10)),
    kind: {
      type: "user",
      text: "And this one never got there.",
      delivery: { written: minutes(10), lost: minutes(10) + 1000 },
    },
  },
  {
    id: "w23a",
    kind: {
      type: "notice",
      text: "Following [example/shop#151](https://github.com/example/shop/pull/151): its reviews, checks and merge wake this task.",
      error: false,
    },
    status: "done",
    at: minutes(9),
  },
  {
    id: "w23b",
    kind: { type: "notice", text: "Interrupted", error: false },
    status: "done",
    at: minutes(9),
  },
  user(
    "w24",
    "Run the long build, as in https://docs.example.com/build:\n\n1. `bun install`\n2. `bun run build`\nThen tell me **how long** it took.\nA second line right under it.",
    minutes(2)
  ),
  agent("w25", "Building now; it prints as it goes.", minutes(2), false),
  cmd(
    "w26",
    "bun run build",
    minutes(1),
    {
      description: "Build the site",
      output:
        "vite v7 building for production...\ntransforming (412) src/routes/t.$id.tsx\n",
    },
    "running"
  ),
]).advisor = "claude-fable-5-2";
// An ask about words far up a long conversation: its About goes there, and the way down is the way back to it.
asks.push({
  id: "ask-rows",
  kind: "choice",
  title: "Rerun the failing spec?",
  body: "One spec fails in checkout; a rerun tells a flake from a break.",
  options: ["Rerun it", "Leave it", "Something else…"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-rows", host: "mac" },
  createdAt: iso(minutes(1)),
  about: {
    item: "w6",
    title: "The suite ran: 228 pass, one spec fails in checkout.",
  },
});
asks.push({
  id: "ask-rows-run",
  kind: "run",
  title: "Run a command",
  body: "To see the spec fail before the fix. It prints for a few seconds.",
  command:
    "printf 'lint ok\\nunit ok\\nsystem: 1 failure\\n' && sleep 4 && exit 1",
  options: ["Run", "Reject", "Something else…"],
  terms:
    "Runs as you, outside the task's limits, in /Users/you/Zero. Its output goes to the task.",
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-rows", host: "mac" },
  createdAt: iso(minutes(1)),
});
// A task in trouble (model.rs `failure`, `usage`, `stalled`, `stuck`): a turn that failed, a usage limit, a stall.
Object.assign(
  session("s-failed", "Failed: push the branch", "idle", [
    user("t1", "Push the branch and open the pull request.", minutes(7)),
    cmd(
      "t2",
      "git push -u origin fix/cart-total",
      minutes(6),
      {
        exitCode: 128,
        output: "fatal: unable to access: Could not resolve host\n",
      },
      "failed"
    ),
    {
      id: "t3",
      kind: {
        type: "notice",
        text: "The turn failed: the network dropped while Claude Code was answering, see [the status page](https://status.example.com/incidents/a-very-long-address-that-never-shows).",
        error: true,
      },
      status: "done",
      at: minutes(6),
    },
  ]),
  {
    failure: {
      kind: "network",
      message: "the network dropped while Claude Code was answering",
      again: "Zero tries again in a minute.",
    },
  }
);
Object.assign(
  session("s-limit", "Limited: write the release notes", "idle", [
    user(
      "u1",
      "Write the release notes for 2.4 from the merged pull requests.",
      minutes(5)
    ),
    cmd("u2", "gh pr list --state merged --limit 40", minutes(4), {
      output: "#151 Fix the cart total\n",
    }),
  ]),
  {
    usage: {
      limited: true,
      resetsAt: Math.floor(minutes(-90) / 1000),
      windows: [
        { name: "5 hours", used: 1, resetsAt: Math.floor(minutes(-90) / 1000) },
      ],
    },
    failure: { kind: "limit", message: "You hit your limit" },
  }
);
Object.assign(
  session("s-stuck", "Stuck: run the system specs", "working", [
    user("v1", "Run the system specs.", minutes(40)),
    cmd(
      "v2",
      "bin/rspec spec/system",
      minutes(39),
      { output: "Capybara starting Puma...\n" },
      "running"
    ),
  ]),
  {
    stalled: "A command has run for 30 minutes without printing anything.",
    stuck: "v2",
  }
);
// Its agent still starting; one only thinking so far; an answer that runs right to left; a held event and words
// before an ask.
session("s-starting", "Starting: read the logs", "starting", [
  user("st1", "Read last night's logs.", minutes(1)),
]);
session("s-thinking", "Thinking: plan the split", "working", [
  user("th1", "Plan how to split the billing service.", minutes(1)),
  {
    id: "th2",
    kind: { type: "reasoning", text: "Two seams: invoices and payouts." },
    status: "running",
    at: minutes(1),
  },
]);
session("s-rtl", "Right to left, held, before an ask", "idle", [
  user("rl1", "اكتب ملخصا قصيرا", minutes(30)),
  agent("rl2", "هذا ملخص قصير للتغييرات في هذا الإصدار.", minutes(29)),
  user("rl3", "Ask me before you ship.", minutes(20)),
  cmd("rl4", "git log --oneline -5", minutes(19), { output: "a1 one\n" }),
  agent(
    "rl5",
    "Two ways to ship it: **now**, behind the flag, or after the freeze.",
    minutes(18),
    false
  ),
  agent("rl6", "[zero: asked ab12cd]", minutes(18)),
  {
    id: "held-1",
    kind: {
      type: "notice",
      text: "<!-- from: s-w-ui -->\nWorker Web UI finished: the rail is in",
      error: false,
    },
    status: "done",
    at: minutes(10),
  },
  {
    id: "held-2",
    kind: {
      type: "notice",
      text: "<!-- from: s-w-beta -->\nWorker Beta daemon finished: the ops are in",
      error: false,
    },
    status: "done",
    at: minutes(9),
  },
]);
session("s-readme", "Tidy the README", "idle", [
  user(
    "r1",
    "Tidy the README: shorter install steps, and a section on the CLI. Like this one: [Image #1] (and the clip [Video #1]).",
    minutes(90),
    ["/Users/you/Zero/screenshot.png"]
  ),
  command("r2", "wc -l README.md", minutes(89)),
  agent(
    "r3",
    "Done. The install steps are three lines now, and **The CLI** lists every command with one example each:\n\n| Command | What it does |\n|---|---|\n| `zero ask` | Asks the user |\n| `zero note` | Says where the task stands |\n\nNothing else changed.\n\n[zero: done]",
    minutes(80)
  ),
  // Its images open in the viewer, its pills and tokens drawn as the Mac's; a video sent from the Mac, its line hidden.
  user(
    "r4",
    '/review the new screenshots: [Image #1] is the old page, [Image #2] the new one. Run @review after, and see the clip [Video #1].\n\n[Video #1: /Users/you/Zero/clip.mov, 0:12 long, 1920×1080. Stills from it: [Image #3] at 0:00, [Image #4] at 0:06. It\'s a video: cut the frames you need with `zero video "/Users/you/Zero/clip.mov"`.]',
    minutes(70),
    [
      `${SHOTS}old.png`,
      `${SHOTS}new.png`,
      `${SHOTS}clip-0.jpg`,
      `${SHOTS}clip-6.jpg`,
    ]
  ),
  agent(
    "r5",
    "Reviewed: the new page keeps `--gap` at 6 px, and [the pull request](https://github.com/example/zero/pull/12) has both shots.\n\n[zero: done]",
    minutes(69)
  ),
]);

task("s-readme").done = true;

// The archive: each task put away, when, and the task it went with (a worker archived with its lead).
let shelf: { session: Session; at: number; with: string | null }[] = [];
const shelve = (s: Session, at: number, with_: string | null = null) => {
  sessions.delete(s.id);
  shelf.push({ session: s, at, with: with_ });
};
shelve(
  session("s-old-billing", "Move billing to the new page", "idle", [
    user("ob1", "Move billing to the new page.", minutes(3000)),
  ]),
  minutes(2880)
);
shelve(
  Object.assign(session("s-old-billing-1", "Billing form", "idle", []), {
    parent: "s-old-billing",
  }),
  minutes(2880),
  "s-old-billing"
);
shelve(
  Object.assign(session("s-old-billing-2", "Billing tests", "idle", []), {
    parent: "s-old-billing",
  }),
  minutes(2880),
  "s-old-billing"
);
shelve(
  session("s-old-parser", "Try the new Markdown parser", "idle", [
    user("op1", "Try the new Markdown parser.", minutes(1500)),
  ]),
  minutes(1440)
);
shelve(
  Object.assign(session("s-old-spike", "Spike: relay over QUIC", "idle", []), {
    parent: "s-lead",
  }),
  minutes(600)
);

// A lead and its team: workers in each state, one leading a worker of its own (no row of its own in the sidebar).
Object.assign(
  session("s-lead", "Ship the web slice", "working", [
    user(
      "l1",
      "Ship the web slice: the browser UI, the daemon's side, and the Linux build.",
      minutes(240)
    ),
    agent(
      "l2",
      "Three workers are on it: the UI, the daemon and the Linux build.",
      minutes(30),
      false
    ),
  ]),
  // Its issues' board (`zero issue`): one on the user, the rest at work, waiting or done.
  {
    issues: [
      issue(
        "WEB-12",
        "you",
        "The grant table is written; the token's lifetime is open.",
        minutes(25),
        {
          needs: "Pick the token's lifetime",
          fields: [{ name: "Merge risk", value: "Medium" }],
        }
      ),
      issue(
        "WEB-9",
        "working",
        "Item 5 of 10: the issues' board on a lead.",
        minutes(50),
        { pr: "https://github.com/you/zero/pull/412" }
      ),
      issue(
        "WEB-14",
        "waiting",
        "On the Linux build's test run.",
        minutes(200)
      ),
      issue("WEB-3", "parked", "After the release.", minutes(900)),
      issue("WEB-7", "done", "Merged.", minutes(1500), {
        pr: "https://github.com/you/zero/pull/398",
        fields: [{ name: "Merge risk", value: "Low" }],
      }),
    ],
  }
);
// The lead's details pane (Details.tsx): its ticket, branch and attributes, when it wakes, what it follows (an issue with
// a change in two repos, a merged one, a thread and a channel), what it left running and what its processes use.
Object.assign(task("s-lead"), {
  ticket: "WEB-12",
  branch: "web-slice",
  attributes: { Bench: "blue-fox", Docs: "https://withzero.dev/docs/guide" },
  wakes: Math.floor(minutes(-45) / 1000),
});
const followed = (
  topic: string,
  gist: string,
  name = "",
  state = "",
  closed = false,
  more: Json = {}
) => ({
  session: "s-lead",
  topic,
  mine: false,
  about: [],
  at: minutes(200) / 1000,
  summary: gist,
  name,
  state,
  closed,
  lastPoll: minutes(1) / 1000,
  nextPoll: 0,
  new: false,
  detail: "",
  ...more,
});
const follows: ReturnType<typeof followed>[] = [
  followed(
    "linear/WEB-12",
    "WEB-12 Grant table · In Progress https://linear.app/you/issue/WEB-12",
    "Grant table",
    "In Progress"
  ),
  followed(
    "github/you/zero#412",
    "WEB-12: Write the grant table · open https://github.com/you/zero/pull/412",
    "WEB-12: Write the grant table",
    "open"
  ),
  followed(
    "github/you/site#40",
    "WEB-12 Write the grant table · open https://github.com/you/site/pull/40",
    "WEB-12 Write the grant table",
    "open"
  ),
  followed(
    "github/you/zero#398",
    "Bump Vite · merged https://github.com/you/zero/pull/398",
    "Bump Vite",
    "merged",
    true,
    { error: "GitHub answered 502" }
  ),
  followed(
    "slack/C0TEAM/1764590000.000100",
    "Release thread in #zero https://you.slack.com/archives/C0TEAM/p1764590000000100"
  ),
  followed("slack/C0TEAM", "#zero https://you.slack.com/archives/C0TEAM"),
];
const left: Record<string, Left> = {
  "s-lead": {
    task: "s-lead",
    archived: false,
    settled: false,
    things: [
      {
        id: "p1",
        kind: "process",
        name: "bun run dev --port 5173",
        since: minutes(40),
        memory: 210 * 1024 ** 2,
        cpu: 1.5,
      },
      {
        id: "sim1",
        kind: "simulator",
        name: "iPhone 17 Pro",
        since: minutes(190),
        memory: 1.2 * 1024 ** 3,
        cpu: 0,
      },
    ],
  },
};
// A settled task's (done) left: what the sidebar's Tasks menu lists under Left running.
left["s-readme"] = {
  task: "Tidy the README",
  archived: false,
  settled: true,
  things: [
    {
      id: "c1",
      kind: "container",
      name: "readme-preview (compose)",
      since: minutes(300),
      memory: 380 * 1024 ** 2,
      cpu: 0,
    },
    {
      id: "p2",
      kind: "process",
      name: "python3 -m http.server 8000",
      since: minutes(290),
      memory: 24 * 1024 ** 2,
      cpu: 0,
    },
  ],
};
// Dev servers zerod runs for tasks (servers.rs), one per state: the lead's running and failed ones, a worker's
// starting one, a port another task exposed, one being stopped, and one asleep.
const servers: Server[] = [
  {
    id: "srv1",
    name: "web",
    task: "s-lead",
    cwd: "/Users/you/zero/web",
    command: "bun run dev --port {port}",
    port: 41_003,
    link: "http://localhost:41003",
    hosts: [],
    state: "running",
    restarts: 0,
    since: minutes(38),
  },
  {
    id: "srv2",
    name: "api",
    task: "s-lead",
    cwd: "/Users/you/zero/api",
    command: "cargo run -- --port {port}",
    port: 41_004,
    link: "http://localhost:41004",
    hosts: [],
    state: "failed",
    restarts: 3,
    since: minutes(12),
  },
  {
    id: "srv3",
    name: "docs",
    task: "s-w-ui",
    cwd: "/Users/you/zero/site",
    command: "bunx vite --port {port}",
    port: 41_005,
    link: "http://localhost:41005",
    hosts: [],
    state: "starting",
    restarts: 0,
    since: minutes(1),
  },
  {
    id: "srv4",
    name: "storybook",
    task: "s-dark",
    cwd: "/Users/you/zero/web",
    command: "",
    port: 6006,
    link: "http://localhost:6006",
    hosts: [],
    state: "exposed",
    restarts: 0,
    since: minutes(90),
  },
  {
    id: "srv5",
    name: "preview",
    task: "s-spec",
    cwd: "/Users/you/zero/web",
    command: "bun run preview --port {port}",
    port: 41_006,
    link: "http://localhost:41006",
    hosts: [],
    state: "stopping",
    restarts: 1,
    since: minutes(5),
  },
  {
    id: "srv6",
    name: "shop",
    task: "s-dark",
    cwd: "/Users/you/zero/web",
    command: "bun run dev --port {port}",
    port: 41_007,
    link: "http://localhost:41007",
    hosts: [],
    state: "starting",
    asleep: true,
    restarts: 0,
    since: minutes(60),
  },
];
const serverLog: Record<string, string> = {
  web: "VITE v7.1.2  ready in 412 ms\n  ➜  Local:   http://localhost:41003/\n  ➜  press h + enter to show help\n12:04:31 [vite] hmr update /src/components/details-pane.tsx",
  api: 'error[E0425]: cannot find value `grants` in this scope\n  --> src/main.rs:42:9\nerror: could not compile `api` (bin "api") due to 1 previous error\nexited with status 101; failed after 3 exits in 5 minutes',
  docs: "$ bunx vite --port 41005\nresolving dependencies…",
  preview: "stopping (SIGTERM to the group)",
};
const uses: Record<string, Uses> = {
  "s-lead": {
    cli: { memory: 412 * 1024 ** 2, cpu: 12 },
    mcp: { memory: 80 * 1024 ** 2, cpu: 1 },
    commands: { memory: 150 * 1024 ** 2, cpu: 30 },
  },
};
Object.assign(
  session("s-w-ui", "Web UI", "working", [
    user("wu1", "Build the browser UI.", minutes(230)),
  ]),
  { parent: "s-lead" }
);
Object.assign(
  session("s-w-beta", "Beta daemon", "idle", [
    user("wb1", "Build zerod's device ops.", minutes(229)),
    agent(
      "wb2",
      "Opened zero#415 for WEB-14. `zero#415` in code stays words.",
      minutes(228)
    ),
  ]),
  // On the lead's WEB-14: its ask and its PR show on that issue (IssueStrip).
  {
    parent: "s-lead",
    ticket: "WEB-14",
    attributes: { PR: "https://github.com/you/zero/pull/415" },
  }
);
Object.assign(
  session("s-w-linux", "Linux track", "idle", [
    user("wl1", "Build zerod on Linux.", minutes(228)),
  ]),
  { parent: "s-lead", done: true }
);
Object.assign(
  session("s-w-grant", "Grant table", "working", [
    user("wg1", "Write grant.md.", minutes(100)),
  ]),
  { parent: "s-w-beta" }
);
asks.push({
  id: "note-lead",
  kind: "note",
  title: "Update",
  body: "Waiting on the Beta daemon's grant table; the UI and Linux build are on track.",
  options: [],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-lead", host: "mac" },
  createdAt: iso(minutes(12)),
});
asks.push({
  id: "ask-worker",
  kind: "choice",
  // Its ids link (lib/refs): WEB-14 by the mock's Linear team once connected, zero#415 by the task's PR.
  title: "Merge zero#415 (WEB-14)?",
  body: "Checks pass. you/site#40 follows it; `WEB-15` stays words in code.",
  options: ["Merge", "Not yet"],
  state: "waiting",
  output: "",
  agent: { name: "zerod-s-w-beta", label: "Beta daemon", host: "mac" },
  createdAt: iso(minutes(10)),
});

// A long conversation, for the rail (its ticks, a jump to a message on a page not loaded yet): 36 turns, two pages.
const asked = [
  "Rename the settings keys",
  "Move the theme into its own file",
  "Add a test for the switch",
  "Check the header in dark mode",
  "Drop the old toggle",
  "Tidy the imports",
];
session(
  "s-long",
  "Polish the Settings page",
  "idle",
  Array.from({ length: 36 }, (_, n) => [
    user(
      `l${n}u`,
      `${asked[n % asked.length]}, round ${n + 1}.`,
      minutes(400 - n * 10)
    ),
    command(`l${n}c`, "rg -n settings src", minutes(399 - n * 10)),
    agent(
      `l${n}a`,
      `Done for round ${n + 1}: ${asked[n % asked.length].toLowerCase()}. **Two files** changed, and the tests pass.`,
      minutes(398 - n * 10)
    ),
  ]).flat()
);

// For the streamed-Markdown check (shots.spec.ts), which never shoots it: its replies pile up run after run.
Object.assign(
  session("s-notes", "Write the release notes", "idle", [
    user("n1", "Write the release notes for 4.2.", minutes(200)),
    agent("n2", "Written in CHANGES.md.", minutes(199)),
  ]),
  // One issue: its board is the strip alone. Started without a project: in a folder of its own in ~/Zero, to move.
  {
    cwd: "/Users/you/Zero/release-notes",
    issues: [
      issue("REL-42", "over", "CHANGES.md is written for 4.2.", minutes(199), {
        needs: "Read it before the tag",
        pr: "https://github.com/you/zero/pull/415",
      }),
    ],
  }
);

// Where it is: its latest note, else its last answer's first line (board.rs `now`); a note's `needs` hands it over.
function own(s: Session) {
  const waiting = asks.filter(
    (a) =>
      a.agent.name === `zerod-${s.id}` &&
      a.state === "waiting" &&
      a.kind !== "note"
  );
  const note = asks.findLast(
    (a) => a.agent.name === `zerod-${s.id}` && a.kind === "note"
  );
  const said = s.items.findLast((i) => i.kind.type === "agent");
  const reply =
    said?.kind.type === "agent" ? said.kind.text.split("\n")[0] : undefined;
  const last = said?.id;
  const replied = last && s.seen === last ? "read" : "answered";
  // Paused shows whatever it was doing (board.rs `paused`). The user's status (a confirmed note) is taken over all but a
  // pause and an open ask, and Done not over a running turn.
  const marked =
    s.mark && !(s.mark === "done" && s.status === "working")
      ? s.mark
      : undefined;
  // With nothing marked: handed over, in a terminal, at work, done, else answered or read.
  const ownState = () => {
    if (note?.needs) {
      return "handed";
    }
    if (s.terminal) {
      return "inTerminal";
    }
    if (s.status === "working") {
      return "working";
    }
    return s.done ? "done" : replied;
  };
  let state = marked ?? ownState();
  // Its issues' rows (board.rs `fresh`, the user's last word not weighed): one on the user needs them; one over to
  // them hands it over, unless something needs them more or it's done.
  const over = s.issues?.find((i) => i.state === "over");
  if (s.issues?.some((i) => i.state === "you")) {
    state = "needsYou";
  } else if (over && !BEFORE_HANDED.has(state) && state !== "done") {
    state = "handed";
  }
  if (s.paused) {
    state = "paused";
  } else if (waiting.length || s.approvals.length) {
    state = "needsYou";
  }
  const open = waiting.map((a) => ({
    id: a.id,
    title: a.title,
    kind: a.kind,
    command: a.command,
  }));
  return {
    state,
    asks: open,
    now: note?.body ?? reply ?? null,
    needs:
      note?.needs ??
      (over && state === "handed" ? `${over.ticket}: ${over.text}` : null),
  };
}
// The states that need the user more than Over to you does (board.rs State's order).
const BEFORE_HANDED = new Set([
  "needsYou",
  "trouble",
  "blocked",
  "working",
  "inTerminal",
  "handed",
]);
// Its workers and theirs, as board.rs gathers a lead's team.
const team = (leadId: string): Session[] =>
  [...sessions.values()]
    .filter((w) => w.parent === leadId)
    .flatMap((w) => [w, ...team(w.id)]);
// A lead's row: its own state, raised by a worker that needs the user (board.rs's `state` against `own`).
function row(s: Session) {
  const mine = own(s);
  const members = team(s.id).map((w) => ({
    session: w.id,
    place: "",
    ...own(w),
    ...queueOn(w),
    ...(w.next && { next: w.next }),
  }));
  const state =
    !s.paused && members.some((m) => m.state === "needsYou")
      ? "needsYou"
      : mine.state;
  const all = [...mine.asks, ...members.flatMap((m) => m.asks)];
  const base = {
    session: s.id,
    task: s.label,
    workspace: s.workspace ?? "zero",
    provider: s.provider,
    at: s.items.at(-1)?.at ?? now(),
    place: "",
    online: s.status !== "offline",
    state,
    own: mine.state,
    now: mine.now,
    needs: mine.needs,
    asks: all,
    workers: members.length,
    team: members,
    ...queueOn(s),
    ...(s.next && { next: s.next }),
    ...(s.wakes && { wakes: s.wakes }),
  };
  // A failed turn puts its lead in trouble, with what went wrong (the board's `trouble`), unless it needs the user.
  const failed = s.failure?.message;
  return failed && state !== "needsYou"
    ? { ...base, state: "trouble", own: "trouble", trouble: failed }
    : base;
}
// Not running, last known Waiting: its row says Offline (Bar.swift `shown`).
Object.assign(
  session("s-off", "Draft the changelog", "offline", [
    user("of1", "Draft the changelog.", minutes(400)),
    agent("of2", "Waiting on the release date.", minutes(399)),
  ]),
  { mark: "waiting" }
);

// The workspaces, in the user's order (workspaces.rs): Zero always first and always there, one with a very long name,
// one with an emoji, a couple with none of their tasks.
const workspaces: Workspace[] = [
  { id: "zero", name: "Zero", glyph: "", color: "" },
  { id: "acme", name: "Acme Web", glyph: "globe", color: "teal" },
  { id: "billing", name: "Billing", glyph: "credit-card", color: "orange" },
  {
    id: "infra",
    name: "Quarterly infrastructure migration and the observability rewrite",
    glyph: "server",
    color: "purple",
  },
  { id: "home", name: "Home", glyph: "🏡", color: "" },
  { id: "mobile", name: "Mobile app", glyph: "mobile", color: "blue" },
  { id: "research", name: "Research", glyph: "flask", color: "green" },
  { id: "writing", name: "Writing", glyph: "pen", color: "" },
];
// The seeds' tasks spread over them, a lead's workers with it; New task's go where they're started (Zero, said none).
for (const [id, workspace] of Object.entries({
  "s-dark": "acme",
  "s-spec": "acme",
  "s-migrate": "billing",
  "s-held": "billing",
  "s-index": "infra",
  "s-readme": "home",
  "s-notes": "writing",
  "s-off": "writing",
})) {
  const s = sessions.get(id);
  if (s) {
    s.workspace = workspace;
  }
}
const workspacesChanged = () => everyone({ event: "workspaces" });

// MOCK_STRESS=1, for the rail's and the selector's stress shots: thirteen workspaces (one with neither glyph nor colour),
// forty more tasks over them, a few needing the user, and OpenCode with two dozen models, one with a very long name.
const stress = !!process.env.MOCK_STRESS;
if (stress) {
  workspaces.push(
    { id: "ops", name: "Ops", glyph: "", color: "" },
    { id: "design", name: "Design system", glyph: "palette", color: "pink" },
    { id: "support", name: "Support", glyph: "chat", color: "yellow" },
    { id: "data", name: "Data", glyph: "chart", color: "red" },
    { id: "legal", name: "Legal", glyph: "📜", color: "gray" }
  );
  const verbs = [
    "Fix",
    "Add",
    "Tidy",
    "Rename",
    "Test",
    "Document",
    "Speed up",
    "Remove",
  ];
  const things = [
    "the login form",
    "the billing page",
    "the CSV export",
    "search",
    "the onboarding mail",
    "rate limits",
    "the status page",
    "dark mode in Settings",
  ];
  for (let n = 0; n < 40; n += 1) {
    const id = `s-many-${n}`;
    const s = session(
      id,
      `${verbs[n % 8]} ${things[(n * 3) % 8]}`,
      n % 7 === 0 ? "working" : "idle",
      [
        user(`${id}-1`, "Have a look at it.", minutes(300 - n * 7)),
        agent(`${id}-2`, "Done: it's in.", minutes(299 - n * 7)),
      ]
    );
    s.workspace = workspaces[n % workspaces.length].id as string;
    if (n % 9 === 4) {
      asks.push({
        id: `ask-many-${n}`,
        kind: "choice",
        title: "Ship it?",
        body: "",
        options: ["Ship", "Not yet"],
        state: "waiting",
        output: "",
        agent: { name: `zerod-${id}`, host: "mac" },
        createdAt: iso(minutes(30 - n / 2)),
      });
    }
  }
}

// What the user answered today, for the Inbox's Answered list: zerod keeps an answered ask a day (inbox.rs `window`).
asks.push(
  {
    id: "ask-done-1",
    kind: "choice",
    title: "Merge the README tidy-up?",
    body: "",
    options: ["Merge", "Not yet"],
    state: "answered",
    answer: "Merge",
    choice: 0,
    output: "",
    agent: { name: "zerod-s-readme", host: "mac" },
    createdAt: iso(minutes(95)),
    answeredAt: iso(minutes(80)),
  },
  {
    id: "ask-done-2",
    kind: "question",
    title: "Which release does this go in?",
    body: "4.2 or 4.3",
    options: [],
    state: "answered",
    answer: "4.2, with the changelog",
    output: "",
    agent: { name: "zerod-s-notes", host: "mac" },
    createdAt: iso(minutes(70)),
    answeredAt: iso(minutes(41)),
  },
  {
    id: "ask-done-3",
    kind: "choice",
    title: "Retry the flaky spec on CI?",
    body: "",
    options: ["Retry", "Skip"],
    state: "expired",
    output: "",
    agent: { name: "zerod-s-spec", host: "mac" },
    createdAt: iso(minutes(300)),
  }
);

// Its queue as board.rs puts it on a row: left out when empty, `held` only when held.
const queueOn = (s: Session) => ({
  ...(s.queue?.length && { queued: s.queue }),
  ...(s.held && { held: true }),
});
// The next queued message, as zerod sends it on as a turn ends: one turn each, none while held.
function drain(s: Session) {
  const next = !s.held && s.queue?.shift();
  if (next) {
    post(s, next.text, next.images, next.id);
  }
}
// A message of the user's into the conversation, under the app's id for it, and the agent's answer.
function post(
  s: Session,
  text: string,
  images: string[] | undefined,
  sent?: string
) {
  // Behind a long command, the CLI holds it: written, not yet read by the model (zerod's `delivery`).
  const held = s.stuck && !text.startsWith("<!-- from: ");
  const kind: ItemKind = {
    type: "user",
    text,
    sent,
    ...(images?.length && { images }),
    ...(held && { delivery: { written: now() } }),
  };
  s.mark = undefined;
  if (held) {
    change(s, {
      type: "item",
      item: { id: `u-${now()}`, kind, status: "done", at: now() },
    });
    return;
  }
  change(s, {
    type: "item",
    item: { id: `u-${now()}`, kind, status: "done", at: now() },
  });
  respond(s, text);
}
// A message of the user's (not a worker's or Zero's), and where it is.
function yourMessage(s: Session, id: string) {
  const at = s.items.findIndex((i) => i.id === id);
  const item = s.items[at];
  if (item?.kind.type !== "user" || item.kind.text.startsWith("<!-- from: ")) {
    throw new Error("That isn't a message of yours");
  }
  return { at, item, kind: item.kind };
}
// What a rewind to `at` removes: it, the answers and the messages after it.
const going = (s: Session, at: number) =>
  s.items
    .slice(at)
    .filter(
      (i) =>
        i.kind.type === "user" ||
        (i.kind.type === "agent" && i.kind.finalAnswer)
    ).length;
const rewindChanges = [
  { path: "src/settings/theme.ts", insertions: 12, deletions: 3 },
  { path: "src/settings/settings.tsx", insertions: 4, deletions: 0 },
];
function task(id: string) {
  const s = sessions.get(id);
  if (!s) {
    throw new Error("No such task");
  }
  return s;
}
const leads = () =>
  [...sessions.values()].filter(
    (s) => !(s.parent || s.savedForLater || s.device)
  );
// A task's address code, as zerod gives it once (lib/task-path.ts): its machine's character (this Mac's "m", a linked
// Mac's by its place in the list) and four characters from its id, in zerod's alphabet.
const CODE_LETTERS = "23456789abcdefghjkmnpqrstuvwxyz";
const codeOf = (s: Pick<Session, "id" | "device">) => {
  let hash = 0;
  for (const c of s.id) {
    hash = (hash * 31 + c.charCodeAt(0)) % 2 ** 20;
  }
  const at = s.device ? macs.findIndex((m) => m.key === s.device) : -1;
  return (
    (at < 0 ? "m" : "abcdefgh"[at]) +
    [1, 31, 31 ** 2, 31 ** 3]
      .map((place) => CODE_LETTERS[Math.floor(hash / place) % 31])
      .join("")
  );
};
// A task as `list` gives it: no items.
const summary = ({ items, ...s }: Session) => ({ ...s, short: codeOf(s) });

let liveBuild = "";
// The account server's state (mockAccount): one user, signed in while `email` is set.
// The machine's own side (its statement, what it keeps) is mock/account.ts.
let account = {
  on: false,
  email: null as string | null,
  pending: null as string | null,
  passkeys: [] as Json[],
  machines: [] as Json[],
  // Each passkey's sealed Secret Keys by machine (apps/account's wrap table): passkey id → signing → blob.
  wraps: {} as Record<string, Record<string, string>>,
};
const BACKUP = "ZB-23456A-BCDEF-GHJKL-MNPQR-STVWX";
const accountRefusal = (status: number, message: string) =>
  Response.json({ message }, { status });
const accountSession = () =>
  account.email
    ? {
        user: { id: "u1", email: account.email },
        session: {
          expiresAt: new Date(now() + 7 * 86_400_000).toISOString(),
          method: "password",
        },
      }
    : null;
type AccountRoute = (body: Json) => Response;
// What anyone may ask, signed in or not.
const openRoutes = new Map<string, AccountRoute>([
  ["/ok", () => Response.json({ ok: true })],
  ["/get-session", () => Response.json(accountSession())],
  [
    "/sign-up/email",
    (body) => {
      account.pending = String(body.email);
      return Response.json({});
    },
  ],
  ["/send-verification-email", () => Response.json({})],
  [
    "/verify-email",
    () => {
      account.email = account.pending ?? "you@example.com";
      account.pending = null;
      return Response.json({});
    },
  ],
  [
    "/sign-in/email",
    (body) => {
      account.email = String(body.email);
      return Response.json({});
    },
  ],
  [
    "/sign-out",
    () => {
      account.email = null;
      return Response.json({});
    },
  ],
  ["/zero/reset/request", () => Response.json({})],
  [
    "/zero/backup/sign-in",
    (body) => {
      if (
        String(body.code).toUpperCase().replace(/[\s-]/gu, "") !==
        BACKUP.replace(/-/gu, "")
      ) {
        return accountRefusal(401, "That backup code isn't right");
      }
      account.email = String(body.email);
      return Response.json({ code: BACKUP });
    },
  ],
]);
// /link's code (lib/link.ts): LINK_CODE redeems to this mock as the machine (the checks' page is on it already, by
// zero.checks.add); USED_CODE was redeemed by another session; any other is unknown. 5 tries a minute, then 429.
const LINK_CODE = "WDJBMJHT";
const USED_CODE = "ZZZZZZZZ";
let linkTries: number[] = [];
function redeemLink(body: Json) {
  linkTries = [...linkTries.filter((t) => now() - t < 60_000), now()];
  if (linkTries.length > 5) {
    return Response.json(
      { code: "RATE_LIMITED", message: "Too many tries. Wait a minute." },
      { status: 429 }
    );
  }
  const code = String(body.code ?? "")
    .toUpperCase()
    .replace(/[\s-]/gu, "");
  if (code === USED_CODE) {
    return Response.json(
      {
        code: "LINK_USED",
        message: "That code was used. Run zero login again.",
      },
      { status: 403 }
    );
  }
  if (code !== LINK_CODE) {
    return Response.json(
      {
        code: "LINK_UNKNOWN",
        message: "No machine has that code. Run zero login again.",
      },
      { status: 403 }
    );
  }
  return Response.json({
    relay: "wss://relay.withzero.dev",
    // The checks' name for this mock as N (mockAddPaired): a real one is 32 hex.
    mac: "mock-n",
    noise: btoa("n".repeat(32)),
    signing: btoa("s".repeat(32)),
    name: THIS_MACHINE.name,
    kind: "linux",
    madeAt: now() - 40_000,
    from: { country: "DE", city: "Frankfurt" },
    here: { country: "GB", city: "London" },
  });
}
// What only the signed-in may ask.
const accountRoutes = new Map<string, AccountRoute>([
  ["/zero/link/redeem", redeemLink],
  ["/zero/devices", () => Response.json(account.machines)],
  ["/passkey/list-user-passkeys", () => Response.json(account.passkeys)],
  ["/zero/backup/new", () => Response.json({ code: BACKUP })],
  // The passkey's sealed keys: the mock's sessions are never a passkey's, so a keep is refused as the server does.
  [
    "/zero/wrap",
    () =>
      Response.json(
        {
          code: "PASSKEY_NEEDED",
          message: "Sign in with that passkey to keep your Secret Key with it.",
        },
        { status: 403 }
      ),
  ],
  [
    "/zero/wrap/drop",
    (body) => {
      for (const kept of Object.values(account.wraps)) {
        delete kept[String(body.signing)];
      }
      return Response.json({ dropped: true });
    },
  ],
  [
    "/passkey/delete-passkey",
    (body) => {
      const id = String(body.id);
      account.passkeys = account.passkeys.filter((k) => k.id !== id);
      const hadKeysFor = Object.keys(account.wraps[id] ?? {});
      delete account.wraps[id];
      return Response.json({ status: true, hadKeysFor });
    },
  ],
  ["/zero/challenge", () => Response.json({ challenge: "0".repeat(64) })],
  [
    "/zero/devices/attach",
    (body) => {
      const first = account.machines.length === 0;
      if (!account.machines.some((m) => m.mac === body.mac)) {
        account.machines.push({
          signing: body.signing,
          noise: body.noise,
          relay: body.relay,
          mac: body.mac,
          ...(body.name ? { name: body.name } : {}),
        });
      }
      return Response.json({ first });
    },
  ],
]);
// /api/auth as apps/account answers the page (lib/account.ts): what the first run needs, nothing more.
async function accountServer(req: Request, path: string): Promise<Response> {
  if (!account.on) {
    return new Response("Not found", { status: 404 });
  }
  const body: Json =
    req.method === "POST" ? await req.json().catch(() => ({})) : {};
  const open = openRoutes.get(path);
  if (open) {
    return open(body);
  }
  if (!account.email) {
    return accountRefusal(401, "Sign in first");
  }
  const route = accountRoutes.get(path);
  return route
    ? route(body)
    : accountRefusal(501, "The mock's account server doesn't do that");
}

const send = (ws: ServerWebSocket<Socket>, message: object) => {
  ws.send(JSON.stringify(message));
};
const everyone = (message: object) => {
  for (const ws of sockets) {
    if (ws.data.subscribed) {
      send(ws, message);
    }
  }
};
// To each subscriber: with `macs`, the other Macs' rows too (federation.rs's board: an away Mac has none).
const rowsFor = (ws: ServerWebSocket<Socket>) => [
  ...leads().map(row),
  ...(ws.data.macs ? macRows() : []),
];
const board = () => {
  for (const ws of sockets) {
    if (ws.data.subscribed) {
      send(ws, { event: "board", rows: rowsFor(ws) });
    }
  }
};

// An issue's row as `zero issue` sets it, its steps from one before it (model.rs Issue::set, shortened).
function issue(
  ticket: string,
  state: IssueState,
  text: string,
  since: number,
  more: Partial<Issue> = {},
  before?: Issue
): Issue {
  const history = [
    ...(before?.history ?? []),
    { state, text, at: since },
  ].slice(-20);
  return {
    ticket,
    state,
    text,
    since: before?.state === state ? before.since : since,
    history,
    ...more,
  };
}
// Each change applied to the session it's for, by its type.
function change(s: Session, event: Change) {
  s.seq += 1;
  switch (event.type) {
    case "item": {
      const at = s.items.findIndex((i) => i.id === event.item.id);
      if (at < 0) {
        s.items.push(event.item);
      } else {
        s.items[at] = event.item;
      }
      break;
    }
    case "delta": {
      const item = s.items.find((i) => i.id === event.item);
      if (item?.kind.type === "command") {
        item.kind.output += event.text;
      } else if (item && "text" in item.kind) {
        item.kind.text += event.text;
      }
      break;
    }
    case "status":
      s.status = event.status;
      break;
    case "approval":
      s.approvals.push(event.approval);
      break;
    case "thread":
      Object.assign(s, {
        model: event.model ?? s.model,
        effort: event.effort ?? s.effort,
      });
      break;
    case "permitted":
      s.permissions = event.permissions;
      break;
    case "terminal":
      s.terminal = event.terminal;
      break;
    case "switched":
      Object.assign(s, {
        provider: event.provider,
        model: event.model,
        effort: event.effort,
      });
      break;
    case "signedIn":
      s.signin = event.signin;
      break;
    case "advised":
      s.advisor = event.advisor;
      break;
    case "placed":
      s.workspace = event.workspace;
      break;
    case "issue":
      s.issues = [
        ...(s.issues ?? []).filter((i) => i.ticket !== event.issue.ticket),
        event.issue,
      ];
      break;
    default:
      break;
  }
  for (const ws of sockets) {
    if (ws.data.subscribed) {
      tell(ws, s, event);
    }
  }
}

// One change as a subscriber hears it: whole, or (summaries asked, the task not opened) as its summary, only when
// that changed beyond its seq (connection.rs subscribe). Archived is said whole either way.
export function tell(ws: ServerWebSocket<Socket>, s: Session, event: Change) {
  const { quiet } = ws.data;
  if (!quiet || quiet.opened.has(s.id) || event.type === "archived") {
    return send(ws, {
      event: "change",
      session: s.id,
      seq: s.seq,
      change: event,
    });
  }
  const { seq: _seq, ...said } = summary(s);
  const latest = JSON.stringify(said);
  if (quiet.said.get(s.id) === latest) {
    return;
  }
  quiet.said.set(s.id, latest);
  send(ws, { event: "summary", conversation: summary(s) });
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const stopped = new Set<string>();

let shot: string | undefined;
let hugeStreaming = false;
let hugePace = 20;
let hugeLoop = false;
// Many tasks replying at once (`mockStreams`, for the bytes a page hears: e2e/quiet.measure.ts): each a turn after
// another, its answer a word every `pace` ms, until `on: false`.
let streams = false;
async function streamTurn(s: Session, pace: number, t = 0): Promise<void> {
  if (!streams) {
    return;
  }
  const id = `${s.id}-t${t}`;
  change(s, { type: "status", status: "working" });
  change(s, {
    type: "item",
    item: {
      id,
      kind: { type: "agent", text: "", finalAnswer: true },
      status: "running",
      at: now(),
    },
  });
  await inTurn(
    Array.from({ length: 40 }, (_, w) => w),
    async (w) => {
      await sleep(pace);
      if (streams) {
        change(s, { type: "delta", item: id, text: `word${w} ` });
      }
    }
  );
  change(s, { type: "status", status: "idle" });
  return streamTurn(s, pace, t + 1);
}

// The lead's steps while mockSteps streams: each with a listing's output, as `zero tasks` gives one.
let stepsPace = 0;
const listing = Array.from(
  { length: 30 },
  (_, n) => `task-${n}  working  Carry on with part ${n} of the plan`
).join("\n");
async function streamSteps(s: Session, n = 0): Promise<void> {
  if (!stepsPace) {
    return;
  }
  const step = command(`stl${n}`, `zero tasks --mine # live ${n}`, now());
  change(s, {
    type: "item",
    item:
      step.kind.type === "command"
        ? { ...step, kind: { ...step.kind, output: listing } }
        : step,
  });
  if (n % 150 === 149) {
    change(s, {
      type: "item",
      item: agent(`stl${n}a`, `Workers checked ${n + 1} times.`, now()),
    });
  }
  await sleep(stepsPace);
  return streamSteps(s, n + 1);
}

// Turn after turn into the huge task while its stream is on: a message, its command's output by line, its answer by word.
async function streamHuge(s: Session) {
  if (hugeLoop) {
    return;
  }
  hugeLoop = true;
  change(s, { type: "status", status: "working" });
  board();
  // One turn after another while the stream is on.
  const nextTurn = async (t: number): Promise<void> => {
    if (!hugeStreaming) {
      return;
    }
    const [message, tool, ran, edited, said] = hugeTurn(t, now());
    for (const item of [message, tool]) {
      change(s, { type: "item", item: { ...item, at: now() } });
    }
    change(s, {
      type: "item",
      item: {
        ...ranWith(ran, { output: "", exitCode: null }),
        status: "running",
        at: now(),
      },
    });
    await inTurn(outputLines(t), async (out) => {
      if (hugeStreaming) {
        await sleep(hugePace);
        change(s, { type: "delta", item: ran.id, text: out });
      }
    });
    const shown = must(
      s.items.find((i) => i.id === ran.id),
      "The huge task's command"
    );
    change(s, {
      type: "item",
      item: { ...ranWith(shown, { exitCode: 0 }), status: "done" },
    });
    change(s, { type: "item", item: { ...edited, at: now() } });
    change(s, { type: "item", item: { ...said, at: now() } });
    const id = `h${t}a`;
    change(s, {
      type: "item",
      item: {
        id,
        kind: { type: "agent", text: "", finalAnswer: true },
        status: "running",
        at: now(),
      },
    });
    await inTurn(answerWords(t), async (word) => {
      if (hugeStreaming) {
        await sleep(hugePace);
        change(s, { type: "delta", item: id, text: word });
      }
    });
    const answered = s.items.find((i) => i.id === id);
    if (answered) {
      change(s, { type: "item", item: { ...answered, status: "done" } });
    }
    return nextTurn(t + 1);
  };
  await nextTurn(s.items.length);
  change(s, { type: "status", status: "idle" });
  board();
  hugeLoop = false;
}

// The fake agent: a step, then its answer read out a few words at a time, until it's done or stopped.
async function turn(s: Session, reply: string, pace = 40) {
  stopped.delete(s.id);
  // A message sent mid-turn runs beside it: only the last to end sets the task idle.
  s.turns = (s.turns ?? 0) + 1;
  change(s, { type: "status", status: "working" });
  board();
  await sleep(300);
  const step = command(`c-${now()}`, "rg -n TODO", now(), "running");
  change(s, { type: "item", item: step });
  await sleep(500);
  edit(s.id, send);
  change(s, {
    type: "item",
    item: { ...ranWith(step, { exitCode: 0 }), status: "done" },
  });
  const id = `a-${now()}`;
  // Running while it streams, as zerod's adapters send a reply, then done with all it said.
  change(s, {
    type: "item",
    item: { ...agent(id, "", now()), status: "running" },
  });
  // Word by word at the pace, until all is said or the user stops it.
  const stream = async (words: string[]): Promise<void> => {
    const [word, ...rest] = words;
    if (word === undefined) {
      return;
    }
    await sleep(pace);
    if (stopped.has(s.id)) {
      change(s, {
        type: "item",
        item: {
          id: `n-${now()}`,
          kind: { type: "notice", text: "Interrupted", error: false },
          status: "done",
          at: now(),
        },
      });
      return;
    }
    change(s, { type: "delta", item: id, text: word });
    return stream(rest);
  };
  await stream(reply.split(AFTER_SPACE));
  const said = s.items.find((i) => i.id === id);
  if (said) {
    change(s, { type: "item", item: { ...said, status: "done" } });
  }
  s.turns -= 1;
  if (s.turns > 0) {
    return;
  }
  // What was picked during the turn, as zerod applies it as the turn ends.
  const { next } = s;
  s.next = undefined;
  if (next?.model || next?.effort) {
    change(s, {
      type: "thread",
      thread: s.id,
      model: next.model,
      effort: next.effort,
    });
  }
  if (next?.permissions) {
    change(s, { type: "permitted", permissions: next.permissions });
  }
  if (next?.advisor !== undefined) {
    change(s, { type: "advised", advisor: next.advisor || null });
  }
  change(s, { type: "status", status: "idle" });
  board();
  drain(s);
}

// What "long reply" says at the end: long enough to see the read-out's pace, with each kind of block in it.
const LONG_ANSWER = [
  "The total was off by a cent because **each line was rounded** before they were added, not once at the end. Two places did it, and both now keep cents as whole numbers until the very last step.",
  "## What changed",
  "1. `lines.rs` sums the cents as `u64` and rounds once.\n2. `cart.ts` does the same in the page, so the two never disagree.\n3. The receipt reads the total from the server instead of adding it again.",
  "The parser's part, for reference:",
  "```rust\nfn total(items: &[Item]) -> u64 {\n    // Rounded once, at the end.\n    items.iter().map(|i| i.cents).sum()\n}\n```",
  "| File | Lines | Why |\n| --- | --- | --- |\n| lines.rs | 4 | sum in cents |\n| cart.ts | 2 | the same in the page |\n| receipt.ts | 3 | one source of truth |",
  "> A cart of 3 items at $3.33 now totals $9.99, as the receipt says, where it said $10.00 before.",
  "I ran the whole suite twice: 412 tests pass. One test was wrong in the same way (it expected the rounded sum) and is fixed with the rest. Nothing else reads the old total, so there is no migration to run.",
  "Next, if you want: the same rounding happens in the **refund** path, which I left alone as it wasn't asked for.",
].join("\n\n");

// A reply as a CLI streams it ("long reply 8": its answer eight times over): a note, a step, then the answer in small uneven pieces (2 to 14 characters), mostly
// 15-40 ms apart with a longer pause now and then; written as commentary, and the turn's answer only once it ends.
async function longReply(s: Session, times = 1) {
  stopped.delete(s.id);
  s.turns = (s.turns ?? 0) + 1;
  change(s, { type: "status", status: "working" });
  board();
  // Piece by piece, one after another: each waits on the one before it.
  const pieces = async (item: string, text: string): Promise<void> => {
    if (!text || stopped.has(s.id)) {
      return;
    }
    const size = 2 + Math.floor(Math.random() * 13);
    change(s, { type: "delta", item, text: text.slice(0, size) });
    await sleep(Math.random() < 0.05 ? 400 : 15 + Math.random() * 25);
    return pieces(item, text.slice(size));
  };
  await sleep(300);
  const note = `n-${now()}`;
  change(s, {
    type: "item",
    item: { ...agent(note, "", now(), false), status: "running" },
  });
  await pieces(note, "Let me look at where the total is worked out first.");
  change(s, {
    type: "item",
    item: { ...(s.items.find((i) => i.id === note) as Item), status: "done" },
  });
  const step = command(`c-${now()}`, "rg -n total src", now(), "running");
  change(s, { type: "item", item: step });
  await sleep(700);
  change(s, {
    type: "item",
    item: { ...ranWith(step, { exitCode: 0 }), status: "done" },
  });
  const id = `a-${now()}`;
  change(s, {
    type: "item",
    item: { ...agent(id, "", now(), false), status: "running" },
  });
  await pieces(id, new Array(times).fill(LONG_ANSWER).join("\n\n"));
  const said = s.items.find((i) => i.id === id);
  if (said?.kind.type === "agent") {
    change(s, {
      type: "item",
      item: {
        ...said,
        kind: { ...said.kind, finalAnswer: true },
        status: "done",
      },
    });
  }
  s.turns -= 1;
  change(s, { type: "status", status: "idle" });
  board();
  drain(s);
}

// As zerod's fake agent: "ask me" asks Yes or No first, "approve me" asks to run a command, "slow" answers at
// length and slowly (for Stop); anything else is answered "Fake reply to: <words>". The mock's own: "markdown"
// streams a reply with bold, code, a link and an image in it.
function respond(s: Session, text: string) {
  // The mock's own: "approve my edit" asks to change three files.
  if (APPROVE_MY_EDIT.test(text)) {
    const approval: MockApproval = {
      id: `ap-${now()}`,
      item: null,
      kind: "fileChange",
      title: "Edit the theme",
      command: null,
      cwd: s.cwd,
      reason: "Settings gets its theme switch",
      changes: sampleChanges,
      choices: [
        { id: "allow", label: "Allow", kind: "allow" },
        { id: "deny", label: "Deny", kind: "deny" },
      ],
    };
    change(s, { type: "status", status: "waiting" });
    change(s, { type: "approval", approval });
    everyone({ event: "ask", ask: copy(s, approval) });
    board();
    return;
  }
  if (APPROVE_ME.test(text)) {
    const approval: MockApproval = {
      id: `ap-${now()}`,
      item: null,
      kind: "command",
      title: "Run rm -rf build",
      command: "rm -rf build",
      cwd: s.cwd,
      reason: "Clear the old build first",
      changes: [],
      choices: [
        { id: "allow", label: "Allow", kind: "allow" },
        { id: "deny", label: "Deny", kind: "deny" },
        { id: "stop", label: "Deny and stop", kind: "stop" },
      ],
    };
    change(s, { type: "status", status: "waiting" });
    change(s, { type: "approval", approval });
    everyone({ event: "ask", ask: copy(s, approval) });
    board();
    return;
  }
  // The mock's own: "long reply" streams as a CLI does (lib/playback reads it out at its own pace).
  const long = LONG_REPLY.exec(text);
  if (long) {
    longReply(s, Number(long.groups?.times ?? 1));
    return;
  }
  // The mock's own: "code block" streams fenced code (Rust, TypeScript, an unknown language), a list and a table.
  if (CODE_BLOCK.test(text)) {
    turn(
      s,
      "The fix is in **two places**:\n\n1. The parser, `lines.rs`:\n\n```rust\nfn total(items: &[Item]) -> u64 {\n    // Rounded once, at the end.\n    items.iter().map(|i| i.cents).sum()\n}\n```\n\n2. The page, `cart.ts`:\n\n```ts\nexport const total = (items: Item[]): number =>\n  items.reduce((sum, i) => sum + i.cents, 0);\n```\n\n| File | Lines |\n| --- | --- |\n| lines.rs | 4 |\n| cart.ts | 2 |\n\nAnd the log it printed:\n\n```weird-lang\ntotal = 1999 cents\n```\n\nRun `bun test` once more.",
      90
    );
    return;
  }
  // The mock's own: "math" streams the user's reply with TeX (\( \), \[ \], $…$, a price, code with $).
  if (MATH_REPLY.test(text)) {
    turn(
      s,
      "For every prime power \\(q=p^r\\) and \\(k\\ge1\\), the trace is\n\n\\[ a=q+1-\\#E(\\mathbb F_q). \\]\n\nSo $|a|\\le 2\\sqrt{q}$ by Hasse, and the sum\n\n$$\n\\sum_{n\\ge1} \\frac{a_n}{n^s}\n$$\n\nconverges for $\\Re s > 3/2$. It costs $5 and $10, and `echo $HOME` stays code.",
      90
    );
    return;
  }
  if (MARKDOWN.test(text)) {
    turn(
      s,
      "Here is **the plan** and `bun test` to run it, as [the guide](https://example.com/guide) says. ![The plan](https://example.com/plan.png) Done.",
      150
    );
    return;
  }
  // A step that runs until stopped (stopCommand): a message sent meanwhile waits behind it.
  if (LONG_COMMAND.test(text)) {
    s.turns = (s.turns ?? 0) + 1;
    change(s, { type: "status", status: "working" });
    const step = command(`c-${now()}`, "bun test --watch", now(), "running");
    s.stuck = step.id;
    change(s, { type: "item", item: step });
    board();
    return;
  }
  if (SLOW.test(text)) {
    turn(
      s,
      `A slow reply: ${Array.from({ length: 38 }, (_, n) => `word${n + 1}`).join(" ")} the end.`,
      250
    );
    return;
  }
  if (!ASK_ME.test(text)) {
    turn(s, `Fake reply to: ${text}`);
    return;
  }
  const ask: MockAsk = {
    id: `ask-${now()}`,
    kind: "choice",
    title: "Which one?",
    body: "",
    options: ["Yes", "No"],
    state: "waiting",
    output: "",
    agent: { name: `zerod-${s.id}`, host: "mac" },
    createdAt: iso(now()),
  };
  asks.push(ask);
  everyone({ event: "ask", ask });
  change(s, { type: "status", status: "waiting" });
  board();
}

// Kept images by path (base64), and uploads in parts by their id, as zerod's uploads folder holds them.
// A pad's pasted image, as the Mac keeps it (PadDocument.swift PadImages): in the pads' hidden .assets folder.
const padImage = "/Users/you/.zero/scratchpads/.assets/5c1e0a2b.png";
const files = new Map<string, string>([
  ["/Users/you/Zero/screenshot.png", png(640, 400).toString("base64")],
  [padImage, png(960, 540).toString("base64")],
]);
const parts = new Map<string, Buffer[]>();
const keep = (name: string, data: string) => {
  // As zerod names it (device_ops.rs kept_upload): 4 random bytes in hex, then its name.
  const path = `/Users/you/.zero/uploads/${crypto.randomUUID().slice(0, 8)}-${name.split("/").pop()}`;
  files.set(path, data);
  return path;
};

let started = 0;
// An id the page gave for what it makes (zerod's "the caller names what it makes"): refused when malformed or taken,
// and nothing is made. None given: the mock makes one.
const SHORT_ID = /^[abcdefghijkmnpqrstuvwxyz23456789]{6}$/u;
function callerId(id: unknown, valid: boolean, taken: boolean) {
  if (id === undefined || id === null) {
    return;
  }
  if (!valid) {
    throw new Error(`Not an id zerod makes: ${id}`);
  }
  if (taken) {
    throw new Error("That id is taken");
  }
  return String(id);
}
// A task's: 12 hex digits of ms from a day behind the clock to 5 minutes ahead (the real clock: the page's ids are made
// from it), then 4 more.
const sessionIdOk = (id: unknown) => {
  const off = Number.parseInt(String(id).slice(0, 12), 16) - Date.now();
  return HEX_16.test(String(id)) && off >= -86_400_000 && off <= 300_000;
};

function start(r: Json, parent?: string) {
  // Its browser checked first, as zerod's: a refusal starts nothing.
  const browser = r.browser ? pairedBrowser(String(r.browser)) : undefined;
  const given = callerId(
    r.newSession,
    sessionIdOk(r.newSession),
    sessions.has(String(r.newSession))
  );
  // On another Mac (`device`, its key or short id), as federation.rs forwards it: made there, its id "@<its short id>".
  const there = r.device ? linkedMac(textOf(r, "device")) : undefined;
  const made = given ?? `s-${now()}-${started}`;
  const id = there ? `${made}@${there.short}` : made;
  if (given === undefined) {
    started += 1;
  }
  if (browser) {
    browserPicks.set(id, browser);
  }
  const s = session(
    id,
    maybeTextOf(r, "label") ??
      textOf(r, "prompt").split(" ").slice(0, 5).join(" "),
    "starting",
    []
  );
  Object.assign(s, {
    cwd: r.cwd ?? s.cwd,
    workspace: r.workspace || "zero",
    provider: r.provider ?? "claude",
    permissions: r.permissions ?? "auto",
    model: r.model ?? null,
    effort: r.effort ?? null,
    advisor: r.advisor ?? null,
    ...(r.signin ? { signin: r.signin } : {}),
    ...(there ? { device: there.key, cwd: r.cwd ?? "/Users/them/Zero" } : {}),
  });
  if (parent) {
    s.parent = parent;
  }
  board();
  setTimeout(() => {
    const images = textsOf(r, "images");
    change(s, {
      type: "item",
      item: user(
        `u-${now()}`,
        textOf(r, "prompt"),
        now(),
        images?.length ? images : undefined
      ),
    });
    respond(s, textOf(r, "prompt"));
  }, 200);
  return { session: id };
}
function lead(id: string, parent: string | undefined) {
  const s = sessions.get(id);
  if (!s) {
    throw new Error(`No session ${id}`);
  }
  s.parent = parent;
  board();
  return parent ? { session: id } : null;
}
const spawn = (leadId: string, prompt: string, label?: string) =>
  start({ prompt, label }, leadId);

// Later (later.rs): notes and tasks saved whole, with what zerod refuses and its order: open first, then the newest.
// later.rs's item: what the page lists (src/lib/zero.ts LaterItem), and what it keeps beside it.
type LaterItem = Omit<Later, "artifact"> & {
  artifact: string;
  workspace: string | null;
  saved: number;
  updated: number;
  version: number;
  versions: string[];
};
const seconds = (ms: number) => Math.floor(ms / 1000);
let laterId = 0;
// Scratchpads, as pads.rs keeps them: by id, in folders ("Work/2026"; "" at the top), a revision the hash of the text,
// deleted ones in a trash. Every change tells subscribers `pads`.
interface MockPad {
  content: string;
  folder: string;
  id: string;
  title: string;
  updated: number;
  workspace: string;
}
const padFolders = new Set(["Research", "Work", "Work/2026"]);
const pads: MockPad[] = [
  {
    id: "p1plan",
    title: "Launch plan",
    folder: "Work",
    workspace: "zero",
    updated: 0,
    content:
      "# Launch plan\n\nWhat ships first, and in which order.\n\n## Steps\n\n1. The page\n2. The relay\n3. **The phones**\n\n## Open questions\n\n- [ ] Who reviews the copy?\n- [x] Which relay?\n\nSee [the notes](zero://pad/p2notes#findings).\n",
  },
  {
    id: "p2notes",
    title: "Research notes",
    folder: "Research",
    workspace: "zero",
    updated: 0,
    content:
      '# Research notes\n\n## Findings\n\nPads are read more than they are written.\n\n```ts\nconst pad = await zero.pad("read", { pad: "p2notes" });\n```\n\n| Kind | Count |\n| --- | --- |\n| Pads | 582 |\n',
  },
  {
    id: "p3week",
    title: "Week 48",
    folder: "Work/2026",
    workspace: "zero",
    updated: 0,
    content: "# Week 48\n\nShipped Devices.\n",
  },
  {
    id: "p4inbox",
    title: "Inbox zero",
    folder: "",
    workspace: "zero",
    updated: 0,
    content: "Things to look at.\n",
  },
  {
    id: "p5other",
    title: "Billing ideas",
    folder: "",
    workspace: "billing",
    updated: 0,
    content: "# Billing ideas\n",
  },
  // A long one, to scroll: every kind of block a pad holds.
  {
    id: "p6long",
    title: "Field notes",
    folder: "Research",
    workspace: "zero",
    updated: 0,
    content: `# Field notes\n\n![The board on Monday](<${padImage}>)\n\n${[
      "Monday",
      "Tuesday",
      "Wednesday",
      "Thursday",
      "Friday",
    ]
      .map(
        (day, n) =>
          `## ${day}\n\nRead ${n + 3} pads before writing one. Most of the time went to finding the right section, not to the writing itself, so links to sections matter more than search.\n\n- [x] Read the notes from the day before\n- [${n % 2 ? "x" : " "}] Write down what changed\n- [ ] Hand the open questions to an agent\n\n> An agent reads the whole pad each time; a person reads the part they were sent to.\n\n\`\`\`sh\nzero pad read ${day.toLowerCase()} --section findings\n\`\`\`\n`
      )
      .join("\n")}`,
  },
];
for (const [i, p] of pads.entries()) {
  p.updated = seconds(now()) - (i + 1) * 3600;
}
const trashed: MockPad[] = [];
const revisionOf = (text: string) =>
  bunHash(text).toString(16).padStart(12, "0").slice(0, 12);
interface MockLoop {
  body: string;
  description: string;
  name: string;
  uses: { session: string; role: string; at: number }[];
  workspace: string;
}
const mockLoops: MockLoop[] = [
  {
    name: "review",
    description: "Read the diff as a reviewer before handing it over",
    body: "Read the whole diff once, as someone who never saw the ticket.\n\n- Every claim in the PR body holds\n- No file changed that the task didn't need\n\nThen run @ship-check.\n",
    workspace: "zero",
    uses: [
      { session: "s-gone", role: "worker", at: minutes(2000) },
      { session: "s-dark", role: "lead", at: minutes(300) },
      { session: "s-spec", role: "worker", at: minutes(40) },
    ],
  },
  {
    name: "ship-check",
    description: "",
    body: "Run the checks, then say what they proved and what they didn't.\n",
    workspace: "zero",
    uses: [],
  },
  {
    name: "copy-pass",
    description: "Sentence case, one word for one meaning",
    body: "Go over every string a person reads.\n",
    workspace: "site",
    uses: [],
  },
];
const findLoop = (name: unknown) => {
  const found = mockLoops.find((l) => l.name === name);
  if (!found) {
    throw new Error(`No loop named ${name}`);
  }
  return found;
};
const loopOf = (l: MockLoop) => ({
  ...l,
  children: [
    ...new Set(
      [...l.body.matchAll(/@(?<mention>[a-z0-9-]+)/gu)].map((m) => m[1])
    ),
  ].filter((c) => c !== l.name && mockLoops.some((x) => x.name === c)),
});
const summaryOf = ({ content, ...p }: MockPad) => ({
  ...p,
  link: `zero://pad/${p.id}`,
});
const padOf = (p: MockPad) => ({
  ...summaryOf(p),
  content: p.content,
  revision: revisionOf(p.content),
  sections: sectionsOf(p.content),
});
const findPad = (id: unknown) => {
  const [bare] = String(id ?? "")
    .replace(ZERO_PAD, "")
    .split("#");
  const found = pads.find((p) => p.id === bare);
  if (!found) {
    throw new Error(`No scratchpad ${bare}`);
  }
  return found;
};
// Mid-turn, a switch kept for the next turn: each one given replaces what was kept, and is dropped when it's what the
// task has already.
function keptForNext(
  s: Session,
  provider: string | undefined,
  model: string | undefined,
  effort: string | undefined
) {
  const next = { ...s.next };
  if (provider && provider !== s.provider) {
    next.provider = provider;
    next.model = model;
    next.effort = undefined;
  } else if (model) {
    next.model = model === s.model ? undefined : model;
  }
  if (effort) {
    next.effort = effort === s.effort ? undefined : effort;
  }
  return next;
}
const changedPad = (p: MockPad) => {
  p.updated = seconds(now());
  everyone({ event: "pads" });
  return padOf(p);
};
// A new pad, its title made its folder's own ("Untitled 2"), in the workspace named (by id or name).
function createPad(args: Json) {
  const folder = String(args.folder ?? "").replace(/^\/+|\/+$/gu, "");
  const base = String(args.title ?? "").trim() || "Untitled";
  const titles = new Set(
    pads.filter((p) => p.folder === folder).map((p) => p.title)
  );
  let title = base;
  for (let n = 2; titles.has(title); n += 1) {
    title = `${base} ${n}`;
  }
  const workspace =
    workspaces.find(
      (w) =>
        w.id === args.workspace ||
        String(w.name).toLowerCase() ===
          String(args.workspace ?? "").toLowerCase()
    )?.id ?? "zero";
  const id =
    callerId(
      args.id,
      SHORT_ID.test(String(args.id)),
      pads.some((p) => p.id === args.id)
    ) ?? `p${now().toString(36)}`;
  const made = {
    id,
    title,
    folder,
    content: String(args.content ?? ""),
    updated: 0,
    workspace,
  };
  pads.push(made);
  if (folder) {
    padFolders.add(folder);
  }
  return changedPad(made);
}
// Written over only at the revision given, if one is: else refused, as changed since.
function writePad(args: Json) {
  const p = findPad(args.pad);
  const at = revisionOf(p.content);
  if (args.revision && args.revision !== at) {
    throw new Error(
      `${p.title} changed since revision ${args.revision}; read it again (it's at ${at} now)`
    );
  }
  p.content = String(args.content);
  return changedPad(p);
}
// A folder, and every one it is in.
function addPadFolder(args: Json) {
  const folder = String(args.folder ?? "").replace(/^\/+|\/+$/gu, "");
  if (!folder) {
    throw new Error("folder needs folder");
  }
  const steps = folder.split("/");
  for (let i = 1; i <= steps.length; i += 1) {
    padFolders.add(steps.slice(0, i).join("/"));
  }
  everyone({ event: "pads" });
  return { folders: [...padFolders].sort() };
}
function padTool(tool: string, args: Json) {
  switch (tool) {
    case "list":
      return {
        pads: [...pads]
          .sort(
            (a, b) => b.updated - a.updated || a.title.localeCompare(b.title)
          )
          .map(summaryOf),
        folders: [...padFolders].sort(),
      };
    case "read":
      return padOf(findPad(args.pad));
    case "create":
      return createPad(args);
    case "write":
      return writePad(args);
    case "rename": {
      const p = findPad(args.pad);
      const title = String(args.title ?? "").trim();
      if (!title || PATH_SEPARATOR.test(title)) {
        throw new Error("A title can't be empty or have a slash");
      }
      p.title = title;
      return changedPad(p);
    }
    case "move": {
      const p = findPad(args.pad);
      p.folder = String(args.folder ?? "").replace(/^\/+|\/+$/gu, "");
      if (p.folder) {
        padFolders.add(p.folder);
      }
      return changedPad(p);
    }
    // As zerod's pads.rs `place`: the pad in another workspace, by its id; one zerod doesn't have is refused.
    case "place": {
      const p = findPad(args.pad);
      const to = workspaces.find((w) => w.id === args.workspace);
      if (!to) {
        throw new Error(`No workspace ${args.workspace}`);
      }
      p.workspace = String(to.id);
      return changedPad(p);
    }
    case "delete": {
      const p = findPad(args.pad);
      pads.splice(pads.indexOf(p), 1);
      trashed.push(p);
      everyone({ event: "pads" });
      return { deleted: true };
    }
    case "trash":
      return { pads: trashed.map(summaryOf) };
    case "restore": {
      const p = trashed.find((t) => t.id === args.pad);
      if (!p) {
        throw new Error("Not in the trash");
      }
      trashed.splice(trashed.indexOf(p), 1);
      pads.push(p);
      return changedPad(p);
    }
    case "find": {
      const q = String(args.query ?? "").toLowerCase();
      return pads.flatMap((p) =>
        p.content
          .split("\n")
          .flatMap((text, i) =>
            text.toLowerCase().includes(q)
              ? [{ id: p.id, title: p.title, line: i + 1, text }]
              : []
          )
      );
    }
    case "folder":
      return addPadFolder(args);
    default:
      break;
  }
  throw new Error(`No scratchpad tool ${tool}`);
}

const shelved: LaterItem[] = [];
function saveLater(r: Json): LaterItem {
  const note = String(r.note ?? "").trim();
  if (!note) {
    throw new Error(
      "Something saved for later needs a note: what's to be done, in plain words"
    );
  }
  if (r.from && note.length > 100) {
    throw new Error(`The note is ${note.length} characters; keep it under 100`);
  }
  const given = callerId(
    r.id,
    SHORT_ID.test(String(r.id)),
    shelved.some((i) => i.id === r.id)
  );
  if (given === undefined) {
    laterId += 1;
  }
  const id = given ?? `l${laterId}x`;
  const at = typeof r.at === "number" ? r.at : now();
  const resume = maybeTextOf(r, "resume");
  const item: LaterItem = {
    id,
    note,
    artifact: maybeTextOf(r, "artifact") ?? "",
    from: maybeTextOf(r, "from") ?? null,
    task: maybeTextOf(r, "task") ?? null,
    workspace: maybeTextOf(r, "workspace") ?? null,
    links: textsOf(r, "links") ?? [],
    files: [],
    created: seconds(at),
    saved: at,
    updated: seconds(now()),
    done: false,
    suggested: !r.asked && !!r.from,
    version: 1,
    versions: [],
    link: `zero://later/${id}`,
    ...(resume && { resume }),
  };
  shelved.push(item);
  return item;
}
const laterItem = (id: unknown) => {
  const item = shelved.find(
    (i) => i.id === String(id ?? "").replace("zero://later/", "")
  );
  if (!item) {
    throw new Error(`Nothing saved for later as ${id}`);
  }
  return item;
};
// A task saved whole leaves the board; resumed or put back, it's on it again.
const bringBack = (sessionId?: string) => {
  const s = sessionId && sessions.get(sessionId);
  if (s) {
    s.savedForLater = false;
    board();
  }
};
saveLater({
  note: "Rework the invoices export",
  artifact:
    "## Why\n\nThe export times out past **10,000** rows.\n\n- Stream it\n- Page the query",
  asked: true,
  from: "s-held",
  task: "Rename the billing tables",
  links: ["https://github.com/you/zero/issues/88"],
  at: minutes(90),
});
saveLater({
  note: "Try the relay over QUIC",
  artifact: "",
  asked: true,
  at: minutes(2000),
});
Object.assign(
  saveLater({
    note: "Tidy the README's install steps",
    asked: true,
    at: minutes(4000),
  }),
  { done: true }
);
saveLater({
  note: "Cache the model lists between starts",
  artifact: "Each New task asks Claude Code again.",
  from: "s-lead",
  task: "Ship the web slice",
  at: minutes(45),
});

// The user's home as browseFolders sees it: each folder's folders, A to Z (".zero" hidden, as Zero's own are).
const home = "/Users/you";
const disk: Record<string, string[]> = {
  "/": ["Users"],
  "/Users": ["you"],
  [home]: [".zero", "Code", "Desktop", "Documents", "Zero"],
  [`${home}/.zero`]: [],
  [`${home}/Code`]: ["acme-web", "billing-service", "zero-site"],
  [`${home}/Code/acme-web`]: ["src"],
  [`${home}/Code/acme-web/src`]: [],
  [`${home}/Code/billing-service`]: [],
  [`${home}/Code/zero-site`]: [],
  [`${home}/Desktop`]: [],
  [`${home}/Documents`]: [],
  [`${home}/Zero`]: ["release-notes"],
  [`${home}/Zero/release-notes`]: [],
};
const projects = [
  { path: `${home}/Code/acme-web`, name: "acme-web" },
  { path: `${home}/Code/billing-service`, name: "billing-service" },
];

interface Account {
  cli: string;
  id: string;
  kind: string;
  label: string;
  pending?: boolean;
  plan?: string;
  variable?: string;
}
// MOCK_AGENTS=claude: a machine with only those agents set up (their CLI found, an account); unset, all three.
const setUp = (cli: string) =>
  !process.env.MOCK_AGENTS || process.env.MOCK_AGENTS.split(",").includes(cli);
const accounts: Account[] = (
  [
    {
      id: "c-work",
      cli: "claude",
      kind: "claudeHome",
      label: "you@work.example",
      plan: "max",
    },
    {
      id: "c-home",
      cli: "claude",
      kind: "token",
      label: "you@home.example",
      plan: "pro",
    },
    {
      id: "x-team",
      cli: "codex",
      kind: "codexHome",
      label: "team@chatgpt.example",
      plan: "plus",
    },
    {
      id: "x-new",
      cli: "codex",
      kind: "codexHome",
      label: "Codex",
      pending: true,
    },
    // New task offers an agent only with an account: one for each, so every agent's models can be picked.
    {
      id: "o-go",
      cli: "opencode",
      kind: "apiKey",
      label: "OpenCode Go",
      variable: "OPENCODE_API_KEY",
    },
  ] as Account[]
).filter((a) => setUp(a.cli));
const defaults: Record<string, string> = { claude: "c-work" };
// Their usage as their CLIs last said it (model.rs Usage, Unix seconds): the default near its week's limit, the other at
// its 5-hour one; when a turn last ended on each; the models a provider refused one.
const secs = (ms: number) => Math.floor(ms / 1000);
const usage: Record<string, TaskUsage> = {
  "c-work": {
    limited: false,
    resetsAt: null,
    windows: [
      {
        name: "5 hours",
        used: 0.31,
        resetsAt: secs(now() + 2 * 3_600_000),
        readAt: secs(minutes(4)),
      },
      {
        name: "7 days",
        used: 0.86,
        resetsAt: secs(now() + 2 * 86_400_000),
        readAt: secs(minutes(4)),
      },
    ],
  },
  "c-home": {
    limited: true,
    resetsAt: secs(now() + 47 * 60_000),
    windows: [
      {
        name: "5 hours",
        used: 1,
        resetsAt: secs(now() + 47 * 60_000),
        readAt: secs(minutes(2)),
      },
      {
        name: "7 days",
        used: 0.54,
        resetsAt: secs(now() + 5 * 86_400_000),
        readAt: secs(minutes(2)),
      },
    ],
  },
};
// Turns ended by the hour since 1970 (signins.rs Activity), for 20 weeks: weekdays busier, a quiet run of days, and some
// under a CLI's own name from before accounts were counted. Seeded, so shots stay the same.
const activity: Record<string, Record<number, number>> = {
  "c-work": {},
  "c-home": {},
  codex: {},
};
{
  const today = Math.floor(epoch / 86_400_000);
  for (let d = 0; d < 140; d += 1) {
    const day = today - d;
    const weekday = (day + 4) % 7 < 5;
    if (d > 30 && d < 38) {
      continue;
    }
    const turns = ((day * 7919) % 13) + (weekday ? 6 : 0) - 4;
    if (turns <= 0) {
      continue;
    }
    // The oldest weeks Codex's; then the work and home accounts by turns.
    let id = day % 3 ? "c-work" : "c-home";
    if (d > 110) {
      id = "codex";
    }
    activity[id][day * 24 + 10] = turns;
    if (weekday && turns > 8) {
      activity["c-work"][day * 24 + 15] = turns - 6;
    }
  }
}
const lastTurn: Record<string, number> = {
  "c-work": secs(minutes(3)),
  "c-home": secs(minutes(52)),
};
const refused: Record<string, string[]> = {
  "c-home": ["claude-fable-5-2", "claude-fable-5-2[1m]"],
};
// Sign-ins waiting for the code their page shows (Claude's), and Codex's waiting to be finished on its page.
const awaitingCode = new Set<string>();
// Those that went without signing in, for ten minutes, in zerod's words (signins.rs `failed`): never a cancelled one.
const failed: Record<string, { cli: string; reason?: string; at: number }> = {};
const signins = () => everyone({ event: "signins" });
// Logins whose renewal their CLI refused (`mockSignedOut`): signed out, with lease.rs `RENEWAL_REFUSED` on their rows.
const signedOut = new Set<string>();
// When each login signs out for good (signins.rs SignIn `endsAt`, seconds; null unknown): Claude's about 30 days after
// its sign-in. On the
// page's own clock, not the mock's (its epoch is fixed), as the page compares it with Date.now(): none until a check
// or the user sets one (mockEndsAt {id, in: seconds from now}; no `in` takes it away).
const endsAt: Record<string, number> = {};
let signinIds = 0;
// A pending sign-in, as signins.rs's `pending` saves one.
// The address Codex's browser sign-in ends on (codexSignInCallback).
const CODEX_CALLBACK = /^http:\/\/localhost:1455\/auth\/callback\?.*code=/u;
function pendingSignIn(cli: string, kind: string, label: string) {
  signinIds += 1;
  const signin = { id: `s-${signinIds}`, cli, kind, label, pending: true };
  accounts.push(signin);
  signins();
  return signin;
}
// A /login's account as Claude Code reports it: its email (unless named at the start) and plan.
const loggedIn = (a: Account) => ({
  ...(a.label === "Claude" && { label: "you@login.example" }),
  plan: "max",
});
// Its end: signed in as `as`, or gone, saying why (zerod lets a sign-in go when its CLI ends without one).
// A Codex account signed in again (codexSignIn's `replaces`): its pending id to that account, then, once in, to
// `replaced` (as zerod's: the fresh sign-in goes into the old account, the pending row goes).
let sandbox = "seatbelt";
const replacing: Record<string, string> = {};
const tailscale: {
  installed: boolean;
  running: boolean;
  https: boolean;
  serving: boolean;
  name: string;
  url?: string;
} = {
  installed: true,
  running: true,
  https: true,
  serving: false,
  name: "studio.tail1234.ts.net",
};
// As zerod's signInAtLimit (d34a50f6): the user's choice per account; the default, on but for a team's plan or a key.
const atLimit: Record<string, boolean> = {};
const TEAM_PLAN = /team|business|enterprise/iu;
const atLimitOf = (a: Account) =>
  atLimit[a.id] ?? !(a.kind === "apiKey" || TEAM_PLAN.test(a.plan ?? ""));
const replaced: Record<string, string> = {};
function endSignIn(
  id: string,
  as?: Partial<Account>,
  reason = "the sign-in wasn't finished"
) {
  const at = accounts.findIndex((a) => a.id === id);
  if (at < 0) {
    return;
  }
  const into = replacing[id];
  const old = accounts.find((a) => a.id === into);
  delete replacing[id];
  // zerod's: a login signed in again as another email is refused, the old one left signed out.
  if (as?.label && old?.kind === "claudeHome" && as.label !== old.label) {
    accounts.splice(at, 1);
    failed[id] = {
      cli: "claude",
      reason: `this signed in as ${as.label}, not ${old.label}: add it as a new account instead`,
      at: secs(now()),
    };
  } else if (as && old) {
    old.plan = as.plan ?? old.plan;
    accounts.splice(at, 1);
    replaced[id] = old.id;
    signedOut.delete(old.id);
    if (old.kind === "claudeHome") {
      endsAt[old.id] = secs(Date.now()) + 30 * 86_400;
    }
  } else if (as) {
    accounts[at] = { ...accounts[at], ...as, pending: false };
  } else {
    failed[id] = {
      cli: accounts.splice(at, 1)[0].cli,
      reason,
      at: secs(now()),
    };
  }
  signins();
}

// zerod's settings (server.rs Settings): a few set, the rest unset (zerod's defaults). configure keeps each field not
// given; the write switches are kept apart (vault.rs), and stuck is taken whole (a field left out is its default).
const settings: Json = {
  // The user's rules for commands (run_rules.rs), in the vault beside the write switches.
  runRules: {
    run: [{ words: "bin/rspec" }, { words: "git log", workspace: "zero" }],
    ask: [{ words: "git push" }],
  },
  takeBack: 2,
  ttl: 3600,
  plainAnswers: true,
  models: [
    { cli: "claude", id: "claude-fable-5-2[1m]", name: "Fable 5.2 (1M)" },
  ],
  git: {
    enabled: true,
    login: "zero-agent",
    name: "Zero Agent",
    email: "1234+zero-agent@users.noreply.github.com",
    httpsPush: false,
    folders: [],
  },
};
// The agents' signing key (git.rs public_key): on GitHub's zero-agent, not on anyone else.
const gitPublicKey =
  "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMockKeyForTheChecksOnly0123456789abcdefgh zero-agents";
const writes = { slackPosts: false, linearChanges: false };
// What storage.rs's walk finds, and when the walk a change starts ends (the change lands then).
const MB = 2 ** 20;
const storageKinds: {
  kind: string;
  count: number;
  size: number | null;
  clear: { count: number; size: number | null; loses?: string } | null;
  keeps: { count: number; size: number | null; why: string };
}[] = [
  {
    kind: "transcripts",
    count: 14,
    size: 182 * MB,
    clear: null,
    keeps: { count: 14, size: 182 * MB, why: "Active tasks use them" },
  },
  {
    kind: "archived",
    count: 61,
    size: 940 * MB,
    clear: null,
    keeps: {
      count: 61,
      size: 940 * MB,
      why: "Remove archived tasks from the archive",
    },
  },
  {
    kind: "snapshots",
    count: 412,
    size: null,
    clear: {
      count: 296,
      size: null,
      loses:
        "Archived tasks cannot rewind after git cleans the project, by default after two weeks",
    },
    keeps: {
      count: 116,
      size: null,
      why: "Active tasks rewind with them, or another Zero on this Mac made them",
    },
  },
  {
    kind: "uploads",
    count: 38,
    size: 54 * MB,
    clear: {
      count: 31,
      size: 41 * MB,
      loses: "Archived tasks lose these pictures and files",
    },
    keeps: {
      count: 7,
      size: 13 * MB,
      why: "An active task uses them, or they are less than one hour old",
    },
  },
  {
    kind: "media",
    count: 120,
    size: 23 * MB,
    clear: {
      count: 0,
      size: 0,
      loses: "Archived tasks lose these pictures and files",
    },
    keeps: {
      count: 120,
      size: 23 * MB,
      why: "An active task uses them, or they are less than one hour old",
    },
  },
  {
    kind: "logs",
    count: 75,
    size: 310 * MB,
    clear: { count: 52, size: 288 * MB },
    keeps: {
      count: 23,
      size: 22 * MB,
      why: "Active tasks write them, or Zero wrote them in the last week",
    },
  },
];
const worktrees = [
  {
    path: "/Users/me/zero/.claude/worktrees/rewind-bar",
    project: "/Users/me/zero",
    branch: "rewind-bar",
    tasks: [{ id: "s-lead", state: "live" }],
    size: 412 * MB,
    dirty: true,
    unpushed: 0,
    removable: false,
    force: false,
    why: "An active task uses it",
  },
  {
    path: "/Users/me/zero/.claude/worktrees/relay-quic",
    project: "/Users/me/zero",
    branch: "relay-quic",
    tasks: [{ id: "s-old-spike", state: "archived" }],
    size: 388 * MB,
    dirty: true,
    unpushed: 2,
    removable: true,
    force: true,
    why: "It has changes that are not committed or not pushed",
  },
  {
    path: "/Users/me/zero/.claude/worktrees/old-docs",
    project: "/Users/me/zero",
    branch: "old-docs",
    tasks: [{ id: "s-docs", state: "archived" }],
    size: 96 * MB,
    dirty: false,
    unpushed: 0,
    removable: true,
    force: false,
    why: null,
  },
  {
    path: "/Users/me/zero/.claude/worktrees/new-branch",
    project: "/Users/me/zero",
    branch: "new-branch",
    tasks: [{ id: "s-new", state: "archived" }],
    size: 12 * MB,
    dirty: false,
    unpushed: null,
    removable: true,
    force: true,
    why: "Zero cannot tell if it has commits that are not pushed",
  },
  {
    path: "/Users/me/site/wt/landing",
    project: "/Users/me/site",
    branch: null,
    tasks: [],
    size: 61 * MB,
    dirty: false,
    unpushed: 0,
    removable: false,
    force: false,
    why: "No task of this Zero used it, and another app or person can use it",
  },
];
let walkUntil = 0;
function walkAfter(land: () => void) {
  walkUntil = Date.now() + 1500;
  setTimeout(land, 1500);
}
const settingKeys = [
  "takeBack",
  "ttl",
  "places",
  "archiveCompleted",
  "subagents",
  "models",
  "compactWindow",
  "buildCache",
  "stuck",
  "terminal",
  "plainAnswers",
  "git",
];
// As run_rules.rs `checked`: spaces collapsed, empty rules dropped, at most 200 of each in 200 characters.
interface MockRule {
  words: string;
  workspace?: string;
}
const SPACES = /\s+/u;
function checkedRules(given: Json) {
  const tidy = (rules: unknown, kind: string) => {
    const kept = ((rules as MockRule[] | undefined) ?? [])
      .map((r) => ({
        ...r,
        words: String(r.words).trim().split(SPACES).join(" "),
      }))
      .filter((r) => r.words);
    if (kept.length > 200 || kept.some((r) => r.words.length > 200)) {
      throw new Error(
        `At most 200 ${kind} rules, each a command's first words in 200 characters`
      );
    }
    return kept;
  };
  return { ask: tidy(given.ask, "ask"), run: tidy(given.run, "run") };
}
const stuckDefaults = {
  when: "tell",
  hungMinutes: 3,
  times: 3,
  floorMinutes: 3,
  never: [],
};
// MCP servers (mcp_servers.rs), listed without their values (devices.rs hide_values); one in two workspaces, one off.
const mcpServers: Json[] = [
  {
    id: "linear",
    name: "Linear",
    url: "https://mcp.linear.app/mcp",
    command: null,
    args: [],
    env: [],
    headers: [],
    workspaces: [],
    enabled: true,
    lazy: false,
    signedIn: false,
    waiting: true,
    notNow: false,
  },
  {
    id: "docs",
    name: "Docs",
    url: "https://mcp.docs.example/mcp",
    command: null,
    args: [],
    env: [],
    headers: [],
    workspaces: [],
    enabled: true,
    lazy: false,
    signedIn: false,
    waiting: false,
    notNow: false,
  },
  {
    id: "cve-lookup",
    name: "CVE lookup",
    command: "npx",
    args: ["-y", "cve-mcp"],
    url: null,
    env: [{ name: "NVD_API_KEY", value: "kept-in-file", from: "file" }],
    headers: [],
    workspaces: ["acme", "billing"],
    enabled: true,
    lazy: true,
  },
  {
    id: "postgres",
    name: "Postgres (staging)",
    command: "op",
    args: ["run", "--", "pg-mcp"],
    url: null,
    env: [{ name: "PGPASSWORD", from: "command" }],
    headers: [],
    workspaces: ["infra"],
    enabled: false,
    lazy: false,
  },
];
const hidden = (server: Json) => ({
  ...server,
  env: recordsOf(server, "env").map((v) => ({ ...v, value: null })),
  headers: recordsOf(server, "headers").map((v) => ({ ...v, value: null })),
});
const mcpChanged = () => everyone({ event: "mcp" });
// Connections (server/integrations.rs state_of): GitHub through gh, one Slack workspace, Linear not connected.
const integrations: Integrations = {
  github: "you",
  linear: null,
  linearTeams: {},
  slack: [{ team: { id: "T1", name: "Acme", domain: "you" }, channels: [] }],
};

// Settings › Devices: the browsers and phones paired (each browser paired here, and two seeded), as devices.rs lists
// them; never a Mac. `relayed`: whether this zerod is on a relay, so pairBrowser gives a link (the checks switch it).
let relayed = true;
const SSH_HOST = /^(?:[\w.-]+@)?[\w][\w.-]*$/u;
const seededDevices = [
  {
    key: "phone-1",
    name: "iPhone",
    kind: "phone",
    level: "work",
    addedAt: (epoch - 9 * 86_400_000) / 1000,
    state: "offline",
    lastSeen: (epoch - 3 * 3_600_000) / 1000,
  },
  {
    key: "browser-2",
    name: "Firefox on Linux",
    kind: "browser",
    level: "work",
    addedAt: (epoch - 2 * 86_400_000) / 1000,
    state: "online",
    via: "relay",
  },
  // A Zero extension paired from Devices: its Chrome attached to zerod (browsers), so agents can use it.
  {
    key: "ext-1",
    name: "Chrome on this Mac",
    kind: "extension",
    level: "work",
    addedAt: (epoch - 86_400_000) / 1000,
    state: "online",
    via: "direct",
  },
  // A second, on another machine and asleep; a third connected: two connected, so New task offers the choice.
  {
    key: "ext-2",
    name: "Chrome on M1",
    kind: "extension",
    level: "work",
    addedAt: (epoch - 3_600_000) / 1000,
    state: "offline",
    via: "relay",
  },
  {
    key: "ext-3",
    name: "Chrome on build box",
    kind: "extension",
    level: "work",
    addedAt: (epoch - 1_800_000) / 1000,
    state: "online",
    via: "relay",
  },
  // Not seen for 30 days (one never seen since it joined): Devices folds them under "Not seen lately".
  {
    key: "browser-old",
    name: "Chrome on iOS",
    kind: "browser",
    level: "work",
    addedAt: (epoch - 70 * 86_400_000) / 1000,
    state: "offline",
    lastSeen: (epoch - 45 * 86_400_000) / 1000,
  },
  {
    key: "browser-join",
    name: "Safari on macOS",
    kind: "browser",
    level: "work",
    addedAt: (epoch - 40 * 86_400_000) / 1000,
    state: "offline",
  },
];
// Settings › Browsers (browser.rs BrowserSettings): the sites no task may open, and pages' dialogs answered for agents.
// Each task's browser, picked from its page or New task (browserPick).
const browserPicks = new Map<string, string>();
// Which browser drives which task now (browser.rs `driven`), whether the user holds its tabs, and whether its Stop
// holds the task until the user writes (job 5). None until a check drives one (mockDrive): a strip on every task page
// would add Stop buttons other checks don't expect.
let slow: { ms: number; fail: string[] } = { ms: 0, fail: [] };
const browserDriving = new Map<
  string,
  { browser: string; held: boolean; stopped: boolean }
>();
// A zerod from before c2a09bef (`mockOld`, on: true): no `browsers` event, no `found` in signIns, and branchNow,
// openTargets, openIn, commands and files refused as ops it doesn't know. curl -d '{"op":"mockOld","on":true}' 127.0.0.1:5198/op
let old = false;
// A zerod from before 20703991 (`mockSummaries`, on: false): no `summary` event, `summaries` and `leave` unknown, so a
// subscriber hears every change. curl -d '{"op":"mockSummaries","on":false}' 127.0.0.1:5198/op
let summaries = true;
const openTargets = [
  { id: "finder", name: "Finder", kind: "finder" },
  { id: "com.todesktop.230313mzl4w4u92", name: "Cursor", kind: "editor" },
  { id: "dev.zed.Zed", name: "Zed", kind: "editor" },
  { id: "com.apple.dt.Xcode", name: "Xcode", kind: "xcode" },
  { id: "terminal", name: "Terminal", kind: "terminal" },
];
let opened: { session: string; name: string } | null = null;
const found: Record<string, boolean> = {
  claude: true,
  codex: true,
  opencode: true,
};
const newOps = ["branchNow", "openTargets", "openIn", "commands", "files"];
// zerod's notice that what `browsers` answers changed (browser.rs on_change).
const browsersChanged = () => old || everyone({ event: "browsers" });
// A paired extension by its key or its name (any case), as zerod reads `browser` in browserPick and start.
const pairedBrowser = (want: string) => {
  const ext = seededDevices.filter((d) => d.kind === "extension");
  const hit =
    ext.find((d) => d.key === want) ??
    ext.find((d) => d.name.toLowerCase() === want.toLowerCase());
  if (!hit) {
    throw new Error(
      `No browser ${want}: browser_list says which are connected`
    );
  }
  return hit.key;
};
// `order` only once saved, as zerod: absent, the first connected is the default.
const browserKept: {
  blocked: string[];
  dialogs: boolean;
  lookOnly: string[];
  order?: string[];
} = {
  blocked: ["bank.example"],
  dialogs: false,
  lookOnly: [],
};
// The user's grants to act in a Read only browser (browser.rs grants): by browser id, the tasks let act there.
const browserGrants = new Map<string, { session: string; task: string }[]>();
const grantsOf = (id: string) => browserGrants.get(id) ?? [];
const pairedAt = new Map<string, number>();
// Each paired browser's name: the one its page sent as it paired ("Chrome on macOS"), or one the user gave it.
const names = new Map<string, string>();
// A device paired or removed, told to every connection (job 19's `device` event).
const told = (what: "added" | "removed", name: string, kind = "browser") =>
  everyone({
    event: "device",
    change: what,
    name,
    kind,
    at: Math.round(now() / 1000),
  });
const devicesFor = (ws: ServerWebSocket<Socket>) => [
  ...[...keys].map((key) => ({
    key,
    name: names.get(key) ?? "Browser",
    kind: "browser",
    level: "work",
    addedAt: (pairedAt.get(key) ?? now()) / 1000,
    state: [...sockets].some((s) => s.data.key === key) ? "online" : "offline",
    you: ws.data.key === key,
  })),
  ...seededDevices.map((d) => ({ ...d, you: false })),
  ...macDevices(),
];

// The other Macs, as zerod's federation mirrors them (federation.rs): off until a check links them (`mockMacs`), as a
// fresh zerod has none. "Mac mini" streams here: its tasks, rows and an ask, ids ending "@<its short id>", `device` its
// key and `deviceName` its name. "Studio" is away: only its tasks as last seen, "offline" since then; anything asked of it is refused.
const macs = [
  {
    key: "a1b2c3d4mini",
    short: "a1b2c3d4",
    name: "Mac mini",
    online: true,
    workspaces: [
      { id: "zero", name: "Zero" },
      // Acme Web here, by its name in another letter case: its tasks are listed there (lib/network.ts homeOf).
      { id: "site", name: "acme web" },
      // None here: a workspace of its own in the rail, one with Build box's of the same name.
      { id: "lab", name: "lab work" },
    ],
  },
  {
    key: "e5f60718studio",
    short: "e5f60718",
    name: "Studio",
    online: false,
    workspaces: [{ id: "zero", name: "Zero" }],
  },
  // Slow: its rows and tasks come MOCK_SLOW_MS (4 s) after a page subscribes, its workspaces refused until then (a machine whose
  // link to this one is still coming up as the page loads).
  {
    key: "c9d0e1f2box",
    short: "c9d0e1f2",
    name: "Build box",
    online: true,
    slow: true,
    workspaces: [
      { id: "zero", name: "Zero" },
      { id: "lab-work", name: "Lab Work", glyph: "flask", color: "teal" },
    ],
  },
] as {
  key: string;
  short: string;
  name: string;
  online: boolean;
  workspaces: { id: string; name: string; glyph?: string; color?: string }[];
  removed?: boolean;
  slow?: boolean;
}[];
// MOCK_MACS=1: linked from the start, for a check by hand in a browser.
let macsLinked = !!process.env.MOCK_MACS;
const LATE_MS = Number(process.env.MOCK_SLOW_MS ?? 4000);
let subscribedAt = 0;
// The slow machine not answering yet: its link still coming up since the last page subscribed.
const late = (key: string | null | undefined) =>
  !!macs.find((m) => m.key === key)?.slow &&
  Date.now() - subscribedAt < LATE_MS;
const studioSeen = Math.round(minutes(140) / 1000);
const macTask = (
  mac: (typeof macs)[number],
  id: string,
  label: string,
  workspace: string,
  items: Item[],
  status: SessionStatus = "idle"
) => {
  const s = session(`${id}@${mac.short}`, label, status, items);
  Object.assign(s, { device: mac.key, workspace, cwd: "/Users/them/Zero" });
};
macTask(
  macs[0],
  "m-build",
  "Build the release candidate",
  "zero",
  [
    user("mb1", "Build 4.3 and run the smoke checks.", minutes(30)),
    agent(
      "mb2",
      "Building now; the smoke checks run after.",
      minutes(29),
      false
    ),
  ],
  "working"
);
macTask(macs[0], "m-copy", "Rewrite the pricing page copy", "site", [
  user("mc1", "Make the pricing page shorter.", minutes(55)),
  agent("mc2", "Shorter now: three plans, one line each.", minutes(50)),
]);
macTask(macs[0], "m-img", "Compress the hero images", "site", [
  user("mi1", "Compress the hero images under 200 KB.", minutes(80)),
  agent("mi2", "All five are under 200 KB.", minutes(75)),
]);
macTask(macs[0], "m-bench", "Benchmark the parser", "lab", [
  user("mbb1", "Benchmark the new parser.", minutes(40)),
  agent("mbb2", "40% faster on the big files.", minutes(38)),
]);
macTask(macs[2], "b-ci", "Fix the flaky CI job", "lab-work", [
  user("bc1", "The integration job fails one run in five.", minutes(25)),
  agent("bc2", "A race in the fixture: fixed.", minutes(20)),
]);
macTask(macs[2], "b-cache", "Warm the build cache", "zero", [
  user("bk1", "Warm the cache before the release.", minutes(70)),
  agent("bk2", "Warm: 12 GB.", minutes(65)),
]);
macTask(macs[1], "s-render", "Render the launch video", "zero", [
  user("sr1", "Render the launch video at 4K.", minutes(200)),
  agent("sr2", "Rendering: 40% when it was last seen.", minutes(150), false),
]);
macTask(macs[1], "s-notes", "Sort the interview notes", "zero", [
  user("sn1", "Sort the interview notes by theme.", minutes(300)),
  agent("sn2", "Sorted into five themes.", minutes(290)),
]);
const macOf = (id: unknown) =>
  macs.find((m) => String(id ?? "").endsWith(`@${m.short}`));
const mirrored = () =>
  [...sessions.values()].filter(
    (s) =>
      s.device &&
      macsLinked &&
      !macs.find((m) => m.key === s.device)?.removed &&
      !late(s.device)
  );
const macSummaries = () =>
  mirrored().map((s) => {
    const mac = must(
      macs.find((m) => m.key === s.device),
      `The Mac of ${s.id}`
    );
    return {
      ...summary(s),
      deviceName: mac.name,
      ...(!mac.online && { status: "offline", since: studioSeen }),
    };
  });
const macRows = () =>
  macsLinked
    ? mirrored().flatMap((s) => {
        const mac = macs.find((m) => m.key === s.device);
        return mac?.online && !s.parent
          ? [{ ...row(s), device: s.device, deviceName: mac.name }]
          : [];
      })
    : [];
const macAsks = () =>
  macsLinked
    ? [
        {
          id: `ask-m1@${macs[0].short}`,
          kind: "choice",
          title: "Ship 4.3 to the beta channel?",
          body: "The smoke checks passed.",
          options: ["Ship it", "Not yet"],
          state: "waiting",
          output: "",
          agent: {
            name: "zerod-m-build",
            host: "mac",
            session: `m-build@${macs[0].short}`,
          },
          createdAt: iso(minutes(3)),
          device: macs[0].key,
          deviceName: macs[0].name,
        },
      ]
    : [];
const clockOf = (totalSeconds: number) =>
  new Date(totalSeconds * 1000).toTimeString().slice(0, 5);
// zerod's own words (federation.rs offline_now) for what's asked of an away Mac.
const awayFor = (r: Json) => {
  const mac =
    macOf(r.session) ?? macOf(r.ask) ?? macs.find((m) => m.key === r.device);
  return mac && !mac.online
    ? `${mac.name} is offline since ${clockOf(studioSeen)}`
    : null;
};
// A linked Mac by its key or short id, as federation.rs `target` finds it; another isn't one to make anything on.
const linkedMac = (device: string) => {
  const mac = macs.find((m) => m.key === device || m.short === device);
  if (!(mac && macsLinked) || mac.removed) {
    throw new Error(`Mac ${device} isn't paired with this one`);
  }
  return mac;
};
const macWorkspaces = (device: string) => {
  const mac = macs.find((m) => m.key === device);
  if (!mac) {
    throw new Error(`Mac ${device} isn't paired with this one`);
  }
  if (late(device)) {
    throw new Error(`${mac.name} is away`);
  }
  return mac.workspaces;
};
// The linked Macs in `devices`, as zerod lists them to zerod's page on its own machine (never through a relay).
const macDevices = () =>
  macsLinked
    ? [...macs, ...joined]
        .filter((m) => !m.removed)
        .map((m) => ({
          key: m.key,
          name: m.name,
          kind: "mac",
          level: "work",
          addedAt: (epoch - 20 * 86_400_000) / 1000,
          state: m.online ? "online" : "offline",
          ...(m.online ? { via: "relay" } : { lastSeen: studioSeen }),
          you: false,
        }))
    : [];

// Linking another Mac (PROTOCOL.md, "Linking another zerod"), as two real zerods answered it: a link at a level
// (`pairCode`), the other's link taken (`pairWith`), the pairing waiting in `tunnel` on both sides, then each page's
// `pairConfirm`. Here the other page says Pair at once; "MacBook Air" joins.
interface MockPairing {
  check: string;
  id: string;
  name: string;
  shares: string[];
}
let pairings: MockPairing[] = [];
let askedKeychain = 0;
const joined: {
  key: string;
  name: string;
  online: boolean;
  removed?: boolean;
}[] = [];
const levelOf = (r: Json) => {
  const level = String(fieldsOf(r, "args").level ?? "work");
  if (level === "owner") {
    throw new Error(
      "A Mac linked in Zero's page is at Watch or Work, never Owner"
    );
  }
  return level;
};
const pairingFrom = (name: string) => {
  const pairing = {
    id: `p${pairings.length + 1}${Date.now().toString(36).slice(-4)}`,
    name,
    check: "482913",
    // What this Mac gives the other once linked (shared sign-ins): its keys and logins.
    shares: ["API keys", "Claude logins", "Codex logins"],
  };
  pairings.push(pairing);
  return pairing;
};
let lastLevel = "";
// The Add screen's check (zero.checks.add, components/add-machine.tsx): this mock is N, a machine in no account the
// console just paired with by zero login's link; the browser is paired with two other machines, one of them off.
// Each answers its own pairCode, tunnel and pairConfirm here (mockOnMachine), and its pairing waits there once this
// Mac's pairWith took its link, with the same check code.
const addMachines: {
  mac: string;
  name: string;
  online: boolean;
  waiting: MockPairing[];
}[] = [
  { mac: "mac-mini", name: "Mac mini", online: true, waiting: [] },
  { mac: "mac-studio", name: "Mac Studio", online: false, waiting: [] },
];
const addMachineOf = (link: string) =>
  addMachines.find((m) => link.includes(`mac=${m.mac}`));
const JOIN_KEY = "ABCDEFGHJKLMNPQRSTVWXYZ234";
let joinAsk: { id: string; state: "waiting" | "admitted" | "refused" } | null =
  null;

// Every op the mock answers: lib/mock.test.ts checks the pages call none it lacks.
export const ops: Record<
  string,
  // null: an op as an agent or the Mac makes it (POST /op), on no page's socket.
  (ws: ServerWebSocket<Socket> | null, r: Json) => unknown
> = {
  // The user saw a task's reply (its answer's item): Replied settles to read for every device (daemon mark_seen).
  // The task's menu (task-menu.tsx): renamed, the user's word on where it stands (until their next message), paused,
  // its agent restarted, moved under a lead or let go of one, introduced to another task, asked for a status update.
  label: (_ws, r) => {
    const s = task(textOf(r, "session"));
    s.label = maybeTextOf(r, "label") ?? null;
    s.ticket = maybeTextOf(r, "ticket") ?? null;
    change(s, { type: "named", label: s.label, ticket: s.ticket });
    board();
    return null;
  },
  setStatus: (_ws, r) => {
    const state = textOf(r, "state");
    if (!["done", "waiting", "blocked"].includes(state)) {
      throw new Error("A task's status is one of done, waiting or blocked");
    }
    task(textOf(r, "session")).mark = state;
    board();
    return null;
  },
  pause: (_ws, r) => {
    const ids = textsOf(r, "sessions") ?? [];
    for (const id of ids) {
      task(id).paused = true;
    }
    board();
    return ids;
  },
  unpause: (_ws, r) => {
    const ids = textsOf(r, "sessions") ?? [];
    for (const id of ids) {
      task(id).paused = false;
      if (task(id).status === "idle") {
        drain(task(id));
      }
    }
    board();
    return ids;
  },
  // Its stopped agent started in the background (session.rs resume): idle, ready for the message.
  resume: (_ws, r) => {
    const s = task(textOf(r, "session"));
    if (s.status === "offline") {
      change(s, { type: "status", status: "idle" });
      board();
    }
    return null;
  },
  restartAgent: (_ws, r) => {
    task(textOf(r, "session"));
    return null;
  },
  setParent: (_ws, r) => {
    const s = task(textOf(r, "session"));
    const parent = maybeTextOf(fieldsOf(r, "args"), "parent");
    s.parent = parent ? task(parent).id : undefined;
    board();
    return null;
  },
  introduce: (_ws, r) => {
    task(textOf(r, "session"));
    task(textOf(fieldsOf(r, "args"), "other"));
    return null;
  },
  // The command a message waits behind, stopped: the model reads the held message, and the turn goes on.
  stopCommand: (_ws, r) => {
    const s = task(textOf(r, "session"));
    const step = s.items.find((i) => i.id === r.item && i.status === "running");
    if (!step || s.stuck !== step.id) {
      throw new Error("That command isn't running");
    }
    s.stuck = undefined;
    change(s, {
      type: "item",
      item: { ...ranWith(step, { exitCode: 143 }), status: "failed" },
    });
    const held = s.items.flatMap((i) =>
      i.kind.type === "user" &&
      i.kind.delivery &&
      (i.kind.delivery.received === null ||
        i.kind.delivery.received === undefined)
        ? [{ item: i, kind: i.kind, delivery: i.kind.delivery }]
        : []
    );
    for (const { item, kind, delivery } of held) {
      change(s, {
        type: "item",
        item: {
          ...item,
          kind: { ...kind, delivery: { ...delivery, received: now() } },
        },
      });
    }
    s.turns = (s.turns ?? 0) - 1;
    respond(s, held.at(-1)?.kind.text ?? "");
    return null;
  },
  // Going back to a message of yours (rewind.rs): every message has its folder kept here, two files changed since.
  rewindPreview: (_ws, r) => {
    const { at } = yourMessage(
      task(textOf(r, "session")),
      textOf(r, "message")
    );
    return {
      messages: going(task(textOf(r, "session")), at),
      snapshot: true,
      files: 2,
      insertions: 16,
      deletions: 3,
      changes: rewindChanges,
    };
  },
  rewind: (_ws, r) => {
    const s = task(textOf(r, "session"));
    const { at, item, kind } = yourMessage(s, textOf(r, "message"));
    if (
      r.messages !== null &&
      r.messages !== undefined &&
      r.messages !== going(s, at)
    ) {
      throw new Error(
        "The conversation went on since: look at what rewinding removes again"
      );
    }
    if (s.status === "working" || s.status === "waiting") {
      throw new Error("Claude Code is working; stop its turn first");
    }
    if (r.conversation !== false) {
      s.rewound = s.items.slice(at);
      s.items = s.items.slice(0, at);
      change(s, { type: "rewound", before: item.id });
      board();
    }
    return {
      text: kind.text,
      images: kind.images ?? [],
      code: null,
      undo: r.code ? `refs/zero/${s.id}/restore-${now()}` : null,
    };
  },
  unrewind: (_ws, r) => {
    const s = task(textOf(r, "session"));
    if (r.conversation) {
      if (!s.rewound) {
        throw new Error("There's no rewind to undo: something was said since");
      }
      s.items.push(...s.rewound);
      s.rewound = undefined;
      change(s, { type: "unrewound" });
      board();
    }
    return null;
  },
  branch: (_ws, r) => {
    const s = task(textOf(r, "session"));
    const { at, kind } = yourMessage(s, textOf(r, "message"));
    const b = session(
      `s-${now()}-branch`,
      `${s.label} (branch)`,
      "idle",
      structuredClone(s.items.slice(0, at))
    );
    Object.assign(b, {
      cwd: s.cwd,
      workspace: s.workspace,
      permissions: s.permissions,
      parent: s.parent,
    });
    board();
    return {
      session: b.id,
      text: kind.text,
      images: kind.images ?? [],
    };
  },
  // Zero's words to it, as zerod gives them to the agent (`<!-- from: zero -->` first).
  notify: (_ws, r) => {
    post(
      task(textOf(r, "session")),
      `<!-- from: ${maybeTextOf(r, "from") ?? "zero"} -->\n${textOf(r, "text")}`,
      undefined
    );
    return null;
  },
  seen: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    s.seen = maybeTextOf(r, "answer");
    board();
    return null;
  },
  // The mock's own: the other Macs linked, or not (a check sets it, and sets it back); another Mac taking this one's
  // link (its pairing waits for the user here).
  mockSignedOut: (_ws, r) => {
    const id = String(r.id ?? "x-team");
    if (r.on === false) {
      signedOut.delete(id);
    } else {
      signedOut.add(id);
    }
    signins();
    return {};
  },
  mockEndsAt: (_ws, r) => {
    const id = String(r.id ?? "c-work");
    if (typeof r.in === "number") {
      endsAt[id] = secs(Date.now()) + r.in;
    } else {
      delete endsAt[id];
    }
    signins();
    return {};
  },
  mockMacs: (_ws, r) => {
    macsLinked = r.on === true;
    if (!r.on) {
      pairings = [];
      joined.splice(0);
      for (const m of macs) {
        m.removed = false;
      }
    }
    board();
    everyone({ event: "devices" });
    return null;
  },
  mockPairing: () => pairingFrom("MacBook Air"),
  mockLevel: () => lastLevel,
  // A signed-in browser joining (lib/join.ts, under zero.checks.join): by the network's Secret Key, the mock's own
  // (Z1-ABCDEF-GHJKL-MNPQR-STVWX-YZ234), or by a request a check admits or refuses (`mockJoinAnswer`). In, it pairs by
  // the mock's code, as a joined browser is paired.
  mockJoin: (_ws, r) => {
    if (r.way === "key") {
      if (r.symbols !== JOIN_KEY) {
        throw new Error("That Secret Key doesn't open this machine's network");
      }
      return { code: CODE };
    }
    if (joinAsk?.state === "waiting") {
      throw new Error(
        "This machine has a request open already: try again in a minute"
      );
    }
    joinAsk = { id: `j${Date.now().toString(36)}`, state: "waiting" };
    return { ask: joinAsk.id, check: "482913" };
  },
  mockJoinState: (_ws, r) => {
    if (joinAsk?.id !== r.ask) {
      return { state: "refused" };
    }
    if (r.cancel) {
      joinAsk = null;
    }
    return joinAsk?.state === "admitted"
      ? { state: "admitted", code: CODE }
      : { state: joinAsk?.state ?? "refused" };
  },
  mockJoinAnswer: (_ws, r) => {
    if (joinAsk) {
      joinAsk.state = r.ok ? "admitted" : "refused";
    }
    return null;
  },
  // The account server beside the page (apps/account), off until asked for, so `make web` can show sign-up to first
  // task: curl -d '{"op":"mockAccount","step":"new"}' 127.0.0.1:5198/op, then reload the page. Steps: "off"; "out"
  // (signed out); "new" (signed up and confirmed: no machine, no passkey); "passkey" (a passkey, no machine: New
  // backup code shows the code's screen); "machine" (this machine in the account, its Secret Key kept); "second" (as
  // "machine", and this machine keeps no Secret Key yet); "other" (the account lists another machine, and this one is
  // paired but not in it: adding it makes no Secret Key); "kept" (as "second", and the passkey keeps both machines'
  // Secret Keys: removing it names them). The forms work too: any password signs in, and
  // /account#verify=mock confirms a sign-up. No passkey is made here (WebAuthn needs the real server).
  // A newer build published: the page's Update pill shows the next time it comes back in front (or within 5 minutes).
  // curl -d '{"op":"mockVersion","build":"next"}' 127.0.0.1:5198/op; "build":"" puts the page's own back.
  mockVersion: (_ws, r) => {
    liveBuild = String(r.build ?? "");
    return { build: liveBuild || "dev" };
  },
  mockAccount: (_ws, r) => {
    const step = String(r.step ?? "new");
    const on = step !== "off";
    const mine = step === "machine" || step === "second" || step === "kept";
    account = {
      on,
      email: on && step !== "out" ? "you@example.com" : null,
      pending: null,
      passkeys:
        step === "passkey" || step === "other" || mine
          ? [
              {
                id: "pk-1",
                createdAt: new Date(now() - 86_400_000).toISOString(),
                deviceType: "multiDevice",
                backedUp: true,
              },
            ]
          : [],
      machines: [
        ...(mine ? [{ ...THIS_MACHINE }] : []),
        ...(step === "second" || step === "other" || step === "kept"
          ? [
              {
                signing: "c2lnbi1vdGhlcg==",
                noise: "",
                mac: "9f8e7d6c5b4a3210",
                name: "Mac mini",
                relay: "wss://relay.withzero.dev",
              },
            ]
          : []),
      ],
      wraps: {},
    };
    if (step === "kept") {
      account.wraps["pk-1"] = Object.fromEntries(
        account.machines.map((m) => [String(m.signing), "sealed"])
      );
    }
    keepAccount(mine ? "you@example.com" : null, step === "machine");
    return { step };
  },
  // Mock only, for the Add screen's check: the machines this browser is paired with, and one machine's op.
  mockAddPaired: () => [
    { mac: "mock-n", name: THIS_MACHINE.name },
    ...addMachines.map(({ mac, name }) => ({ mac, name })),
  ],
  mockAddOnline: (_ws, r) => {
    for (const m of addMachines) {
      m.online = m.mac === r.mac ? r.on === true : m.online;
    }
    return null;
  },
  mockAddReach: (_ws, r) =>
    addMachines.some((m) => m.mac === r.mac && m.online),
  mockOnMachine: (_ws, r) => {
    const m = addMachines.find((one) => one.mac === r.mac && one.online);
    if (!m) {
      throw new Error("Not connected to Zero");
    }
    const args = fieldsOf(fieldsOf(r, "fields"), "args");
    if (r.call === "tunnel") {
      return { pairings: m.waiting };
    }
    if (r.call === "pairCode") {
      return {
        link: `zero://pair?relay=wss%3A%2F%2Frelay.withzero.dev&mac=${m.mac}&key=AAAA&code=${CODE}`,
        code: CODE,
        until: linkUntil(),
      };
    }
    if (r.call === "pairConfirm") {
      m.waiting = m.waiting.filter((p) => p.id !== args.pairing);
      if (args.ok !== true) {
        throw new Error("Cancelled: neither Mac keeps the other");
      }
      return { key: `key-${m.mac}`, name: THIS_MACHINE.name, kind: "mac" };
    }
    throw new Error(`The mock's ${m.name} has no ${String(r.call)}`);
  },
  pairCode: (_ws, r) => {
    if (fieldsOf(r, "args").kind !== "mac") {
      throw new Error(
        "Zero's page makes a code for a Mac only: add a browser with Add device"
      );
    }
    lastLevel = levelOf(r);
    return {
      link: `zero://pair?relay=ws%3A%2F%2F127.0.0.1%3A48821&mac=mac-self-0000&key=AAAA&code=${CODE}`,
      code: CODE,
      until: linkUntil(),
    };
  },
  pairWith: (_ws, r) => {
    lastLevel = levelOf(r);
    const link = String(fieldsOf(r, "args").link ?? "").trim();
    if (!link.startsWith("zero://pair?")) {
      throw new Error(
        "That isn't a pair link: copy it from the other Mac's Add device"
      );
    }
    const other = addMachineOf(link);
    const { id, check, name, shares } = pairingFrom(
      other?.name ?? "MacBook Air"
    );
    other?.waiting.push({
      id: `${other.mac}-${id}`,
      check,
      name: THIS_MACHINE.name,
      shares: [],
    });
    return { pairing: id, check, name, shares };
  },
  tunnel: () => ({ pairings }),
  pairConfirm: async (_ws, r) => {
    const at = pairings.findIndex(
      (pairing) => pairing.id === fieldsOf(r, "args").pairing
    );
    if (at < 0) {
      throw new Error(
        "That pairing has ended: it was cancelled, or took longer than five minutes"
      );
    }
    const [p] = pairings.splice(at, 1);
    if (fieldsOf(r, "args").ok !== true) {
      throw new Error("Cancelled: neither Mac keeps the other");
    }
    await new Promise((done) => setTimeout(done, 300));
    const mac = { key: `joined-${joined.length}`, name: p.name, online: true };
    joined.push(mac);
    everyone({ event: "devices" });
    return {
      key: mac.key,
      name: mac.name,
      kind: "mac",
      level: lastLevel,
      addedAt: now() / 1000,
    };
  },
  ...accountOps,
  devices: (ws) => devicesFor(must(ws, "A page's socket")),
  // A terminal takes a real Mac's shell (zerod's terminal.rs): the mock lists none and opens none.
  terminals: () => ({ open: [], waiting: [] }),
  ...Object.fromEntries(
    [
      "terminalChallenge",
      "terminalAllow",
      "terminalApprove",
      "terminalForbid",
      "terminalOpen",
      "terminalInput",
      "terminalResize",
      "terminalAck",
      "terminalEnd",
    ].map((op) => [
      op,
      () => {
        throw new Error("The mock has no terminal: it opens on a real Mac");
      },
    ])
  ),
  // As zerod's (PROTOCOL.md): the name kept as plain text, then a devices event.
  renameDevice: (_ws, r) => {
    const key = String(r.key ?? "");
    const name = String(r.name ?? "")
      .replace(/[\p{Cc}\p{Cf}]/gu, "")
      .split(WHITESPACE)
      .filter(Boolean)
      .join(" ");
    if (!name || name.length > 64) {
      throw new Error("A device's name is plain text, up to 64 characters");
    }
    const seeded = seededDevices.find((d) => d.key === key);
    if (seeded) {
      seeded.name = name;
    } else if (keys.has(key)) {
      names.set(key, name);
    } else {
      throw new Error("No device with that key");
    }
    everyone({ event: "devices" });
    return null;
  },
  // As zerod's (5810e198): a Mac's SSH host kept here, `user@host` or `host`, never an option; empty clears it.
  deviceSsh: (_ws, r) => {
    const name = String(r.name ?? "").trim();
    if (name && !SSH_HOST.test(name)) {
      throw new Error(`${name} isn't a host to reach over SSH`);
    }
    const seeded = seededDevices.find((d) => d.key === String(r.key ?? ""));
    if (!seeded) {
      throw new Error("No device with that key");
    }
    Object.assign(seeded, { ssh: name || null });
    everyone({ event: "devices" });
    return null;
  },
  // A check's: another device paired elsewhere, as zerod tells it.
  mockDeviceAdded: (_ws, r) => {
    seededDevices.push({
      key: `added-${seededDevices.length}`,
      name: String(r.name),
      kind: String(r.kind ?? "browser"),
      level: "work",
      addedAt: now() / 1000,
      state: "online",
      via: "direct",
    });
    everyone({ event: "devices" });
    told("added", String(r.name), String(r.kind ?? "browser"));
    return null;
  },
  removeDevice: (_ws, r) => {
    const key = String(r.key ?? "");
    const mac = [...macs, ...joined].find((m) => m.key === key && !m.removed);
    if (mac && macsLinked) {
      mac.removed = true;
      board();
      everyone({ event: "devices" });
      told("removed", mac.name, "mac");
      return null;
    }
    const seeded = seededDevices.findIndex((d) => d.key === key);
    const removed = () => {
      if (seeded >= 0) {
        return seededDevices.splice(seeded, 1)[0];
      }
      return keys.delete(key)
        ? { name: names.get(key) ?? "Browser", kind: "browser" }
        : null;
    };
    const gone = removed();
    if (!gone) {
      throw new Error("No device with that key");
    }
    everyone({ event: "devices" });
    told("removed", gone.name, gone.kind);
    // Removed, its connection closes.
    for (const s of sockets) {
      if (s.data.key === key) {
        s.close();
      }
    }
    return null;
  },
  pairBrowser: () => {
    if (!relayed) {
      throw new Error(
        "Zero isn't on a relay: start it with --relay to add a browser elsewhere"
      );
    }
    return {
      // As zerod on the hosted relay: the pair link, and the console's own link to it (tunnel.rs console_link).
      link: "zero://pair?relay=wss%3A%2F%2Frelay.withzero.dev&mac=mock-mac&key=mock-key&code=731204",
      code: "731204",
      until: linkUntil(),
      console:
        "https://console.withzero.dev/#relay=wss%3A%2F%2Frelay.withzero.dev&mac=mock-mac&key=mock-key&code=731204",
    };
  },
  // As zerod's list (browser.rs `list`, 88de977b): the connected ones (ext-2 sleeps), named by their device, `used` on
  // the one this task's next call goes to (with no session, the default); a pick or default that sleeps is one more
  // row, used, `connected: false`.
  browsers: (_ws, r) => {
    const paired = (k: string) =>
      seededDevices.some((d) => d.key === k && d.kind === "extension");
    const on = seededDevices.filter(
      (d) => d.kind === "extension" && d.state === "online"
    );
    const pick = r.session ? browserPicks.get(String(r.session)) : undefined;
    const want =
      (pick && paired(pick) ? pick : undefined) ??
      browserKept.order?.find(paired);
    const used = want ?? on[0]?.key;
    const asleep = seededDevices.filter(
      (d) => d.key === want && d.state !== "online"
    );
    return [
      ...on.map((d) => {
        const drives = r.session
          ? browserDriving.get(String(r.session))
          : undefined;
        const mine = drives?.browser === d.key;
        return {
          id: d.key,
          name: d.name,
          version: "0.4.0",
          used: d.key === used,
          connected: true,
          driving: mine,
          held:
            mine && drives?.held
              ? { tab: 7, title: "Pull requests · zero" }
              : null,
          stopped: mine && !!drives?.stopped,
          lookOnly: browserKept.lookOnly.includes(d.key),
          granted: grantsOf(d.key),
        };
      }),
      ...asleep.map((d) => ({
        id: d.key,
        name: d.name,
        version: "",
        used: true,
        connected: false,
        lookOnly: browserKept.lookOnly.includes(d.key),
        granted: grantsOf(d.key),
      })),
    ];
  },
  // As zerod's browserPick: a paired extension, connected or not, by its key or its name; kept for the task.
  browserPick: (_ws, r) => {
    browserPicks.set(String(r.session), pairedBrowser(String(r.browser ?? "")));
    browsersChanged();
    return null;
  },
  browserSettings: () => browserKept,
  // As zerod's browserControl (4d627fa0, 11745751: rows read back held as {tab, title} | null): said to the browser driving the task; refused when none does.
  browserControl: (_ws, r) => {
    const drives = browserDriving.get(String(r.session));
    const online =
      drives &&
      seededDevices.some(
        (d) => d.key === drives.browser && d.state === "online"
      );
    if (!(drives && online)) {
      throw new Error(
        "No browser is driving this task now: nothing to stop or take over"
      );
    }
    if (r.action === "stop") {
      drives.stopped = true;
    } else if (r.action === "hold") {
      drives.held = true;
    } else if (r.action === "release") {
      drives.held = false;
    } else if (r.action === "resume") {
      drives.stopped = false;
    } else {
      throw new Error("stop, hold, release or resume?");
    }
    browsersChanged();
    return null;
  },
  // As zerod's (dde4a082): zerod's own Chrome extension, a zip to load unpacked (here an empty one).
  extensionZip: () => ({
    name: "zero-chrome-0.6.3.zip",
    id: "jodbblimebolpomichflhefciboopife",
    version: "0.6.3",
    data: Buffer.from([
      0x50,
      0x4b,
      0x05,
      0x06,
      ...new Array(18).fill(0),
    ]).toString("base64"),
  }),
  // As zerod's: a field left out is kept.
  saveBrowserSettings: (_ws, r) => {
    const next = fieldsOf(r, "browser");
    if (Array.isArray(next.blocked)) {
      browserKept.blocked = next.blocked.map(String);
    }
    if (typeof next.dialogs === "boolean") {
      browserKept.dialogs = next.dialogs;
    }
    if (Array.isArray(next.order)) {
      browserKept.order = next.order.map(String);
    }
    // Read only, merged per browser id as zerod does ({id: true|false}).
    const look = next.lookOnly;
    if (look && typeof look === "object" && !Array.isArray(look)) {
      const set = new Set(browserKept.lookOnly);
      for (const [id, on] of Object.entries(look)) {
        if (on) {
          set.add(id);
        } else {
          set.delete(id);
        }
      }
      browserKept.lookOnly = [...set];
      // A switch turned either way ends that browser's grants, as zerod.
      for (const id of Object.keys(look)) {
        browserGrants.delete(id);
      }
    }
    // A grant taken back: {session, browser}, as zerod checks it.
    const ungrant = next.ungrant as
      | { session?: unknown; browser?: unknown }
      | undefined;
    if (ungrant !== undefined) {
      if (
        typeof ungrant?.session !== "string" ||
        typeof ungrant.browser !== "string"
      ) {
        throw new Error('ungrant: {"session": "<task>", "browser": "<id>"}');
      }
      const id = ungrant.browser;
      browserGrants.set(
        id,
        grantsOf(id).filter((g) => g.session !== ungrant.session)
      );
    }
    if (look || ungrant !== undefined) {
      browsersChanged();
    }
    return browserKept;
  },
  // A check's switch: every op from a page waits `ms` before it runs (a slow relay), and those in `fail` are refused
  // then, changing nothing (the optimistic changes' undo). With neither, back to at once.
  mockSlow: (_ws, r) => {
    slow = { ms: Number(r.ms ?? 0), fail: textsOf(r, "fail") ?? [] };
    return null;
  },
  // A check's switch (not zerod's): whether this zerod is on a relay.
  mockRelay: (_ws, r) => {
    relayed = !!r.on;
    return null;
  },
  // A check's switch: the user let the task act in this browser though it's Read only (its card's Allow for this task),
  // as zerod's grant.
  mockGrant: (_ws, r) => {
    const id = String(r.browser);
    const granted = String(r.session);
    browserGrants.set(id, [
      ...grantsOf(id).filter((g) => g.session !== granted),
      { session: granted, task: sessions.get(granted)?.label ?? granted },
    ]);
    browsersChanged();
    return null;
  },
  // A check's switch: this browser drives the task now (job 5's strip), or with none, nothing does.
  mockDrive: (_ws, r) => {
    if (r.browser) {
      browserDriving.set(String(r.session), {
        browser: String(r.browser),
        held: false,
        stopped: false,
      });
    } else {
      browserDriving.delete(String(r.session));
    }
    browsersChanged();
    return null;
  },
  // As zerod's branchNow: the branch the task's folder is on now (here the one it began on, moved on by an agent for
  // the lead); null off a repository.
  branchNow: (_ws, r) => {
    const s = sessions.get(String(r.session));
    if (!s) {
      throw new Error("No such task");
    }
    return {
      branch:
        s.id === "s-lead"
          ? "web-slice-2"
          : ((s as { branch?: string }).branch ?? null),
    };
  },
  // As zerod's openTargets and openIn (open_in.rs): Finder, the editors found, Xcode for a folder it opens, the
  // terminal app. Nothing opens here: `mockOpened` says what the last openIn asked for.
  openTargets: (_ws, r) => {
    if (!sessions.get(String(r.session))) {
      throw new Error("No such task");
    }
    return openTargets;
  },
  openIn: (_ws, r) => {
    if (!openTargets.some((t) => t.id === r.name)) {
      throw new Error(`Zero doesn't open folders in ${r.name} here`);
    }
    opened = { session: String(r.session), name: String(r.name) };
    return null;
  },
  mockOpened: () => opened,
  mockSummaries: (_ws, r) => {
    summaries = r.on !== false;
    return null;
  },
  mockOld: (_ws, r) => {
    old = r.on === true;
    signins();
    return null;
  },
  // A CLI gone from the machine, or back: curl -d '{"op":"mockFound","cli":"codex","on":false}' 127.0.0.1:5198/op
  mockFound: (_ws, r) => {
    found[String(r.cli)] = r.on !== false;
    signins();
    return null;
  },
  // A task the size of a lead's after a day (mock/huge.ts): `turns` of them seeded, then, with `stream`, a turn after
  // another, a delta every `pace` ms, until `stream: false`.
  mockHuge: (_ws, r) => {
    const turns = Number(r.turns ?? 5000);
    if (!sessions.has("s-huge")) {
      session(
        "s-huge",
        "A day's lead",
        "idle",
        Array.from({ length: turns }, (_, t) =>
          hugeTurn(t, minutes(turns * 2 - t * 2))
        ).flat()
      );
    }
    hugeStreaming = r.stream === true;
    hugePace = Number(r.pace ?? 20);
    if (hugeStreaming) {
      streamHuge(task("s-huge"));
    }
    board();
    return { items: task("s-huge").items.length };
  },
  // A lead's task: `turns` turns of `steps` steps each, so a page of 40 items is a few steps under one folded line
  // (curl -d '{"op":"mockSteps"}' 127.0.0.1:5198/op).
  mockSteps: (_ws, r) => {
    const turns = Number(r.turns ?? 200);
    const steps = Number(r.steps ?? 150);
    if (!sessions.has("s-steps")) {
      session(
        "s-steps",
        "A lead's long turns",
        "idle",
        Array.from({ length: turns }, (_, t) => {
          const born = minutes((turns - t) * 30);
          return [
            user(`st${t}u`, `Round ${t + 1}: carry on with the workers.`, born),
            ...Array.from({ length: steps }, (_step, n) =>
              command(`st${t}c${n}`, `zero tasks --mine # ${n}`, born + n * 100)
            ),
            agent(`st${t}a`, `Round ${t + 1} is done.`, born + steps * 100),
          ];
        }).flat()
      );
    }
    // `stream: true, pace: <ms>`: a step every pace ms and an answer every 150, never a message of the user's, as a
    // lead woken all night by its workers; `stream: false` stops it.
    const was = stepsPace;
    stepsPace = r.stream === true ? Number(r.pace ?? 1000) : 0;
    if (stepsPace && !was) {
      streamSteps(task("s-steps"));
    }
    board();
    return { items: task("s-steps").items.length };
  },
  mockStreams: (_ws, r) => {
    const count = Number(r.count ?? 50);
    streams = r.on !== false;
    if (streams) {
      for (const n of Array.from({ length: count }, (_, i) => i)) {
        streamTurn(
          session(`s-stream-${n}`, `Streaming ${n}`, "idle", []),
          Number(r.pace ?? 50)
        );
      }
      board();
    }
    return { count };
  },
  mockClock: (_ws, r) => {
    ahead += Number(r.ms ?? 0);
    return null;
  },
  // zerod's `memory`: null while memory is fine. A check's switch, and `make web`'s (curl -d '{"op":"mockMemory","short":true}'
  // 127.0.0.1:5198/op): short, as a busy Mac is.
  memory: () => memoryShort,
  // zerod's memory budgets (budget.rs): this machine's entry always there, `me`.
  machineLimits: () => [...machineLimits.values()],
  setMachineLimits: (_ws, r) => {
    const { machine, ...set } = fieldsOf(r, "args");
    const device = String(machine ?? OWN_KEY);
    const was = machineLimits.get(device) ?? {
      device,
      memoryBudget: null,
      heavyWorkOn: null,
    };
    machineLimits.set(device, { ...was, ...set });
    return machineLimits.get(device);
  },
  mockMemory: (_ws, r) => {
    const GB = 1024 ** 3;
    const group = (
      name: string,
      memory: number,
      processes: number,
      tasks = false
    ) => ({ name, memory, processes, tasks });
    memoryShort = r.short
      ? {
          critical: !!r.critical,
          compressed: 6.2 * GB,
          swapUsed: 3.1 * GB,
          swapTotal: 4 * GB,
          groups: [
            group("Google Chrome", 9.4 * GB, 41),
            group("Xcode", 5.2 * GB, 6),
            group("Docker", 3.8 * GB, 3),
            group("Slack", 1.6 * GB, 5),
            group("Zero's tasks", 1.1 * GB, 12, true),
          ],
          stopped: r.stopped
            ? {
                at: Date.now(),
                text: "Zero stopped `playwright test --workers=2` (9.8 GB) for this task: memory is short on this machine, and Zero's tasks use 12.4 GB of 8.0 GB, the most the user lets them use here.",
              }
            : null,
        }
      : null;
    return null;
  },
  // A check's switch, and `make web`'s (curl -d '{"op":"mockLink","down":true}' 127.0.0.1:5198/op): the link to zerod
  // gone, every socket closed and new ones refused, until `down` is false. Mock only: the build fails if its name
  // reaches dist.
  mockLink: (_ws, r) => {
    linkDown = !!r.down;
    if (linkDown) {
      for (const s of sockets) {
        s.close();
      }
    }
    return null;
  },
  // `make web`'s (curl -d '{"op":"mockDamaged","on":true}' 127.0.0.1:5198/op): zerod's secrets don't parse.
  mockDamaged: (_ws, r) => {
    damagedSecrets = r.on
      ? "Zero's secrets (/Users/you/.zero/zerod/secrets.json) don't parse (line 3, column 7), so Zero changes nothing and no browser can join. Fix or remove the file, then restart Zero."
      : null;
    if (damagedSecrets) {
      for (const s of sockets) {
        s.close();
      }
    }
    return null;
  },
  // `make web`'s (curl -d '{"op":"mockLimit","on":true}' 127.0.0.1:5198/op): the relay's daily limit, as RemoteSocket
  // tells zero.ts (its `limited` event, then the link closed), new links refused until `on` is false.
  mockLimit: (_ws, r) => {
    linkDown = !!r.on;
    const text =
      "Today's 2 GB through the relay are used: phones reach this Mac again after 00:00 UTC.";
    if (linkDown) {
      for (const s of sockets) {
        send(s, { event: "limited", text });
        s.close();
      }
    }
    return null;
  },
  // A check's switch, and `make web`'s (curl -d '{"op":"mockMany","count":250}' 127.0.0.1:5198/op): that many more tasks
  // in Zero's workspace, every tenth with a very long name, one a single unbroken word; reload the page to list them.
  mockMany: (_ws, r) => {
    const count = Number(r.count ?? 250);
    const long =
      "Move the whole of the billing service, its invoices, its webhooks and every report that reads them, to the new schema without a minute of downtime";
    // One name too long for any row, every tenth a sentence, the rest short.
    const nameAt = (n: number) => {
      if (n === 5) {
        return "Supercalifragilisticexpialidocious".repeat(4);
      }
      return n % 10 === 0 ? `${long} (${n})` : `Task number ${n}`;
    };
    for (let n = 0; n < count; n += 1) {
      const name = nameAt(n);
      session(`many-${n}`, name, "idle", [
        user(`many-${n}-u`, `Do task ${n}.`, minutes(n + 5)),
        agent(`many-${n}-a`, `Task ${n} is done.`, minutes(n + 4)),
      ]);
    }
    board();
    return count;
  },
  // `make web`'s (curl -d '{"op":"mockEmpty"}' 127.0.0.1:5198/op): every list empty, to see the empty states; reload
  // the page. Restart the mock to have them back.
  mockEmpty: () => {
    sessions.clear();
    for (const list of [
      asks,
      shelf,
      pads,
      trashed,
      mockLoops,
      shelved,
      worktrees,
      mcpServers,
      macs,
    ]) {
      list.length = 0;
    }
    board();
    return null;
  },
  // A check's switch: these ops are never answered (a reply lost, zerod stuck on one), until `ops` is empty again.
  mockSilent: (_ws, r) => {
    silent = new Set(textsOf(r, "ops") ?? []);
    return null;
  },
  // zerod starts again on the same port: every connection closes, and the page connects again.
  restart: () => {
    setTimeout(() => {
      for (const s of sockets) {
        s.close();
      }
    }, 50);
    return { restarting: true };
  },
  ...fileOps,
  // zerod forwards no watch to another Mac: its task isn't one here.
  watchFiles: (ws, r) =>
    macOf(r.session)
      ? Promise.reject(new Error("No such task"))
      : fileOps.watchFiles(must(ws, "A page's socket"), r),
  settings: () => ({
    ...settings,
    ...writes,
    gitPublicKey,
    terminalApp: settings.terminal || "Terminal",
    buildCacheTools: [
      { tool: "sccache", for: "Rust", found: true },
      { tool: "ccache", for: "C and C++", found: false },
    ],
  }),
  configure: (_ws, r) => {
    if (r.runRules !== undefined) {
      settings.runRules = checkedRules(r.runRules as Json);
    }
    for (const key of settingKeys) {
      if (r[key] !== undefined) {
        settings[key] =
          key === "stuck"
            ? { ...stuckDefaults, ...fieldsOf(r, "stuck") }
            : r[key];
      }
    }
    for (const key of ["slackPosts", "linearChanges"] as const) {
      if (typeof r[key] === "boolean") {
        writes[key] = r[key];
      }
    }
    return null;
  },
  mcpServers: () => mcpServers.map(hidden),
  // Settings › Storage and Worktrees (storage.rs): the last walk at once, `walking` for 1.5 s after a change.
  storage: () => ({
    kinds: storageKinds,
    walkedAt: Date.now(),
    partial: false,
    walking: Date.now() < walkUntil,
  }),
  storageClear: (_ws, r) => {
    const kind = storageKinds.find((k) => k.kind === r.kind);
    if (!kind) {
      throw new Error(`There is no storage kind "${r.kind}"`);
    }
    if (!kind.clear) {
      throw new Error(`Zero does not clear ${r.kind} here: ${kind.keeps.why}`);
    }
    const cleared = { count: kind.clear.count, size: kind.clear.size };
    walkAfter(() =>
      Object.assign(kind, {
        count: kind.keeps.count,
        size: kind.keeps.size,
        clear: { ...kind.clear, count: 0, size: kind.size === null ? null : 0 },
      })
    );
    return {
      kind: r.kind,
      cleared,
      kept: { count: kind.keeps.count, why: kind.keeps.why },
    };
  },
  worktrees: () => ({
    worktrees,
    walkedAt: Date.now(),
    partial: false,
    walking: Date.now() < walkUntil,
  }),
  worktreeRemove: (_ws, r) => {
    const w = worktrees.find((o) => o.path === r.path);
    if (!w) {
      throw new Error(
        "This folder is not a worktree that this Zero's tasks used"
      );
    }
    if (!w.removable || (w.force && !r.force)) {
      throw new Error(w.why ?? "Git could not remove the worktree");
    }
    walkAfter(() => worktrees.splice(worktrees.indexOf(w), 1));
    return { removed: true, branch: w.branch };
  },
  // Agents › Defaults › Git's lookups on GitHub (server.rs git): "nobody" isn't an account.
  gitAccount: (_ws, r) => {
    const login = String(fieldsOf(r, "args").login ?? "")
      .trim()
      .replace(LEADING_AT, "");
    if (!login || login === "nobody") {
      throw new Error(`GitHub has no account ${login}`);
    }
    return {
      login,
      name: login === "zero-agent" ? "Zero Agent" : login,
      email: `99+${login}@users.noreply.github.com`,
    };
  },
  gitCheck: (_ws, r) => ({
    title:
      fieldsOf(r, "args").login === "zero-agent"
        ? "Zero agents (signing)"
        : null,
  }),
  gitTokenStatus: () => ({ configured: false }),
  // Each account's usage read again (signins.rs read_now), then a signins event.
  readUsage: () => {
    setTimeout(signins, 30);
    return null;
  },
  // macOS asked again for the Claude logins refused in the Keychain question (signins.rs); once a minute at most.
  readClaudeLogins: () => {
    if (Date.now() - askedKeychain < 60_000) {
      throw new Error(
        "Zero asked macOS a moment ago: answer its question, or ask again in a minute"
      );
    }
    askedKeychain = Date.now();
    setTimeout(signins, 30);
    return null;
  },
  accountActivity: () => ({
    hours: activity,
    accounts: Object.fromEntries(accounts.map((a) => [a.id, a])),
  }),
  // A URL server's sign-in page (server.rs mcp_sign_in): it finishes in a browser on zerod's machine.
  mcpSignIn: (_ws, r) => {
    const server = mcpServers.find((s) => s.id === fieldsOf(r, "args").server);
    if (!server?.url) {
      throw new Error("Which server?");
    }
    // The mock's sign-in finishes at once: the row says so when the list is read again.
    if ("signedIn" in server) {
      Object.assign(server, { signedIn: true, waiting: false, notNow: false });
    }
    return { page: `https://mcp.example/authorize?server=${server.id}` };
  },
  // As mcp_servers.rs save: a name, a command or a URL; a Keychain or command value never kept; a file value left out
  // keeps the one it had.
  saveMcpServer: (_ws, r) => {
    const given = fieldsOf(r, "server");
    const name = String(given.name ?? "").trim();
    const server: Json = { ...given, name };
    if (!name) {
      throw new Error("A server needs a name");
    }
    if (
      !(String(server.command ?? "").trim() || String(server.url ?? "").trim())
    ) {
      throw new Error("A server runs a command or is at a URL");
    }
    const kept = mcpServers.find((s) => s.id === server.id);
    for (const field of ["env", "headers"]) {
      // A value read from a file keeps the one kept when none is given; any other is never kept.
      server[field] = recordsOf(server, field).map((v) => {
        if (v.from !== "file") {
          return { ...v, value: null };
        }
        if (v.value) {
          return v;
        }
        return {
          ...v,
          value:
            (kept ? recordsOf(kept, field) : []).find(
              (o) => o.name === v.name && o.from === "file"
            )?.value ?? null,
        };
      });
    }
    if (!server.id) {
      const base =
        name
          .toLowerCase()
          .replace(/[^a-z0-9]+/gu, "-")
          .replace(/^-|-$/gu, "") || "server";
      const ids = new Set(mcpServers.map((s) => s.id));
      let [id, n] = [base, 2];
      while (ids.has(id)) {
        id = `${base}-${n}`;
        n += 1;
      }
      mcpServers.push({ ...server, id });
      server.id = id;
    } else if (kept) {
      Object.assign(kept, server);
    } else {
      throw new Error(`No server ${server.id}`);
    }
    mcpChanged();
    return hidden(server);
  },
  deleteMcpServer: (_ws, r) => {
    const at = mcpServers.findIndex((s) => s.id === r.server);
    if (at < 0) {
      throw new Error(`No server ${r.server}`);
    }
    mcpServers.splice(at, 1);
    mcpChanged();
    return null;
  },
  reloadMcpServer: () => null,
  integrations: () => integrations,
  linearTeams: () => integrations,
  // Linear's OAuth page; the checks finish it (finishLinear, as the user on Linear's page).
  connectLinear: () => ({
    url: "https://linear.example/oauth/authorize?client_id=zero",
  }),
  finishLinear: () => {
    integrations.linear = "Acme";
    integrations.linearTeams = { WEB: "acme" };
    return null;
  },
  disconnectLinear: () => {
    integrations.linear = null;
    integrations.linearTeams = {};
    return integrations;
  },
  // A pasted user token: "xoxp-good" connects a second workspace, anything else is refused as Slack refuses it.
  connectSlack: (_ws, r) => {
    if (r.token !== "xoxp-good") {
      throw new Error("Slack auth.test: invalid_auth");
    }
    if (!integrations.slack.some((t) => t.team.id === "T2")) {
      integrations.slack.push({
        team: { id: "T2", name: "Side project", domain: "side" },
        channels: [],
      });
    }
    return integrations;
  },
  disconnectSlack: (_ws, r) => {
    integrations.slack = integrations.slack.filter((t) => t.team.id !== r.team);
    return integrations;
  },
  refreshSlack: () => integrations,
  removeProjectFolder: (_ws, r) => {
    const at = projects.findIndex((p) => p.path === r.cwd);
    if (at >= 0) {
      projects.splice(at, 1);
    }
    return projects;
  },
  upload: (_ws, r) => keep(textOf(r, "name"), textOf(r, "data")),
  uploadPart: (_ws, r) => {
    const upload = textOf(r, "upload");
    parts.set(upload, [
      ...(parts.get(upload) ?? []),
      Buffer.from(textOf(r, "data"), "base64"),
    ]);
    return null;
  },
  uploadDone: (_ws, r) => {
    const upload = textOf(r, "upload");
    const whole = Buffer.concat(parts.get(upload) ?? []);
    parts.delete(upload);
    if (whole.length !== r.size) {
      throw new Error("The upload's parts don't make its size");
    }
    return keep(textOf(r, "name"), whole.toString("base64"));
  },
  image: (_ws, r) => {
    // The huge task's screenshots: one picture under many paths, each fetched (and decoded) on its own, as real ones are.
    if (String(r.path).startsWith(SHOTS)) {
      shot ??= png(1600, 1000).toString("base64");
      return shot;
    }
    const data = files.get(textOf(r, "path"));
    if (!data) {
      throw new Error("Not a file a device may read");
    }
    return data;
  },
  // `events`: what this zerod sends that an older one didn't (server.rs EVENTS).
  hello: () => ({
    version: 1,
    relay: relayed,
    bridge: true,
    events: [...(old ? [] : ["browsers"]), ...(summaries ? ["summary"] : [])],
    sandbox,
    // What ids link by at first paint (zerod's last known): the mock's sample team and repos.
    integrations: {
      linearTeams: { WEB: "acme" },
      githubRepos: ["you/site", "you/zero"],
    },
  }),
  // `make web`'s (curl -d '{"op":"mockSandbox","value":"none"}' 127.0.0.1:5198/op): how zerod holds tasks (hello's
  // sandbox, 7ba732ca); "none" is a machine where only Full access starts. Read again on the next load.
  mockSandbox: (_ws, r) => {
    sandbox = String(r.value ?? "seatbelt");
    return null;
  },
  board: () => leads().map(row),
  list: (_ws, r) => [
    ...[...sessions.values()].filter((s) => !s.device).map(summary),
    ...(r.macs ? macSummaries() : []),
  ],
  // The task an address's code finds, as this machine names it: its own, a linked Mac's, or one archived.
  locate: (_ws, r) => {
    const wanted = textOf(r, "short");
    const hit = [
      ...sessions.values(),
      ...shelf.map((kept) => kept.session),
    ].find((s) => codeOf(s) === wanted);
    if (!hit) {
      throw new Error("No such task");
    }
    return { id: hit.id, short: codeOf(hit) };
  },
  spawn: (_ws, r) =>
    spawn(textOf(r, "session"), textOf(r, "prompt"), maybeTextOf(r, "label")),
  // An agent's ask or note, as the CLI's socket takes it (`zero note`, `zero ask`).
  create: (_ws, r) => {
    // An ask is about the agent's words just before it in this turn (about.rs `automatic`).
    const ask = askOf(fieldsOf(r, "ask"));
    const items = sessions.get(ask.agent.name.replace(ZEROD, ""))?.items ?? [];
    const turnItems = items.slice(
      items.findLastIndex((i) => i.kind.type === "user") + 1
    );
    const words = turnItems
      .flatMap((i) =>
        i.kind.type === "agent" && i.kind.text.trim()
          ? [{ id: i.id, text: i.kind.text }]
          : []
      )
      .at(-1);
    if (ask.kind !== "note" && words) {
      ask.about ??= {
        item: words.id,
        title: words.text.split("\n")[0].slice(0, 60),
      };
    }
    asks.push(ask);
    everyone({ event: "ask", ask });
    board();
    return { id: ask.id };
  },
  // Archived with its workers (archive.rs): they go `with` it, and come back with it.
  archive: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error(`No session ${r.session}`);
    }
    for (const gone of [s, ...team(s.id)]) {
      change(gone, { type: "archived" });
      sessions.delete(gone.id);
      shelf.push({ session: gone, at: now(), with: gone === s ? null : s.id });
    }
    board();
    return null;
  },
  unarchive: (_ws, r) => {
    const back = shelf.filter(
      (a) => a.session.id === r.session || a.with === r.session
    );
    if (!back.length) {
      throw new Error(`Nothing archived as ${r.session}`);
    }
    for (const a of back) {
      sessions.set(a.session.id, a.session);
    }
    shelf = shelf.filter((a) => !back.includes(a));
    board();
    return back.map((a) => a.session.id);
  },
  archived: () =>
    shelf
      .filter((a) => !a.with)
      .sort((a, b) => b.at - a.at)
      .map((a) => ({
        id: a.session.id,
        task: a.session.label,
        at: a.at,
        workspace: a.session.workspace,
        workers: shelf.filter((w) => w.with === a.session.id).length,
        parent: a.session.parent ?? null,
      })),
  // A lead's issue row set (`zero issue TICKET state "…" --needs --pr --field`).
  issue: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error(`No session ${r.session}`);
    }
    const ticket = textOf(r, "ticket");
    const state = oneOf(r, "state", ISSUE_STATES);
    const before = (s.issues ?? []).find((i) => i.ticket === ticket);
    const kept = {
      needs:
        maybeTextOf(r, "needs") ??
        (["you", "over"].includes(state) ? before?.needs : undefined),
      pr: maybeTextOf(r, "pr") ?? before?.pr,
      fields: before?.fields ?? [],
    };
    for (const field of textsOf(r, "fields") ?? []) {
      const [name, value] = field.split("=").map((w) => w.trim());
      const had = kept.fields.some((f) => f.name === name);
      if (value) {
        kept.fields = had
          ? kept.fields.map((f) => (f.name === name ? { name, value } : f))
          : [...kept.fields, { name, value }];
      } else {
        kept.fields = kept.fields.filter((f) => f.name !== name);
      }
    }
    change(s, {
      type: "issue",
      issue: issue(ticket, state, textOf(r, "text"), now(), kept, before),
    });
    return null;
  },
  // A task becomes this lead's worker (`zero adopt`), or a worker a task of its own (`zero detach`).
  adopt: (_ws, r) => {
    if (sessions.get(textOf(r, "thread"))?.parent) {
      throw new Error(
        "It has a lead already: a task adopts only a task of its own"
      );
    }
    return lead(textOf(r, "thread"), textOf(r, "session"));
  },
  detach: (_ws, r) => lead(textOf(r, "thread"), undefined),
  workspaces: (_ws, r) =>
    r.device ? macWorkspaces(textOf(r, "device")) : workspaces,
  // As workspaces.rs: a new one's id from its name, Zero keeps its name and stays; a removed one's tasks go to Zero.
  saveWorkspace: (_ws, r) => {
    const given = fieldsOf(r, "workspace");
    const w: Workspace = {
      ...given,
      id: maybeTextOf(given, "id") ?? "",
      name: String(given.name ?? "").trim(),
      glyph: maybeTextOf(given, "glyph") ?? "",
      color: maybeTextOf(given, "color") ?? "",
    };
    if (!w.name) {
      throw new Error("A workspace needs a name");
    }
    if (r.new) {
      callerId(
        given.id,
        ID_SLUG.test(String(given.id)),
        workspaces.some((x) => x.id === given.id)
      );
    }
    if (!w.id) {
      const base =
        w.name
          .toLowerCase()
          .replace(/[^\p{L}\p{N}]/gu, "-")
          .replace(/^-+|-+$/gu, "") || "workspace";
      const ids = new Set(workspaces.map((x) => x.id));
      let [id, n] = [base, 2];
      while (ids.has(id)) {
        id = `${base}-${n}`;
        n += 1;
      }
      w.id = id;
    }
    if (w.id === "zero") {
      w.name = "Zero";
    }
    const at = workspaces.findIndex((x) => x.id === w.id);
    if (at < 0) {
      workspaces.push(w);
    } else {
      workspaces[at] = w;
    }
    workspacesChanged();
    return w;
  },
  deleteWorkspace: (_ws, r) => {
    if (r.workspace === "zero") {
      throw new Error("Zero is always there");
    }
    const at = workspaces.findIndex((x) => x.id === r.workspace);
    if (at < 0) {
      throw new Error(`No workspace ${r.workspace}`);
    }
    workspaces.splice(at, 1);
    for (const t of sessions.values()) {
      if (t.workspace === r.workspace && !t.device) {
        t.workspace = "zero";
      }
    }
    workspacesChanged();
    board();
    return null;
  },
  // As zerod's (7e579fc7): a workspace's leads as dragged, kept as its `tasks`; an empty list clears it.
  arrangeTasks: (_ws, r) => {
    const w = workspaces.find((x) => x.id === textOf(r, "workspace"));
    if (!(w && Array.isArray(r.sessions))) {
      throw new Error("Which workspace, in which order?");
    }
    const arranged = (r.sessions as unknown[]).map(String);
    w.tasks = arranged.length ? arranged : undefined;
    workspacesChanged();
    return null;
  },
  reorderWorkspaces: (_ws, r) => {
    if (!Array.isArray(r.order)) {
      throw new Error("In which order?");
    }
    const named = (r.order as string[]).flatMap((id, i, all) =>
      all.indexOf(id) === i ? workspaces.filter((w) => w.id === id) : []
    );
    const ordered = [...named, ...workspaces.filter((w) => !named.includes(w))];
    workspaces.splice(0, workspaces.length, ...ordered);
    workspacesChanged();
    return workspaces;
  },
  placeInWorkspace: (_ws, r) => {
    const t = sessions.get(textOf(r, "session"));
    if (!t) {
      throw new Error("No such session");
    }
    const to = maybeTextOf(r, "workspace") || "zero";
    if (!workspaces.some((w) => w.id === to)) {
      throw new Error(`No workspace ${to}`);
    }
    if (t.workspace !== to) {
      change(t, { type: "placed", workspace: to });
    }
    board();
    return null;
  },
  // As zerod's feed: the board at once, then on each change.
  // The feed's first events once per socket, as zerod starts a connection's feed once (connection.rs).
  subscribe: (page, r) => {
    const ws = must(page, "A page's socket");
    const first = !ws.data.subscribed;
    ws.data.subscribed = true;
    ws.data.macs = r.macs === true;
    ws.data.quiet =
      summaries && r.summaries === true
        ? { opened: new Set(), said: new Map() }
        : undefined;
    if (!first) {
      return null;
    }
    subscribedAt = Date.now();
    setTimeout(board, LATE_MS);
    send(ws, { event: "uses", tasks: uses });
    send(ws, { event: "left", tasks: left });
    send(ws, { event: "board", rows: rowsFor(ws) });
    // The other machines' tasks, each a `session` with no items until it's opened (federation.rs `serve`).
    if (ws.data.macs) {
      for (const s of macSummaries()) {
        send(ws, {
          event: "session",
          conversation: { ...s, items: [], attention: "idle" },
          earlier: 0,
        });
      }
    }
    return null;
  },
  // Dev servers (server/servers.rs): the list, a server's log's end, Restart (its exits forgotten) and Stop (forgotten).
  servers: () => servers,
  serverLogs: (_ws, r) => {
    const given = fieldsOf(r, "server");
    const lines = Number(given.lines ?? 100);
    const log = serverLog[textOf(given, "name")] ?? "";
    return { log: log.split("\n").slice(-lines).join("\n") };
  },
  serverRestart: (_ws, r) => {
    const restarted = servers.find(
      (s) => s.name === textOf(fieldsOf(r, "server"), "name")
    );
    if (!restarted) {
      throw new Error("No server: zero server list");
    }
    Object.assign(restarted, {
      state: "starting",
      asleep: false,
      restarts: 0,
      since: now(),
    });
    setTimeout(() => {
      restarted.state = "running";
    }, 4000);
    return restarted;
  },
  serverStop: (_ws, r) => {
    const at = servers.findIndex(
      (s) => s.name === textOf(fieldsOf(r, "server"), "name")
    );
    if (at < 0) {
      throw new Error("No server: zero server list");
    }
    servers.splice(at, 1);
    return null;
  },
  // The details pane: what a task follows, unfollowed (some, or all); what it left running, stopped (some, or all).
  following: (_ws, r) =>
    follows.filter((f) => !r.session || f.session === r.session),
  unfollow: (_ws, r) => {
    const gone = follows.filter(
      (f) =>
        f.session === r.session &&
        (r.all === true || textsOf(r, "topics")?.includes(f.topic))
    );
    for (const f of gone) {
      follows.splice(follows.indexOf(f), 1);
    }
    everyone({ event: "following" });
    return { removed: gone.length };
  },
  stopLeft: (_ws, r) => {
    const mine = left[textOf(r, "session")];
    if (!mine) {
      return { stopped: 0 };
    }
    const things = textsOf(fieldsOf(r, "args"), "things");
    const stoppedThings = mine.things.filter(
      (t) => !things || things.includes(t.id)
    );
    mine.things = mine.things.filter((t) => !stoppedThings.includes(t));
    if (!mine.things.length) {
      delete left[textOf(r, "session")];
    }
    everyone({ event: "left", tasks: left });
    return { stopped: stoppedThings.length };
  },
  inbox: (ws, r) => {
    send(must(ws, "A page's socket"), {
      event: "asks",
      asks: [...asks, ...(r.macs ? macAsks() : [])],
      offline: [],
      reachable: [],
    });
    return null;
  },
  // A task the page left: a summary again (connection.rs `leave`).
  leave: (ws, r) => {
    ws?.data.quiet?.opened.delete(textOf(r, "session"));
    return null;
  },
  recent: (ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    ws?.data.quiet?.opened.add(s.id);
    return {
      conversation: { ...s, items: s.items.slice(-40) },
      earlier: Math.max(0, s.items.length - 40),
    };
  },
  items: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    const end = s.items.findIndex((i) => i.id === r.before);
    const from = r.from ? s.items.findIndex((i) => i.id === r.from) : -1;
    return s.items.slice(
      from >= 0 && from < end ? from : Math.max(0, end - Number(r.limit ?? 60)),
      end
    );
  },
  // A window of the items (pages.rs `window`): from an item, or after one, `limit` of them, with how many before and after.
  window: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    const at = s.items.findIndex((i) => i.id === (r.from ?? r.after));
    if (at < 0) {
      return { items: [], earlier: 0, later: 0 };
    }
    const first = r.from ? at : at + 1;
    const end = Math.min(first + Number(r.limit ?? 60), s.items.length);
    return {
      items: s.items.slice(first, end),
      earlier: first,
      later: s.items.length - end,
    };
  },
  // The user's own messages, each with the final answer of its turn (pages.rs `outline`).
  outline: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    return s.items.flatMap((i, n) => {
      if (i.kind.type !== "user" || FROM.test(i.kind.text)) {
        return [];
      }
      const after = s.items.slice(n + 1);
      const next = after.findIndex((t) => t.kind.type === "user");
      const final = (next < 0 ? after : after.slice(0, next)).find(
        (t) => t.kind.type === "agent" && t.kind.finalAnswer
      );
      const reply = final?.kind.type === "agent" ? final.kind.text : undefined;
      return [
        {
          id: i.id,
          text: i.kind.text.slice(0, 300),
          answer: reply?.slice(0, 400) ?? null,
        },
      ];
    });
  },
  // The task's CLI in the terminal on zerod's machine, and back (daemon/terminals.rs): here, only the change.
  // Move to project (start.rs move_to): out of its own ~/Zero folder into a project, between turns.
  setCwd: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    if (!USERS_YOU_ZERO.test(s.cwd)) {
      throw new Error(
        "Only a task in a folder of its own in ~/Zero moves to a project"
      );
    }
    const cwd = textOf(r, "cwd");
    if (!(cwd in disk) || cwd === s.cwd) {
      throw new Error(`${cwd} isn't a folder to move it to`);
    }
    if (["working", "waiting", "starting"].includes(s.status)) {
      throw new Error("It's in a turn: move it once the turn ends");
    }
    delete disk[s.cwd];
    disk[`${home}/Zero`] = disk[`${home}/Zero`].filter(
      (name) => `${home}/Zero/${name}` !== s.cwd
    );
    s.cwd = cwd;
    change(s, { type: "moved", cwd });
    return null;
  },
  // The folders a move suggests (moving.rs): the task's own, sized as zerod has none here to measure.
  moveFolders: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    return [{ path: s.cwd, size: 0 }];
  },
  // The Move button (moving.rs op): refused here as zerod refuses a task in a turn, or a machine not linked.
  move: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    if (["working", "waiting", "starting"].includes(s.status)) {
      throw new Error("It's in a turn: move it once the turn ends");
    }
    const to = String((r.args as { to?: string } | undefined)?.to ?? "");
    throw new Error(`No machine ${to} is linked with this one`);
  },
  openTerminal: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    change(s, { type: "terminal", terminal: { id: "4242", mark: 0 } });
    board();
    return { terminal: "4242" };
  },
  closeTerminal: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (s?.terminal) {
      change(s, { type: "terminal", terminal: null });
      board();
    }
    return null;
  },
  // Stopped: what's queued is held until the user says (queueing again, or Send).
  interrupt: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (s?.queue?.length) {
      s.held = true;
      board();
    }
    stopped.add(textOf(r, "session"));
    return null;
  },
  // For after the current turn; between turns it goes now. Queueing lets a held queue go on.
  queue: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    const images = textsOf(r, "images");
    const queued: Queued = {
      id: maybeTextOf(r, "item") ?? `q-${now()}`,
      text: textOf(r, "text"),
      ...(images?.length && { images }),
    };
    s.held = false;
    // Paused, it waits for Resume.
    if (s.paused || ["working", "waiting", "starting"].includes(s.status)) {
      s.queue = [...(s.queue ?? []), queued];
    } else {
      post(s, queued.text, images, queued.id);
    }
    board();
    return queued;
  },
  unqueue: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    const gone = s?.queue?.find((q) => q.id === r.item);
    if (!(s && gone)) {
      throw new Error("It isn't queued: Zero sent it on already");
    }
    // The mock's own: a message saying "can't unqueue" is refused for another reason, to see the strip say it.
    if (CANT_UNQUEUE.test(gone.text)) {
      throw new Error("its agent isn't answering");
    }
    s.queue = s.queue?.filter((q) => q !== gone) ?? [];
    if (!s.queue.length) {
      s.held = false;
    }
    board();
    return gone;
  },
  release: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    s.held = false;
    board();
    if (s.status !== "working" && s.status !== "waiting") {
      drain(s);
    }
    return null;
  },
  decide: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    const approval = s?.approvals.find((a) => a.id === r.approval);
    if (!(s && approval)) {
      throw new Error("That approval isn't waiting");
    }
    settle(s, approval, textOf(r, "choice"));
    return null;
  },
  send: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such task");
    }
    // A model or effort picked between turns comes with the message (zerod's ModelChoice).
    const model = maybeTextOf(r, "model");
    const effort = maybeTextOf(r, "effort");
    if (model || effort) {
      change(s, { type: "thread", thread: s.id, model, effort });
    }
    post(s, textOf(r, "text"), textsOf(r, "images"), maybeTextOf(r, "item"));
    // The user's own message lets a task its browser stopped act again (browserControl resume).
    const drives = browserDriving.get(String(r.session));
    if (drives?.stopped) {
      drives.stopped = false;
      browsersChanged();
    }
    return null;
  },
  start: (_ws, r) => start(r),
  pad: (_ws, r) => padTool(String(r.tool), fieldsOf(r, "args")),
  padPurge: (_ws, r) => {
    const at = trashed.findIndex((p) => p.id === fieldsOf(r, "args").pad);
    if (at < 0) {
      throw new Error("Not in the trash");
    }
    trashed.splice(at, 1);
    everyone({ event: "pads" });
    return { purged: true };
  },
  // Loops (notes.rs): by name, a new one in the workspace given, Zero's else; its children the loops its body names.
  loops: () => mockLoops.map(loopOf),
  loop: (_ws, r) => loopOf(findLoop(r.name)),
  saveLoop: (_ws, r) => {
    const name = String(r.name ?? "");
    if (!KEBAB_ID.test(name) || name.length > 60) {
      throw new Error(`${name} isn't a loop's name`);
    }
    let l = mockLoops.find((x) => x.name === name);
    if (r.new && l) {
      throw new Error("That id is taken");
    }
    if (!l) {
      l = {
        name,
        description: "",
        body: "",
        workspace: String(r.workspace ?? "zero"),
        uses: [],
      };
      mockLoops.push(l);
    }
    l.description = String(r.description ?? "").trim();
    l.body = String(r.body ?? "");
    everyone({ event: "loops" });
    return loopOf(l);
  },
  deleteLoop: (_ws, r) => {
    mockLoops.splice(mockLoops.indexOf(findLoop(r.name)), 1);
    everyone({ event: "loops" });
    return null;
  },
  later: (_ws, r) => {
    const args = fieldsOf(r, "args");
    const result = (() => {
      switch (r.tool) {
        case "list": {
          const query = String(args.query ?? "").toLowerCase();
          return shelved
            .filter(
              (i) =>
                !query ||
                `${i.note}\n${i.task ?? ""}\n${i.artifact}`
                  .toLowerCase()
                  .includes(query)
            )
            .sort(
              (a, b) => Number(a.done) - Number(b.done) || b.saved - a.saved
            )
            .map(({ artifact, ...i }) => i);
        }
        case "view":
          return laterItem(args.item);
        case "save":
          return saveLater(args);
        case "edit": {
          const item = laterItem(args.item);
          if (args.done !== undefined) {
            item.done = args.done === true;
          }
          if (args.keep) {
            item.suggested = false;
          }
          if (args.note !== undefined) {
            item.note = String(args.note).trim() || item.note;
          }
          item.updated = seconds(now());
          return item;
        }
        case "delete": {
          const item = laterItem(args.item);
          shelved.splice(shelved.indexOf(item), 1);
          bringBack(item.resume);
          return { deleted: true };
        }
        default:
          throw new Error(`No later tool ${r.tool}`);
      }
    })();
    if (r.tool !== "list" && r.tool !== "view") {
      everyone({ event: "later" });
    }
    return result;
  },
  saveForLater: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error(`No session ${r.session}`);
    }
    const item = saveLater({
      note: s.label,
      artifact: "",
      from: s.id,
      task: s.label,
      asked: true,
      resume: s.id,
    });
    s.savedForLater = true;
    board();
    everyone({ event: "later" });
    return item;
  },
  resumeLater: (_ws, r) => {
    const item = laterItem(fieldsOf(r, "args").item);
    if (!item.resume) {
      throw new Error("That item isn't a task saved for later");
    }
    bringBack(item.resume);
    item.done = true;
    everyone({ event: "later" });
    return { session: item.resume };
  },
  // New task's project folders, over a canned home: no disk read, zerod's refusals (projects.rs).
  // Not one federation.rs forwards: another Mac's are refused, as zerod refuses them.
  projectFolders: (_ws, r) => {
    if (r.device) {
      throw new Error(
        "projectFolders isn't made on another Mac from here: make it on that Mac"
      );
    }
    return projects;
  },
  addProjectFolder: (_ws, r) => {
    const path = String(r.cwd ?? "").replace(SLASHES_AFTER_CHAR, "$1");
    if (!path.startsWith("/")) {
      throw new Error("A project is a folder by its full path");
    }
    if (!(path in disk)) {
      throw new Error(`No folder at ${r.cwd}`);
    }
    if (path === "/") {
      throw new Error("Not the whole disk: a project is a folder in it");
    }
    if (path.split("/").includes(".zero")) {
      throw new Error("Zero's own folder isn't a project");
    }
    const name =
      String(r.name ?? "").trim() || path.slice(path.lastIndexOf("/") + 1);
    const kept = projects.find((p) => p.path === path);
    if (kept) {
      kept.name = name;
    } else {
      projects.push({ path, name });
    }
    return projects;
  },
  browseFolders: (_ws, r) => {
    const path =
      r.cwd === undefined
        ? home
        : String(r.cwd).replace(SLASHES_AFTER_CHAR, "$1");
    if (!path.startsWith("/")) {
      throw new Error("A folder by its full path");
    }
    if (path.split("/").includes("..")) {
      throw new Error("A path without ..");
    }
    if (!(path in disk)) {
      throw new Error(`Not a folder: ${r.cwd}`);
    }
    if (path !== home && !path.startsWith(`${home}/`)) {
      throw new Error("Only folders in your home folder");
    }
    if (
      path
        .slice(home.length)
        .split("/")
        .some((part) => part.startsWith("."))
    ) {
      throw new Error("A hidden folder isn't listed");
    }
    return {
      path,
      folders: disk[path].filter((name) => !name.startsWith(".")),
    };
  },
  claudeModels: () => [
    {
      value: "default",
      displayName: "Default (recommended)",
      description: "Opus 5.5",
      supportedEffortLevels: ["low", "medium", "high", "xhigh", "max"],
    },
    {
      value: "opus",
      displayName: "Opus 5.5",
      description: "For complex work",
      supportedEffortLevels: ["low", "medium", "high", "xhigh", "max"],
    },
    {
      value: "sonnet",
      displayName: "Sonnet 5.5",
      description: "For everyday tasks",
      supportedEffortLevels: ["low", "medium", "high"],
    },
    {
      value: "haiku",
      displayName: "Haiku 5.5",
      description: "Fastest",
      supportedEffortLevels: [],
    },
  ],
  agentModels: (_ws, r) => {
    if (!setUp(textOf(r, "provider"))) {
      return [];
    }
    // OpenCode's are an account's (its key's): none with no OpenCode key (zerod's NO_OPENCODE_KEY then).
    if (
      r.provider === "opencode" &&
      !accounts.some((a) => a.cli === "opencode" && !a.pending)
    ) {
      return [];
    }
    if (r.provider === "codex") {
      return [
        {
          id: "gpt-6.1",
          name: "GPT-6.1",
          levels: ["low", "medium", "high"].map((id) => ({
            id,
            name: id[0].toUpperCase() + id.slice(1),
          })),
          defaultLevel: "medium",
        },
      ];
    }
    return [
      {
        id: "opencode-go/glm-5.3",
        name: "glm-5.3",
        provider: "opencode-go",
      },
      ...(stress
        ? [
            {
              id: "openrouter/an-unusually-long-model-name-from-a-provider-preview-2026-11-30",
              name: "an-unusually-long-model-name-from-a-provider-preview-2026-11-30",
              provider: "openrouter",
            },
            ...Array.from({ length: 22 }, (_, n) => ({
              id: `openrouter/model-${n + 1}`,
              name: `model-${n + 1}`,
              provider: "openrouter",
            })),
          ]
        : []),
    ];
  },
  // As send.rs: mid-turn, kept for the next turn (what it has already, dropped); between turns, now.
  switch: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such session");
    }
    const provider = maybeTextOf(r, "provider");
    const model = maybeTextOf(r, "model");
    const effort = maybeTextOf(r, "effort");
    // As zerod's: OpenCode's session takes a model once it has started (its first answer).
    if (
      s.provider === "opencode" &&
      (provider ?? "opencode") === "opencode" &&
      !s.items.some((i) => i.kind.type === "agent")
    ) {
      throw new Error(
        "OpenCode hasn't started yet: pick the model with your next message"
      );
    }
    if (s.status === "working") {
      s.next = keptForNext(s, provider, model, effort);
      board();
    } else if (provider && provider !== s.provider) {
      change(s, {
        type: "switched",
        provider,
        model: model ?? null,
        effort: effort ?? null,
      });
    } else {
      change(s, { type: "thread", thread: s.id, model, effort });
    }
    return null;
  },
  // As send.rs set_advisor: mid-turn kept for the next turn ("" for none, dropped when it's the one it has); between
  // turns, now.
  setAdvisor: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such session");
    }
    const advisor = maybeTextOf(r, "advisor") || null;
    if (s.status === "working") {
      const { advisor: _, ...rest } = s.next ?? {};
      s.next =
        advisor === (s.advisor ?? null)
          ? rest
          : { ...rest, advisor: advisor ?? "" };
      board();
    } else if (advisor !== (s.advisor ?? null)) {
      change(s, { type: "advised", advisor });
    }
    return null;
  },
  setPermissions: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such session");
    }
    const permissions = oneOf(r, "permissions", PERMISSIONS);
    if (s.status === "working") {
      const { permissions: _, ...rest } = s.next ?? {};
      s.next = permissions === s.permissions ? rest : { ...rest, permissions };
      board();
    } else if (permissions !== s.permissions) {
      change(s, { type: "permitted", permissions });
    }
    return null;
  },
  // Two Claude accounts, the first the default; a Codex one still signing in (no task may take it).
  signIns: () => {
    for (const [id, f] of Object.entries(failed)) {
      if (secs(now()) - f.at >= 600) {
        delete failed[id];
      }
    }
    // The Claude accounts signed in by /login keep their sign-in in the Keychain (zerod's sandbox says so).
    const note = {
      reason:
        "Its sign-in is in the Keychain, so its tasks can read the Keychain.",
      cure: "Run claude setup-token and add the token.",
    };
    const keychainOpen = {
      signins: Object.fromEntries(
        accounts
          .filter((a) => a.kind === "claudeHome" && !a.pending)
          .map((a) => [a.id, note])
      ),
    };
    // As zerod's `found` (signins.rs clis_found): each CLI on the PATH or not; a check takes one away (mockFound).
    // Shared sign-ins: keys and setup-tokens are on every linked machine too; a login a CLI refreshes stays here.
    const machines = Object.fromEntries(
      accounts
        .filter((a) => !a.pending)
        .map((a) => [
          a.id,
          a.kind === "apiKey" || a.kind === "token"
            ? ["MacBook Pro", "Studio"]
            : ["MacBook Pro"],
        ])
    );
    return {
      signins: accounts.map((a) => ({ ...a, endsAt: endsAt[a.id] ?? null })),
      machines,
      keychain: true,
      defaults,
      usage,
      refused,
      lastTurn,
      failed,
      replaced,
      atLimit: Object.fromEntries(
        accounts.filter((a) => !a.pending).map((a) => [a.id, atLimitOf(a)])
      ),
      keychainOpen,
      lease: Object.fromEntries(
        [...signedOut].map((id) => [id, "Signed out. Sign in to it again."])
      ),
      signedOut: [...signedOut].sort(),
      ...(old ? {} : { found }),
    };
  },
  // As server/signins.rs, with stand-in values: Claude's setup-token takes "good-code"; Codex's device code is finished
  // by the checks (finishCodex, as the user on ChatGPT's page). No token is ever in an answer or event.
  claudeToken: (_ws, r) => {
    const { id } = pendingSignIn(
      "claude",
      "token",
      String(fieldsOf(r, "signin").label ?? "").trim() || "Claude"
    );
    awaitingCode.add(id);
    return { id, page: "https://claude.example/oauth/authorize?code=true" };
  },
  // Claude Code's /login: done once the user signs in on its page (finishClaude, as when the page is on zerod's own
  // machine), or by the code the page shows elsewhere. Its account takes the email Claude Code reports, unless named.
  claudeSignIn: (_ws, r) => {
    const { id } = pendingSignIn(
      "claude",
      "claudeHome",
      String(fieldsOf(r, "signin").label ?? "").trim() || "Claude"
    );
    const { replaces } = fieldsOf(r, "signin");
    const target = accounts.find((a) => a.id === replaces);
    if (typeof replaces === "string" && target) {
      replacing[id] = replaces;
      // Claude Code signs in as the same email, unless the code typed is "other-code" (signInCode).
      const pending = accounts.find((a) => a.id === id);
      if (pending) {
        pending.label = target.label;
      }
    }
    awaitingCode.add(id);
    return { id, page: "https://claude.example/oauth/authorize?login=true" };
  },
  finishClaude: () => {
    for (const a of accounts.filter(
      (pending) => pending.kind === "claudeHome" && pending.pending
    )) {
      awaitingCode.delete(a.id);
      endSignIn(a.id, loggedIn(a));
    }
    return null;
  },
  signInCode: (_ws, r) => {
    const signin = fieldsOf(r, "signin");
    const id = textOf(signin, "id");
    const typed = String(signin.code ?? "").trim();
    if (
      !typed ||
      typed.length > 2048 ||
      [...typed].some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127)
    ) {
      throw new Error(
        "That isn't a sign-in code: paste the one line the page shows"
      );
    }
    if (!awaitingCode.delete(id)) {
      throw new Error("No sign-in is waiting for a code");
    }
    const a = accounts.find((entry) => entry.id === id);
    const login = a?.kind === "claudeHome";
    const reason = login
      ? "Claude Code didn't sign in"
      : "Claude Code's sign-in ended without a token";
    setTimeout(() => {
      let signedIn: Partial<Account> | undefined;
      if (typed === "good-code") {
        signedIn = login && a ? loggedIn(a) : {};
      } else if (typed === "other-code" && login) {
        signedIn = { label: "other@login.example", plan: "max" };
      }
      endSignIn(id, signedIn, reason);
    }, 400);
    return null;
  },
  codexSignIn: (_ws, r) => {
    // Codex's own browser sign-in: its page, which answers localhost:1455 on zerod's machine (finishCodex, or the
    // address given to codexSignInCallback, ends it).
    if (!fieldsOf(r, "signin").device) {
      const { id } = pendingSignIn(
        "codex",
        "codexHome",
        String(fieldsOf(r, "signin").label ?? "").trim() || "Codex"
      );
      const { replaces } = fieldsOf(r, "signin");
      if (typeof replaces === "string") {
        replacing[id] = replaces;
      }
      return { id, page: "https://auth.example/oauth/authorize?codex=1" };
    }
    const { id } = pendingSignIn(
      "codex",
      "codexHome",
      String(fieldsOf(r, "signin").label ?? "").trim() || "Codex"
    );
    return {
      id,
      page: "https://auth.example/codex/device",
      code: "WXYZ-12345",
    };
  },
  // As zerod's: the address OpenAI sent the browser back to, handed to the sign-in waiting on it.
  codexSignInCallback: (_ws, r) => {
    const url = String(fieldsOf(r, "signin").url ?? "");
    if (!CODEX_CALLBACK.test(url)) {
      throw new Error(
        "That isn't the address a Codex sign-in ends on (http://localhost:1455/auth/callback?code=…)"
      );
    }
    const waiting = accounts.find(
      (a) => a.cli === "codex" && a.pending && a.id !== "x-new"
    );
    if (!waiting) {
      throw new Error("No Codex sign-in is waiting");
    }
    endSignIn(waiting.id, { label: "you@chatgpt.example", plan: "plus" });
    return null;
  },
  finishCodex: () => {
    // A label given at the start stays; one still called Codex takes its email (signins.rs name_accounts).
    for (const a of accounts.filter(
      (pending) =>
        pending.cli === "codex" && pending.pending && pending.id !== "x-new"
    )) {
      endSignIn(a.id, {
        ...(a.label === "Codex" && { label: "you@chatgpt.example" }),
        plan: "plus",
      });
    }
    return null;
  },
  // As zerod's Tailscale ops (the Tailscale task's): the page served at this machine's ts.net name on a click.
  tailscale: () => tailscale,
  tailscaleServe: () => {
    tailscale.serving = true;
    tailscale.url = "https://studio.tail1234.ts.net";
    return tailscale;
  },
  tailscaleStop: () => {
    tailscale.serving = false;
    tailscale.url = undefined;
    return tailscale;
  },
  tailscaleCode: () => {
    if (!tailscale.serving) {
      throw new Error("Use Tailscale first");
    }
    return { code: "604217", url: tailscale.url };
  },
  signInAtLimit: (_ws, r) => {
    const { id, use } = fieldsOf(r, "signin");
    const signin = accounts.find((a) => a.id === id && !a.pending);
    if (!signin) {
      throw new Error(`No sign-in ${String(id)}`);
    }
    if (typeof use === "boolean") {
      atLimit[signin.id] = use;
    } else {
      delete atLimit[signin.id];
    }
    signins();
    return signin;
  },
  // The op proposed to zerod for a browser's Rename (Beta daemon 2): only the label changes.
  renameSignIn: (_ws, r) => {
    const signin = accounts.find(
      (a) => a.id === fieldsOf(r, "signin").id && !a.pending
    );
    if (!signin) {
      throw new Error("No such account");
    }
    const label = String(fieldsOf(r, "signin").label ?? "").trim();
    if (!label) {
      throw new Error("A name, please");
    }
    signin.label = label;
    signins();
    return signin;
  },
  saveSignIn: (_ws, r) => {
    const given = fieldsOf(r, "signin");
    const cli = textOf(given, "cli");
    const variable = maybeTextOf(given, "variable");
    if (given.kind !== "apiKey" || cli === "codex") {
      throw new Error(
        "A browser saves an API key only: sign other accounts in by their CLI's own flow"
      );
    }
    signinIds += 1;
    const signin: Account = {
      id: `s-${signinIds}`,
      cli,
      kind: "apiKey",
      label: textOf(given, "label"),
      ...(variable && { variable }),
    };
    if (!String(given.value ?? "").trim()) {
      throw new Error("Which key?");
    }
    accounts.push(signin);
    signins();
    return signin;
  },
  deleteSignIn: (_ws, r) => {
    const at = accounts.findIndex((a) => a.id === r.signin);
    if (at < 0) {
      throw new Error(`No sign-in ${r.signin}`);
    }
    const [gone] = accounts.splice(at, 1);
    awaitingCode.delete(gone.id);
    if (defaults[gone.cli] === gone.id) {
      delete defaults[gone.cli];
    }
    signins();
    return null;
  },
  defaultSignIn: (_ws, r) => {
    const signin = fieldsOf(r, "signin");
    const cli = textOf(signin, "cli");
    const id = textOf(signin, "id");
    if (!accounts.some((a) => a.id === id && a.cli === cli && !a.pending)) {
      throw new Error(`No sign-in ${id}`);
    }
    defaults[cli] = id;
    signins();
    return null;
  },
  // As send.rs move_to_account: between turns, onto another account of the task's own agent.
  switchAccount: (_ws, r) => {
    const s = sessions.get(textOf(r, "session"));
    if (!s) {
      throw new Error("No such session");
    }
    const to = accounts.find((a) => a.id === r.signin && !a.pending);
    if (!to) {
      throw new Error(`No sign-in ${r.signin}`);
    }
    if (to.cli !== s.provider) {
      throw new Error(
        `${to.label} is a ${to.cli} account: this task runs ${s.provider}`
      );
    }
    if (s.status === "working" || s.status === "waiting") {
      throw new Error("Claude Code is working; stop its turn first");
    }
    if (s.signin !== to.id) {
      change(s, { type: "signedIn", signin: to.id });
    }
    return null;
  },
  // A check's switch: an agent's proposed MCP server (inbox.rs mcp_ask), as zerod words it, its env names without values.
  mockMcpAsk: () => {
    const ask: MockAsk = {
      id: `ask-mcp-${now()}`,
      kind: "approve",
      title: "Add the MCP server Sentry?",
      body: "To read the crash reports, in the Acme Web workspace.",
      command: "npx -y @sentry/mcp-server",
      options: ["Add it", "Reject", "Something else…"],
      state: "waiting",
      output: "",
      mcp: {
        id: "",
        name: "Sentry",
        command: "npx",
        args: ["-y", "@sentry/mcp-server"],
        url: null,
        env: [{ name: "SENTRY_TOKEN", value: null, from: "keychain" }],
        headers: [],
        workspaces: ["acme"],
        enabled: true,
        lazy: false,
      },
      agent: { name: "zerod-s-dark", host: "mac" },
      createdAt: iso(now()),
    };
    asks.push(ask);
    everyone({ event: "ask", ask });
    return { id: ask.id };
  },
  // Where Apple's push reaches the app (tunnel.rs push_token): kept by zerod with the device; here, said.
  pushToken: (_ws, r) => {
    console.info(`pushToken ${textOf(r, "token")}`);
    return null;
  },
  choose: (_ws, r) => {
    const ask = asks.find((a) => a.id === r.ask);
    const s = ask?.request ? sessions.get(askTask(ask)) : undefined;
    const approval = ask && s?.approvals.find((a) => a.id === ask.request);
    const option = Number(r.option);
    if (!(s && approval)) {
      return answer(textOf(r, "ask"), ask?.options[option], option);
    }
    settle(s, approval, approval.choices[option].id);
    return null;
  },
  // "label: text", as inbox.rs `answer` words it.
  answerAsk: (_ws, r) => {
    const ask = asks.find((a) => a.id === r.ask);
    const option = Number(r.option);
    const label = (ask?.options[option] ?? "").replace(LABEL_END, "");
    const text = maybeTextOf(r, "text")?.trim();
    return answer(textOf(r, "ask"), text ? `${label}: ${text}` : label, option);
  },
  // A finished ask off the Inbox (inbox.rs `dismiss`): one still open stays.
  dismiss: (_ws, r) => {
    const at = asks.findIndex(
      (a) => a.id === r.ask && a.state !== "waiting" && a.state !== "running"
    );
    if (at >= 0) {
      asks.splice(at, 1);
      everyone({ event: "removed", ask: r.ask });
    }
    return null;
  },
  cancelRun: (_ws, r) => {
    const ask = asks.find((a) => a.id === r.ask && a.state === "running");
    if (ask) {
      ask.stopped = true;
    }
    return null;
  },
  reply: (_ws, r) => answer(textOf(r, "ask"), maybeTextOf(r, "text")),
  // A run's sudo given its password on the run's card, or told none comes (no text): zerod answers null.
  runPassword: (_ws, r) => {
    textOf(r, "ask");
    return null;
  },
  // Esc after an answer: the card waits again (what the mock already told the task stays said).
  takeBack: (_ws, r) => {
    const ask = asks.find((a) => a.id === r.ask);
    if (ask?.state !== "pending") {
      throw new Error("That answer can't be taken back now");
    }
    clearTimeout(staged.get(ask.id));
    Object.assign(ask, { state: "waiting", answer: null, choice: null });
    everyone({ event: "ask", ask });
    return null;
  },
  // Zero for Chrome's link, as zerod's own page makes it (BrowsersSettings).
  pairExtension: () => ({
    link: `zero://pair?relay=&mac=mac-self-0000&key=AAAA&code=${CODE}`,
    code: CODE,
    until: Math.round(now() / 1000) + 300,
  }),
};

const askTask = (ask: MockAsk) => ask.agent.name.replace("zerod-", "");

// The inbox's copy of a task's approval, as bridge.rs makes it: answering either settles both.
function copy(s: Session, approval: MockApproval, at = now()) {
  const ask: MockAsk = {
    id: `perm-${approval.id}`,
    kind: "permission",
    title: approval.command ? "Allow this command?" : approval.title,
    body: approval.reason ?? "",
    options: approval.choices.map((c) => c.label),
    command: approval.command,
    request: approval.id,
    state: "waiting",
    output: "",
    agent: { name: `zerod-${s.id}`, host: "mac" },
    createdAt: iso(at),
  };
  asks.push(ask);
  return ask;
}

function settle(s: Session, approval: MockApproval, choice: string) {
  s.approvals = s.approvals.filter((a) => a !== approval);
  change(s, { type: "resolved", approval: approval.id });
  const copied = asks.find(
    (a) => a.request === approval.id && a.state === "waiting"
  );
  if (copied) {
    asks.splice(asks.indexOf(copied), 1);
    everyone({ event: "removed", ask: copied.id });
  }
  turn(s, choice === "allow" ? "You allowed it." : "You denied it.");
}

const LABEL_END = /[….\s]+$/u;
// Held as zerod holds an answer (inbox.rs `stage`): pending for the take-back time, then given.
const TAKE_BACK = 2000;
const staged = new Map<string, ReturnType<typeof setTimeout>>();
function answer(id: string, said: string | undefined, choice?: number) {
  const ask = asks.find((a) => a.id === id);
  if (ask?.state !== "waiting") {
    throw new Error("That ask isn't waiting");
  }
  Object.assign(ask, {
    state: "pending",
    answer: said,
    choice: choice ?? null,
  });
  everyone({ event: "ask", ask });
  staged.set(
    id,
    setTimeout(() => {
      staged.delete(id);
      commit(ask, said);
    }, TAKE_BACK)
  );
  return null;
}
function commit(ask: MockAsk, said: string | undefined) {
  const { id } = ask;
  if (ask.kind === "run" && said === "Run") {
    run(ask);
    return;
  }
  const no = declines(ask as Ask);
  ask.state = no ? "declined" : "answered";
  ask.answer = said;
  ask.answeredAt = iso(now());
  everyone({ event: "ask", ask });
  const s = task(askTask(ask));
  let words = `The user answered your ask ${id} ("${ask.title}"): ${said}`;
  if (ask.kind === "run") {
    words = `The user rejected your command ${id} (\`${ask.command}\`): ${said}`;
  } else if (no) {
    words = `The user declined your ask ${id} ("${ask.title}"): ${said}`;
  }
  change(s, {
    type: "item",
    item: user(`g-${now()}`, `<!-- from: zero -->\n${words}`, now()),
  });
  turn(s, `You chose ${said}.`);
  return null;
}

// A run as zerod's runs.rs follows one, faked: never run here (this mock's op door takes any local caller). Its output
// is what its `printf '…'` says, a line at a time, then it waits out its `sleep N`; its exit code its `exit N`, else 0.
async function run(ask: MockAsk) {
  ask.state = "running";
  ask.output ??= "";
  everyone({ event: "ask", ask });
  const said =
    PRINTF.exec(ask.command ?? "")?.[1].replaceAll("\\n", "\n") ?? "";
  await inTurn(said.split(AFTER_NEWLINE).filter(Boolean), async (line) => {
    await sleep(300);
    ask.output += line;
    everyone({ event: "output", ask: ask.id, chunk: line });
  });
  const until =
    now() + 1000 * Number(SLEEP.exec(ask.command ?? "")?.[1] ?? 0.3);
  // Its sleep, looked at every 100 ms so a stop ends it early.
  const sleepOut = async (): Promise<void> => {
    if (now() >= until || ask.stopped) {
      return;
    }
    await sleep(100);
    return sleepOut();
  };
  await sleepOut();
  // Stopped by the user (cancelRun): answered, its output kept, no exit code.
  if (ask.stopped) {
    Object.assign(ask, {
      state: "answered",
      answer: "Run",
      status: "stopped",
      answeredAt: iso(now()),
    });
  } else {
    Object.assign(ask, {
      state: "answered",
      answer: "Run",
      answeredAt: iso(now()),
      exitCode: Number(EXIT.exec(ask.command ?? "")?.[1] ?? 0),
    });
  }
  everyone({ event: "ask", ask });
  // zerod's word to the task on how it ended (inbox.rs `delivery`): the conversation's line for it.
  const output = ask.output?.trim();
  const printed = output
    ? `Last of its output:\n\`\`\`\n${output}\n\`\`\``
    : "It printed nothing.";
  const note = ask.stopped
    ? `The user stopped your command ${ask.id} (\`${ask.command}\`) while it ran. ${printed}`
    : `The user ran your command ${ask.id} (\`${ask.command}\`). ${ask.exitCode ? `It FAILED with exit ${ask.exitCode}.` : "It succeeded (exit 0)."} ${printed}`;
  const s = sessions.get(askTask(ask));
  if (s) {
    change(s, {
      type: "item",
      item: user(`g-${now()}`, `<!-- from: zero -->\n${note}`, now()),
    });
  }
}

export interface Socket {
  challenge: string;
  key?: string;
  macs?: boolean;
  origin: string;
  proved: boolean;
  // Subscribed with `summaries`: the tasks it opened (`recent`) and not left, and each other's summary as last sent.
  quiet?: { opened: Set<string>; said: Map<string, string> };
  subscribed: boolean;
}

const bytes = (base64: string) =>
  Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

// zerod's check: a paired key's ECDSA P-256 signature over the challenge, bound to this use and the page's origin.
async function proves(r: Json, data: Socket) {
  if (
    r.op !== "auth" ||
    typeof r.key !== "string" ||
    typeof r.signature !== "string" ||
    !keys.has(r.key)
  ) {
    return false;
  }
  try {
    const key = await crypto.subtle.importKey(
      "raw",
      bytes(r.key),
      { name: "ECDSA", namedCurve: "P-256" },
      false,
      ["verify"]
    );
    const message = new TextEncoder().encode(
      `zero web auth v1\n${data.origin}\n${data.challenge}`
    );
    return await crypto.subtle.verify(
      { name: "ECDSA", hash: "SHA-256" },
      key,
      bytes(r.signature),
      message
    );
  } catch {
    return false;
  }
}

// A pairing as zerod's web.rs takes it: a P-256 key and the code, five tries at most.
async function pairBrowser(req: Request) {
  const { code, key, name } = (await req.json()) as {
    code: string;
    key?: string;
    name?: string;
  };
  if (key === undefined) {
    return Response.json(
      { error: "That isn't a P-256 public key." },
      { status: 400 }
    );
  }
  const valid = await crypto.subtle
    .importKey(
      "raw",
      bytes(key),
      { name: "ECDSA", namedCurve: "P-256" },
      false,
      ["verify"]
    )
    .then(
      () => true,
      () => false
    );
  if (!valid) {
    return Response.json(
      { error: "That isn't a P-256 public key." },
      { status: 400 }
    );
  }
  if (tries >= 5) {
    return Response.json(
      {
        error:
          "That code was used or has expired. Start zerod serve again for a new one.",
      },
      { status: 410 }
    );
  }
  if (String(code).replace(/[\s-]/gu, "") !== CODE) {
    tries += 1;
    return Response.json({ error: "That code isn't right." }, { status: 403 });
  }
  keys.add(key);
  pairedAt.set(key, now());
  if (name) {
    names.set(key, String(name).slice(0, 60));
  }
  told("added", names.get(key) ?? "Browser");
  return Response.json({ paired: true });
}

// The live build (src/lib/version.ts), until mockVersion names another: the built page's own file when the mock
// serves the build itself (asked on its own port); "dev" through the dev server, as a dev page calls its own.
async function version(req: Request, port: number | undefined) {
  const built = bunFile(`${import.meta.dir}/../dist/version.json`);
  const ownPort = new URL(req.url).port === String(port);
  return !liveBuild && ownPort && (await built.exists())
    ? new Response(built)
    : Response.json(
        { build: liveBuild || "dev" },
        { headers: { "cache-control": "no-store" } }
      );
}

// Asked with --async unless one says it waits, as most agents ask: an answer comes to its task as Zero's message.
for (const a of asks) {
  a.waits ??= false;
}

// Imported (lib/mock.test.ts), it serves nothing.
// The port asked for, or (MOCK_PORT 0, as the checks ask) one the system picks, said on the line below.
const served = import.meta.main
  ? serve<Socket>({
      port: Number(process.env.MOCK_PORT ?? 5198),
      hostname: "127.0.0.1",
      async fetch(req, server) {
        const path = new URL(req.url).pathname;
        // How to get a new code, as zerod answers it (web.rs `again`): never a code.
        if (path === "/pair" && req.method === "GET") {
          return Response.json({
            restart: 'echo \'{"op":"restart"}\' | nc -U ~/.zero/zerod.sock',
            code: "cat ~/.zero/code",
          });
        }
        if (path === "/pair" && req.method === "POST") {
          return pairBrowser(req);
        }
        if (path.startsWith("/api/auth/")) {
          return accountServer(req, path.slice("/api/auth".length));
        }
        if (path === "/version.json") {
          return version(req, server.port);
        }
        const challenge = Array.from(
          crypto.getRandomValues(new Uint8Array(32)),
          (b) => b.toString(16).padStart(2, "0")
        ).join("");
        // For the checks: an op as an agent or the Mac makes it (`zero spawn`, a worker put away), which zerod takes on
        // its own socket. Answered as that socket answers.
        if (path === "/now") {
          return Response.json({ now: now(), epoch });
        }
        if (path === "/op" && req.method === "POST") {
          const r: Json = await req.json();
          try {
            return Response.json({
              ok: true,
              result: await ops[textOf(r, "op")](null, r),
            });
          } catch (e) {
            return Response.json({ ok: false, error: String(e) });
          }
        }
        const origin = req.headers.get("origin") ?? "";
        if (path === "/ws" && linkDown) {
          return new Response("Zero isn't running", { status: 503 });
        }
        if (
          path === "/ws" &&
          server.upgrade(req, {
            data: { proved: false, subscribed: false, origin, challenge },
          })
        ) {
          return;
        }
        // The built UI, as zerod serves it: a file if there is one, else index.html for the app's own routes.
        const file = bunFile(`${import.meta.dir}/../dist${path}`);
        return new Response(
          path !== "/" && (await file.exists())
            ? file
            : bunFile(`${import.meta.dir}/../dist/index.html`)
        );
      },
      websocket: {
        open(ws) {
          if (damagedSecrets) {
            send(ws, { event: "damaged", error: damagedSecrets });
            ws.close();
            return;
          }
          sockets.add(ws);
          send(ws, { event: "challenge", challenge: ws.data.challenge });
        },
        close(ws) {
          sockets.delete(ws);
        },
        async message(ws, raw) {
          const r: Json = JSON.parse(String(raw));
          const op = textOf(r, "op");
          if (!ws.data.proved) {
            if (await proves(r, ws.data)) {
              ws.data.proved = true;
              ws.data.key = maybeTextOf(r, "key");
              return send(ws, { event: "authed" });
            }
            send(ws, { event: "refused", error: "This browser isn't paired." });
            return ws.close();
          }
          const reply = (result: unknown) =>
            send(ws, { id: r.id, ok: true, result });
          const refuse = (error: string) =>
            send(ws, { id: r.id, ok: false, error });
          if (silent.has(op)) {
            return;
          }
          const handle = ops[op];
          // Not zerod's refusal: a page asked for an op the mock lacks (lib/mock.test.ts should have caught it).
          if (!handle) {
            return refuse(`The mock has no ${op} (mock/server.ts)`);
          }
          if (old && newOps.includes(op)) {
            return refuse(`Unknown op ${op}`);
          }
          if (!summaries && op === "leave") {
            return refuse(`Unknown op ${op}`);
          }
          const away = awayFor(r);
          if (away) {
            return refuse(away);
          }
          // Some ops answer later (the account's, which sign): each is answered once it has.
          (slow.ms
            ? new Promise((ready) => setTimeout(ready, slow.ms))
            : Promise.resolve()
          )
            .then(() => {
              if (slow.fail.includes(op)) {
                throw new Error(`The mock refused ${op}`);
              }
              return handle(ws, r);
            })
            .then(reply, (e) =>
              refuse(e instanceof Error ? e.message : String(e))
            );
        },
      },
    })
  : null;
if (served) {
  console.log(
    `Zero's mock on http://127.0.0.1:${served.port}. Pairing code: ${CODE}`
  );
}
