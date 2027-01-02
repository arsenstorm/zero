// zerod's side, as the browser has it: one WebSocket carrying the same JSON lines as a device's connection
// (requests {id, op, ...} answered {id, ok, result | error}; events {event, ...}), and the state they build.

import { useSyncExternalStore } from "react";
import type { ActivityAnswer } from "./activity";
import { onTheirWay, staged } from "./answers";
import { browserName } from "./browser-name";
import { keepClose } from "./closes";
import type { Followed, Left, Uses } from "./details";
import { inTurn } from "./in-turn";
import type { Loop } from "./loops";
import { catalogue, type Model, type Permissions } from "./models";
import type { Mirrored } from "./network";
import { extend, type Mark, type Outline } from "./outline";
import type { PadList, PadSummary } from "./pads";
import { type Accounts, accountsOf } from "./rail";
import { shortOf } from "./relabel";
import { JOINED, RemoteSocket, relayPaired } from "./remote";
import {
  closedWords,
  FORGOTTEN,
  linkedPairings,
  nextMachine,
  type Pairing,
  pairing,
  relayLimit,
} from "./remote-link";
import type { RewindPreview, Rewound } from "./rewind";
import { type RunRule, withRunRule } from "./run-rules";
import type {
  CustomModel,
  Device,
  DeviceNotice,
  Integrations,
  LinkHints,
  MacLink,
  MacPairing,
  McpServer,
  PairLink,
  SettingsChange,
  ZeroSettings,
} from "./settings";
import { forgetShown, keepShown, keptShown } from "./shown";
import { spoken } from "./words";

const CONSOLE_WITHZERO_DEV = /^console\.withzero\.dev$/u;
const ZEROD = /^zerod-/u;

export type Provider = "codex" | "claude" | "opencode" | (string & {});
export type SessionStatus =
  | "starting"
  | "idle"
  | "working"
  | "waiting"
  | "offline"
  | "failed";

export type ItemKind =
  | {
      type: "user";
      text: string;
      images?: string[];
      sent?: string;
      delivery?: Delivery;
    }
  | { type: "agent"; text: string; finalAnswer: boolean }
  | { type: "reasoning"; text: string }
  | { type: "plan"; text: string }
  | {
      type: "command";
      command: string;
      cwd: string;
      output: string;
      exitCode?: number | null;
      durationMs?: number | null;
      description?: string;
    }
  | {
      type: "fileChange";
      changes: { path: string; kind: string; diff: string }[];
    }
  | { type: "tool"; name: string; detail: string }
  | { type: "notice"; text: string; error: boolean }
  | { type: "table"; title: string; columns: string[]; rows: string[][] };

// A message of the user's on its way to the model (model.rs Delivery), each in ms: written to the CLI; received, when
// the CLI said the model has it; lost, when the process ended first.
export interface Delivery {
  lost?: number;
  received?: number;
  written: number;
}
// The current error, by kind, and what Zero does next (model.rs Failure).
export interface Failure {
  again?: string;
  kind: "limit" | "signIn" | "network" | "model" | "other";
  message: string;
}
// The limits the CLI last reported for the task's account (model.rs Usage; Unix seconds).
export interface TaskUsage {
  limited: boolean;
  noLimits?: boolean;
  resetsAt?: number | null;
  windows: {
    name: string;
    used: number;
    resetsAt?: number | null;
    readAt?: number;
    model?: string;
  }[];
}

export interface Item {
  at?: number | null;
  id: string;
  kind: ItemKind;
  status: "running" | "done" | "failed" | "declined";
  turn?: string | null;
}

export interface Conversation {
  // The model Claude Code consults mid-turn (`--advisor`); none, no advisor.
  advisor?: string | null;
  approvals: Approval[];
  attributes?: Record<string, string>;
  branch?: string | null;
  cwd: string;
  // Another Mac's task: that Mac's key; its pictures and uploads are made there (lib/network.ts).
  device?: string | null;
  effort?: string | null;
  failure?: Failure | null;
  id: string;
  // The issues it drives, a row each, as its agent keeps them (`zero issue`).
  issues?: Issue[];
  items: Item[];
  label?: string | null;
  // What it runs as: its model and effort (the agent's own default when none), what it may do without asking.
  model?: string | null;
  permissions?: Permissions;
  place?: string | null;
  provider: Provider;
  seq: number;
  // The account its agent runs as (a sign-in's id); none, the agent's default.
  signin?: string | null;
  stalled?: string | null;
  status: SessionStatus;
  // This page's own mark of a change streamed in (a new number each, from `stepped`); none on what a read put in
  // place (a snapshot, a reread, a page). Only what streams in is read out (lib/playback); a read shows at once.
  step?: number;
  stuck?: string | null;
  // While it's open in the terminal on zerod's machine (model.rs Opened): the CLI's process there.
  terminal?: { id: string; mark: number } | null;
  // Its agent's own id for the conversation, once there is one: what continuing in the terminal resumes.
  thread?: string | null;
  // Its ticket, where it runs by name, the branch its folder was on at start, what its agent says of it (`zero attr`).
  ticket?: string | null;
  title?: string | null;
  // Its account's limits, the current error, why it looks stuck and the running command that has it so (its item).
  usage?: TaskUsage | null;
  workspace?: string | null;
}

// One issue a lead drives (model.rs Issue): who has it, where it stands in the lead's words, since when (ms).
export type IssueState =
  | "you"
  | "over"
  | "working"
  | "waiting"
  | "parked"
  | "done";
export interface Issue {
  // The lead's own columns (`--field "Merge risk=Medium"`).
  fields?: { name: string; value: string }[];
  // The states it went through, oldest first.
  history?: { state: IssueState; text: string; at: number }[];
  needs?: string | null;
  pr?: string | null;
  since: number;
  state: IssueState;
  text: string;
  ticket: string;
}

// A provider's request to run something, in the conversation: answered with one of its choices (`decide`).
export interface Approval {
  changes: { path: string; kind: string; diff: string }[];
  choices: {
    id: string;
    label: string;
    kind: "allow" | "allowSession" | "allowAlways" | "deny" | "stop";
  }[];
  command?: string | null;
  cwd?: string | null;
  id: string;
  kind: "command" | "fileChange" | "tool";
  reason?: string | null;
  title: string;
}

export type BoardState =
  | "needsYou"
  | "trouble"
  | "blocked"
  | "working"
  | "inTerminal"
  | "handed"
  | "answered"
  | "waiting"
  | "paused"
  | "read"
  | "done"
  | "idle"
  | "offline";

// Where a picture is read: the task whose words name it, and the machine it runs on (none: this one).
export interface PictureSource {
  device?: string | null;
  session?: string;
}

export interface BoardRow {
  asks: Waiting[];
  at?: number | null;
  // Another Mac's row: that Mac's key (federation.rs).
  device?: string | null;
  held?: boolean;
  // The issues it drives, those on the user first (`zero issue`).
  issues?: Issue[];
  needs?: string | null;
  // Picked while a turn ran, for the turns after it (model.rs Next).
  next?: {
    provider?: Provider;
    model?: string;
    effort?: string;
    advisor?: string;
    permissions?: Permissions;
  };
  // Where the agent is (its latest note, else its last answer's first line), what it handed the user, and why the
  // lead itself is in trouble.
  now?: string | null;
  // Whether its agent runs; and how many workers it has.
  online?: boolean;
  own?: BoardState | null;
  path?: string | null;
  // Where it runs by name and on disk, and when it next wakes itself (`zero schedule`, seconds).
  place?: string;
  provider?: Provider;
  // The user's messages waiting for after its turn, in order; `held`, since the user stopped it, until they say.
  queued?: Queued[];
  // Its last turn was Zero's (an event, a worker's report): a reply to it is shown, not announced.
  quiet?: boolean;
  session: string;
  state: BoardState;
  task: string;
  // Each of its workers (theirs too) as it is itself.
  team?: Member[];
  trouble?: string | null;
  wakes?: number | null;
  workers?: number;
  workspace?: string;
}

// A worker on its lead's row (board.rs Member): its own state, where it is and what it needs.
export interface Member {
  asks?: Waiting[];
  held?: boolean;
  needs?: string | null;
  next?: BoardRow["next"];
  now?: string | null;
  place?: string;
  queued?: Queued[];
  session: string;
  state: BoardState;
}
// A message of the user's queued for after the current turn (model.rs Queued): sent on, its item keeps the id.
export interface Queued {
  id: string;
  images?: string[];
  text: string;
}
// An open ask on a row: a run named by its command.
export interface Waiting {
  command?: string | null;
  id: string;
  kind?: string;
  title: string;
}

// A task as `list` gives it, without its items: `parent` is its lead, for a worker.
// Another Mac's (`macs: true`) also carries its `device`, and away, `status` "offline" and `since` (lib/network.ts).
export type Summary = {
  id: string;
  provider: Provider;
  cwd: string;
  label?: string | null;
  title?: string | null;
  parent?: string | null;
  workspace?: string | null;
  // Its ticket and what its agent says of it (`zero attr`): a lead's issue strip finds a worker and its PR by them.
  ticket?: string | null;
  attributes?: Record<string, string>;
  // Its address's code: its machine's character and its own code, as zerod gave them once (urls.rs; lib/task-path.ts).
  short?: string | null;
} & Mirrored;

export type AskState =
  | "waiting"
  | "pending"
  | "running"
  | "answered"
  | "declined"
  | "expired";
// A Linear workflow state as Linear has it: `type` backlog, unstarted, started, completed, canceled or triage; `color`
// its hex.
export interface LinearState {
  color: string;
  name: string;
  type: string;
}
export interface LinearWrite {
  // What zerod names beyond a comment and a move (absent: those): a field change, a reply, a comment edit, a link, a
  // new issue.
  action?: "update" | "reply" | "edit" | "link" | "create" | null;
  comment?: string | null;
  // Each field it changes, in words, its ids named by zerod: null for none.
  fields?: { name: string; from: string | null; to: string | null }[] | null;
  // None for a new issue (action "create").
  issue: { id: string; title: string; url: string } | null;
  state?: { from: LinearState; to: LinearState } | null;
}

export interface Ask {
  // The words in its task's conversation it's about (about.rs): the agent's just before it, or a heading it named.
  about?: { item: string; title: string } | null;
  // `ref`: the Zero task that asked, when one did.
  agent: {
    name: string;
    label?: string;
    session?: string | null;
    ref?: string | null;
    // Asked about a ticket (`zero ask --ticket`): a lead's issue strip shows it on that issue.
    ticket?: string | null;
  };
  answer?: string | null;
  // When the user answered it (ISO 8601, to the second), on an answered one.
  answeredAt?: string | null;
  // A run Zero ran without a card: by the user's rule or Zero's reviewer; its answer says which ("Ran by your rule …").
  approvedBy?: "rule" | "reviewer" | null;
  // A running run's sudo waiting for the user's password: zerod's words over a password field (runPassword).
  askpass?: string | null;
  body: string;
  choice?: number | null;
  // What a `run` ask runs, or the command (or files) a `permission` ask's approval would; a run's output as it comes.
  command?: string | null;
  consequences?: (string | null)[] | null;
  createdAt?: string;
  // Another Mac's ask: that Mac's key (lib/network.ts).
  device?: string | null;
  // A run's end: its exit code, and `status` "lost" when Zero lost track of it (as across a restart).
  exitCode?: number | null;
  // When it closes unanswered (ISO 8601).
  expiresAt?: string;
  id: string;
  kind: string;
  // A Linear write's approval in words (server/integrations.rs): its issue, the comment it posts, the state it moves
  // it from and to. Absent on other asks, and on a call Zero can't say in words.
  linear?: LinearWrite | null;
  // An MCP server its agent proposes (`zero mcp add`), its env and header names without their values.
  mcp?: { name: string } | null;
  options: string[];
  output?: string;
  // Set on the inbox's copy of an approval or a provider question: the id of the original in its conversation.
  request?: string | null;
  // A run's card: why Zero didn't run it without one (the user's rule, or what its reviewer said).
  review?: string | null;
  state: AskState;
  status?: string | null;
  // A run's terms, in zerod's own words: where it runs and where its output goes.
  terms?: string | null;
  title: string;
  // False when the agent asked with --async: its answer comes to it as Zero's message, a line in its conversation.
  waits?: boolean | null;
  why?: string | null;
}

// An archived task (archive.rs): when it went, its workers that went with it, its lead for a worker archived on its
// own, and what it last heard while archived.
export interface Archived {
  at: number;
  // A linked machine's task archived while that machine is away: zerod keeps the archive and sends it once it's back.
  device?: string;
  deviceName?: string;
  held?: boolean;
  id: string;
  parent?: string | null;
  quiet?: string | null;
  quietAt?: number | null;
  task: string;
  workers: number;
  workspace?: string | null;
}

// A workspace (workspaces.rs): its glyph a Nucleo icon's name or an emoji, its colour a name ("teal") or "" for none.
// `plainAnswers`: its tasks' agents follow the answer rules; unset, as Settings say. "zero" is always there.
export interface Workspace {
  color?: string;
  glyph?: string;
  id: string;
  name: string;
  plainAnswers?: boolean;
  // Its leads as the user dragged them, top to bottom, and each lead's workers among them (arrangeTasks); absent while
  // never arranged.
  tasks?: string[];
}

// A message sent from here, shown at once until the conversation has zerod's copy (it keeps our id as `sent`).
// `images`: its attachments' paths; an image's preview (its object URL) is drawn from `seen` until zerod's copy comes.
export interface Sending {
  at: number;
  id: string;
  images: string[];
  session: string;
  text: string;
}

export type Status = "pairing" | "connecting" | "ready" | "offline";

interface State {
  // The agents' accounts (never their values), each agent's default, each account's usage, the models its provider
  // refused it and when a turn last ended on it; once asked for, then again on each `signins` event.
  accounts?: Accounts;
  // Why zerod refused an answer, by ask or approval id: its card went at once and came back, so it says why there.
  answerRefused?: Record<string, string>;
  // Asks answered here whose answer comes to the agent as Zero's message: its line drawn from the click until that
  // message is in the conversation (lib/answers.ts).
  answers: string[];
  // Archived tasks, once the archived page asks.
  archived?: Archived[];
  asks: Ask[];
  // The machine the page was on until its link went and another linked one took over (failover): its Mac id and name.
  awayFrom?: { mac: string; name?: string };
  // A link that was in dropped less than WAIT.blip ago: nothing said of it yet (linkWord, linkLost).
  blip?: boolean;
  // `browsers` events counted: zerod's word that its browsers changed (one comes or goes, a task drives one, a tab is
  // taken over). A list of them reads itself again on each; unset, this zerod has sent none (lib/browsers.ts).
  browsersSeen?: number;
  // Why the relay link last ended, in the socket's words (its close code and the relay's reason): the lost line's tip.
  closed?: string | null;
  conversations: Record<string, Conversation>;
  // zerod can't read its saved secrets (the local /ws's only frame, then a close): its words in Can't reach's place,
  // tried again every DAMAGED_RETRY until it's fixed and restarted.
  damaged?: string | null;
  // The devices paired or removed lately (`device` events), the newest last.
  deviceNotices?: DeviceNotice[];
  // The browsers and phones paired with zerod (again on each `devices` event), once Settings › Devices asks.
  devices?: Device[];
  earlier: Record<string, number>;
  // A refusal whose control went with the guess (an archived task's menu, the page Save for later left): the Rail says it.
  failure?: string | null;
  followingSeen?: number;
  follows?: Record<string, Followed[]>;
  // The Mac id of a machine that forgot this browser while another kept one took over (remote-link.ts forgotten): its
  // row on the account page says so, with Join.
  forgot?: string;
  integrations?: Integrations;
  // Later's items, once asked for: newest first, open before done, no artifacts.
  later?: LaterItem[];
  left?: Record<string, Left>;
  // The relay refusing this Mac's link for the day, in its words: said in place of Can't reach, no try until `until`.
  limited?: { text: string; until: number } | null;
  linkHints?: LinkHints;
  // Loops, every workspace's (a name is one across them), once the page asks; again on each `loops` event, which
  // `loopsSeen` counts so an open loop reads itself again.
  loops?: Loop[];
  loopsSeen?: number;
  // The name of the machine this page is linked to (hello's `name`, as other machines see it). An older zerod: none.
  machine?: string;
  // Pairings with another Mac waiting on this page's user (`tunnel`), read while Settings › Devices shows.
  macPairings?: MacPairing[];
  // Each other Mac's workspaces as it said them (`workspaces` made there), by its key: its tasks' groups.
  macSpaces?: Record<string, Workspace[]>;
  mcpServers?: McpServer[];
  // Each agent's models, once asked for.
  models: Partial<Record<Provider, Model[]>>;
  // Items after the window held (a far jump, or the newest let go while reading up): above 0, the page doesn't hold
  // the conversation's end.
  newer: Record<string, number>;
  // The short of the machine the page is on, its task ids relative to it (__root's useMoved, lib/relabel.ts).
  on?: string;
  // Whether zerod is on a relay (hello's `relay`), so Add device can work; unknown from a zerod that doesn't say.
  onRelay?: boolean;
  // Scratchpads' list and folders, once the page asks (again on each `pads` event); `padsSeen` counts those events, so an
  // open pad reads itself again.
  pads?: PadList;
  padsSeen?: number;
  padTrash?: PadSummary[];
  // New task's project folders, once asked for.
  projects?: Project[];
  // Queued from here, shown until the board has them; and those being steered in, out of the queue from the click.
  queuing: (Queued & { session: string })[];
  // Runs picked here: their card stays, a small terminal, until the user puts it away.
  ran: string[];
  // Why the last pair link wasn't taken, for the console's pairing page.
  refused?: string;
  // Reached through a relay, not zerod's loopback bridge: a key typed here isn't sent (PROTOCOL.md).
  relayed?: boolean;
  rows: BoardRow[];
  // hello's `events`: what this zerod sends that an older one didn't (server.rs EVENTS); unset from one before them.
  said?: string[];
  // How zerod holds a task below Full access (hello, 7ba732ca): "none" on a machine with no sandbox, where only Full
  // access starts; "seatbelt" or "off" otherwise. An older zerod leaves it out.
  sandbox?: string;
  sending: Sending[];
  // Settings' pages, once asked for: zerod's settings, its MCP servers (again on each `mcp` event), its connections.
  settings?: ZeroSettings;
  status: Status;
  steering: string[];
  tasks: Summary[];
  // Terminals open on this Mac from a device elsewhere (lib/terminal.ts), and the Allows waiting for a second party
  // to approve them: whose, and since when. Unset before read.
  terminals?: OpenTerminal[];
  terminalsWaiting?: OpenTerminal[];
  // Tries since the link went (offline): past a few, the page says it can't reach zerod, with a Retry.
  tries?: number;
  // What each task's processes use and what each left running (uses.rs, left.rs), as zerod pushes them; `followingSeen`
  // counts `following` events, so a list of follows reads itself again. `follows`: each task's, as last read, so its
  // details pane opened again draws its Links at once.
  uses?: Record<string, Uses>;
  // The workspace shown (the rail's pick, the Mac's `currentWorkspace`), kept in this browser.
  workspace: string;
  workspaces: Workspace[];
}

// Something saved for later (later.rs Item): a note, or a task saved whole (`resume`, its session). Times in seconds.
export interface LaterItem {
  artifact?: string;
  created: number;
  done: boolean;
  files: string[];
  from?: string | null;
  id: string;
  link: string;
  links: string[];
  note: string;
  resume?: string;
  suggested: boolean;
  task?: string | null;
}

export interface Project {
  name: string;
  path: string;
}
// An account an agent can run as (signins.rs SignIn); `pending` while it's still signing in.
export interface SignIn {
  cli: Provider;
  /** When a login signs out for good (Unix seconds), null when zerod doesn't know. An older zerod leaves it out. */
  endsAt?: number | null;
  id: string;
  kind: string;
  label: string;
  pending?: boolean;
  plan?: string;
  variable?: string;
}

// This browser's key, made at pairing and kept in IndexedDB: WebCrypto ECDSA P-256, its private half not
// extractable, so no script on the page (or anything that reads the profile's storage as data) can send it elsewhere.
// Every connection signs zerod's fresh challenge with it (web/PROTOCOL.md).
interface Key {
  privateKey: CryptoKey;
  publicKey: string;
}

const keys = {
  open(): Promise<IDBDatabase> {
    return new Promise((resolve, reject) => {
      const request = indexedDB.open("zero", 1);
      request.onupgradeneeded = () => request.result.createObjectStore("keys");
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  },
  async run<T>(
    mode: IDBTransactionMode,
    act: (store: IDBObjectStore) => IDBRequest
  ): Promise<T> {
    const db = await this.open();
    return new Promise<T>((resolve, reject) => {
      const request = act(db.transaction("keys", mode).objectStore("keys"));
      request.onsuccess = () => resolve(request.result as T);
      request.onerror = () => reject(request.error);
    }).finally(() => db.close());
  },
  get: () =>
    keys
      .run<Key | undefined>("readonly", (store) => store.get("browser"))
      .catch(() => undefined),
  put: (key: Key) =>
    keys.run<void>("readwrite", (store) => store.put(key, "browser")),
  remove: () =>
    keys
      .run<void>("readwrite", (store) => store.delete("browser"))
      .catch(() => undefined),
};

// In slices: spreading a whole file's bytes into one call overflows the stack.
const base64 = (buffer: ArrayBuffer) => {
  const bytes = new Uint8Array(buffer);
  let text = "";
  for (let at = 0; at < bytes.length; at += 0x80_00) {
    text += String.fromCharCode(...bytes.subarray(at, at + 0x80_00));
  }
  return btoa(text);
};

async function newKey(): Promise<Key> {
  const pair = await crypto.subtle.generateKey(
    { name: "ECDSA", namedCurve: "P-256" },
    false,
    ["sign"]
  );
  return {
    privateKey: pair.privateKey,
    publicKey: base64(await crypto.subtle.exportKey("raw", pair.publicKey)),
  };
}

// The challenge, bound to this use and this page's origin, as zerod checks it. Under `make web-live` the dev server
// stands in for zerod's page and presents its origin (vite.config.ts): in a dev build only, that one is signed.
async function sign(key: Key, challenge: string) {
  const origin =
    (import.meta.env.DEV && import.meta.env.VITE_ZERO_ORIGIN) ||
    location.origin;
  const message = new TextEncoder().encode(
    `zero web auth v1\n${origin}\n${challenge}`
  );
  return base64(
    await crypto.subtle.sign(
      { name: "ECDSA", hash: "SHA-256" },
      key.privateKey,
      message
    )
  );
}

const states: Record<BoardState, string> = {
  needsYou: "Needs you",
  trouble: "In trouble",
  blocked: "Blocked",
  working: "Working",
  handed: "Over to you",
  answered: "Replied",
  read: "Replied",
  waiting: "Waiting",
  done: "Done",
  paused: "Paused",
  inTerminal: "In Terminal",
  idle: "Idle",
  offline: "Offline",
};
export const stateTitle = (state: BoardState) => states[state] ?? state;

interface Guess {
  answered: boolean;
  change: (state: State) => Partial<State>;
  keys: string[];
}
// An op's guess from the fields its callers send it.
type Guesser<F> = (f: F) => ((state: State) => Partial<State>) | undefined;
interface Session {
  session: string;
}
interface Answer {
  ask: string;
  option?: number;
  text?: string;
}
// The pad tools and Later tools guessed, with the args the page sends them (pads.rs, later.rs).
interface PadMade {
  folder?: string;
  id: string;
  title?: string;
  workspace?: string;
}
type PadCall =
  | { tool: "create"; args: PadMade }
  | { tool: "rename"; args: { pad: string; title: string } }
  | { tool: "move"; args: { pad: string; folder: string } }
  | { tool: "place"; args: { pad: string; workspace: string } }
  | { tool: "delete" | "restore"; args: { pad: string } };
type LaterCall =
  | { tool: "save"; args: { id?: string; note: string } }
  | { tool: "edit"; args: { item: string; done?: boolean; keep?: boolean } }
  | { tool: "delete"; args: { item: string } };
// A task started (Zero.start): its pickers' picks, and the id made here when there is one.
interface Starting {
  advisor?: string;
  cwd?: string;
  effort?: string;
  images?: string[];
  model?: string;
  newSession?: string;
  permissions: Permissions;
  prompt: string;
  provider: Provider;
  signin?: string;
  workspace?: string;
}

// A task's own state, on its row and as a worker on its lead's; a lead's shown state stays raised while a worker needs
// the user (board.rs `state` against `own`).
const owning = (
  state: State,
  ids: string[],
  own: BoardState
): Partial<State> => ({
  rows: state.rows.map((r) => {
    const team = r.team?.map((m) =>
      ids.includes(m.session) ? { ...m, state: own } : m
    );
    const raised =
      own !== "paused" && team?.some((m) => m.state === "needsYou");
    if (ids.includes(r.session)) {
      return { ...r, own, state: raised ? "needsYou" : own, team };
    }
    return team ? { ...r, team } : r;
  }),
});
// Why the user's status wouldn't show on a task now, or null when it shows at once. board.rs takes the user's word (a
// confirmed note) over everything but a pause and an open ask, and leaves a running turn Working on Done.
export function markWaits(
  rows: BoardRow[],
  id: string,
  mark: BoardState
): string | null {
  const row = rows.find((r) => r.session === id);
  const member = row
    ? undefined
    : rows.flatMap((r) => r.team ?? []).find((m) => m.session === id);
  const own = row ? (row.own ?? row.state) : member?.state;
  if (own === "paused") {
    return "Resume it first";
  }
  if (
    (own === "needsYou" || own === "trouble") &&
    (row ? row.asks : (member?.asks ?? [])).length
  ) {
    return "Answer what it asks first";
  }
  if (mark === "done" && own === "working") {
    return "Not while it works: stop it first";
  }
  return null;
}
const marked = (state: State, id: string, mark: BoardState): Partial<State> =>
  markWaits(state.rows, id, mark) ? {} : owning(state, [id], mark);
// What zerod shows a task as once going again is its own to work out: guessed idle, kept only until its row comes.
// Guesses zerod's answer doesn't settle: a pick's card and row hold until the board moves on; a stop's ack can come
// before its turn ends.
const rough = new Set([
  "unpause",
  "choose",
  "answerAsk",
  "reply",
  "decide",
  "interrupt",
]);
// A task gone from the board and the list (archived, saved for later), with its workers.
const without = (state: State, id: string): Partial<State> => {
  const gone = new Set([id]);
  for (const t of state.tasks) {
    if (t.parent && gone.has(t.parent)) {
      gone.add(t.id);
    }
  }
  return {
    rows: state.rows.filter((r) => !gone.has(r.session)),
    tasks: state.tasks.filter((t) => !gone.has(t.id)),
  };
};
/** The wait before the next try at a link gone: quickly at first (a restart, a dropped socket), then up to a minute,
 *  never every few seconds for good. */
// How long the link may take to come in (`link`: this browser's key read, then the socket proved), and load() once it
// is (`load`: past it, it runs once more, then the link counts as lost).
/** A task open here archived meanwhile (on the Mac, in another tab): its conversation and its row both gone. A
 *  conversation alone gone is the page's memory letting a kept copy go (`lately`), and is read again. */
export const archivedWhileOpen = (s: {
  id: string;
  listed: boolean;
  loaded: string | null;
  present: boolean;
  ready: boolean;
}) => s.ready && !s.present && !s.listed && s.loaded === s.id;
// The page's own words for a link that failed under a read, not zerod's about what was asked.
const LINK_FAILED =
  /^(?:Not connected to Zero|Zero closed the connection|Zero didn't answer)$/u;
export const linkFailed = (why: string) => LINK_FAILED.test(why);
/** A conversation's read with no answer in WAIT.answer: it fails alone (its page offers Try again). */
export const UNANSWERED = "Zero didn't answer";
// `answer`: a conversation's read (zerod answers it in a tenth of a second): past it, that read fails, and the link is
// asked whether it's there with a `hello` (`hello`: past it, the link counts as stuck). `away`: hidden this long, the
// page asks it too on its return. `blip`: a drop of a link that was in says nothing this long (a restart is back in 1-4 s).
export const WAIT = {
  link: 20_000,
  load: 15_000,
  answer: 15_000,
  hello: 5000,
  away: 10_000,
  // A drop says nothing this long: an install's restart is back 0-4 s after zerod listens.
  blip: 5000,
  // An upload's part with no answer this long is sent again (four in flight on a slow phone link take a while), and a
  // link away this long fails the upload, for its Retry.
  part: 45_000,
  back: 120_000,
};
/** The machine out of reach a while (past a blip's few tries): said where the page is, its composer off in place. */
export const linkLost = (
  s: Pick<State, "status" | "tries" | "limited" | "damaged" | "blip">
) =>
  s.status !== "ready" &&
  !s.blip &&
  ((s.tries ?? 0) >= 4 || !!s.limited || !!s.damaged);
/** What the lost line says in Can't reach's place: the relay's limit or zerod's damaged secrets, in their words. */
export const lostWords = (s: Pick<State, "limited" | "damaged">) =>
  s.limited?.text ?? s.damaged ?? undefined;
/** The lost line's tip: its words, else why the link last ended, else plain. */
export const lostTip = (s: Pick<State, "limited" | "damaged" | "closed">) =>
  lostWords(s) ??
  (s.closed
    ? `Can't reach your machine. ${s.closed}`
    : "Can't reach your machine");
// Every linked Mac zerod lists, kept as a pairing by this browser's key: the page's way in when this one is away.
async function keepLinked(devices: Device[]) {
  const using = await pairing.get();
  if (using && !using.code) {
    await pairing
      .keepOthers(linkedPairings(devices, using))
      .catch(() => undefined);
  }
}

/** On another linked machine since the page's own went away: which it is on, while that one is still away. */
export const onAnotherLine = ({
  status,
  machine,
  awayFrom,
  devices,
}: Pick<State, "status" | "machine" | "awayFrom" | "devices">) => {
  const back =
    devices?.find((d) => d.kind === "mac" && d.mac === awayFrom?.mac)?.state ===
    "online";
  return status === "ready" && awayFrom && !back
    ? `On ${machine ?? "another machine"} · ${awayFrom.name ?? "your other machine"} is away`
    : null;
};
/** The same, short enough for the sidebar's line beside the workspace's name; lostWords whole on hover. */
export const lostLine = (s: Pick<State, "limited" | "damaged">) =>
  s.limited?.text ?? (s.damaged ? "Secrets unreadable" : undefined);
const DAMAGED_RETRY = 30_000;
/** The link not in yet, short: a reload's kept list (lib/shown.ts) draws while "connecting", so the page says so. Not
 * in a drop's first moments (`blip`): a restart is back before it would be read. */
export const linkWord = ({ status, blip }: Pick<State, "status" | "blip">) => {
  if (blip) {
    return null;
  }
  if (status === "connecting") {
    return "Connecting…";
  }
  return status === "offline" ? "Reconnecting…" : null;
};
// Lost on a console through a relay, or refused by it (the pairing forgotten, or one its link can't see): joining again
// may be the way back. The user picks it, and a join replaces the pairing only once it is in.
export const joinAgain = (
  s: Pick<State, "status" | "tries" | "relayed" | "refused" | "limited">
) =>
  linkLost(s) &&
  !s.limited &&
  (!!s.relayed || !!s.refused) &&
  CONSOLE_WITHZERO_DEV.test(location.hostname);
// Reads the page's parts ask for as they mount, one in flight each (C-1: `signIns` three times on one load).
const shared = new Set(["signIns", "settings", "projectFolders"]);
// Ops that change nothing: sent, they leave the shared reads in flight to join. Any other forgets them.
const quiet = new Set([
  ...shared,
  "hello",
  "subscribe",
  "list",
  "workspaces",
  "board",
  "inbox",
  "recent",
  "leave",
  "items",
  "outline",
  "image",
  "branchNow",
  "browsers",
  "openTargets",
  "mcpServers",
  "following",
  "later",
  "loops",
  "devices",
  "memory",
  "machineLimits",
  "seen",
  "storage",
  "worktrees",
  "browserSettings",
  "extensionZip",
  "servers",
  "serverLogs",
]);

// A try in a drop's first moments: every half second until the blip is over.
const BLIP_TRY = 500;
// On zerod's own page a try costs nothing, so at most 5 s apart (C-7); through the relay, up to a minute.
export const backoff = (tries: number, relayed = true) =>
  Math.min(relayed ? 60_000 : 5000, 500 * 2 ** tries);

// What each op is known to change, shown before zerod answers (zero.guess). What the page makes (a task, a pad, a Later
// item, a workspace, a loop) is drawn when the page gives its id; without one, its place is zerod's to give.
const guessed: Record<string, Guesser<never>> = {
  label: (f: { session: string; label: string }) => (state) =>
    named(state, f.session, f.label),
  setStatus: (f: { session: string; state: BoardState }) => (state) =>
    marked(state, f.session, f.state),
  pause: (f: { sessions: string[] }) => (state) =>
    owning(state, f.sessions, "paused"),
  // What it shows once going again is zerod's to say: idle until its row comes.
  unpause: (f: { sessions: string[] }) => (state) =>
    owning(state, f.sessions, "idle"),
  seen: (f: { session: string }) => (state) => ({
    rows: state.rows.map((r) =>
      r.session === f.session && r.own === "answered"
        ? {
            ...r,
            own: "read",
            state: r.state === "answered" ? "read" : r.state,
          }
        : r
    ),
  }),
  setParent:
    (f: { session: string; args?: { parent?: string | null } }) => (state) => {
      const parent: string | null = f.args?.parent ?? null;
      const row = state.rows.find((r) => r.session === f.session);
      const tasks = state.tasks.map((t) =>
        t.id === f.session ? { ...t, parent } : t
      );
      // Under a lead: off the board, onto the lead's team. Its own row when detached is zerod's to make.
      if (!(parent && row)) {
        return { tasks };
      }
      const member: Member = {
        session: row.session,
        state: row.own ?? row.state,
        now: row.now,
        needs: row.needs,
        asks: row.asks,
      };
      return {
        tasks,
        rows: state.rows
          .filter((r) => r !== row)
          .map((r) =>
            r.session === parent
              ? { ...r, team: [...(r.team ?? []), member] }
              : r
          ),
      };
    },
  archive: (f: Session) => (state) => without(state, f.session),
  // Later's done and delete; its list is read again on zerod's `later` event.
  // An answer: its card goes (pending while it can be taken back; a run kept shows as running).
  choose: (f: Answer) => (state) =>
    answered(state, f.ask, undefined, (a) => staged(a, f.option ?? 0)),
  answerAsk: (f: Answer) => (state) =>
    answered(state, f.ask, undefined, (a) =>
      staged(a, f.option ?? 0, f.text ?? "")
    ),
  reply: (f: Answer) => (state) =>
    answered(state, f.ask, undefined, (a) => staged(a, null, f.text)),
  decide: (f: { approval: string }) => (state) =>
    answered(state, undefined, f.approval),
  // A finished ask off the Inbox (zerod's `removed` event follows).
  dismiss: (f: Answer) => (state) => ({
    asks: state.asks.filter((a) => a.id !== f.ask),
  }),
  // Stopped: its turn ends (zerod's status follows).
  interrupt: (f: Session) => (state) =>
    state.conversations[f.session]
      ? {
          conversations: {
            ...state.conversations,
            [f.session]: { ...state.conversations[f.session], status: "idle" },
          },
        }
      : {},
  // What it runs as: now between turns, kept for the next one (the board's `next`) while one runs.
  switch:
    (f: {
      session: string;
      provider: Provider;
      model: string | null;
      effort: string | null;
    }) =>
    (state) =>
      runAs(
        state,
        f.session,
        f.model || f.provider !== state.conversations[f.session]?.provider
          ? { provider: f.provider, model: f.model, effort: f.effort }
          : { effort: f.effort }
      ),
  setAdvisor: (f: { session: string; advisor: string | null }) => (state) =>
    runAs(state, f.session, { advisor: f.advisor }),
  setPermissions:
    (f: { session: string; permissions: Permissions }) => (state) =>
      runAs(state, f.session, { permissions: f.permissions }),
  switchAccount: (f: { session: string; signin: string | null }) => (state) =>
    state.conversations[f.session]
      ? {
          conversations: {
            ...state.conversations,
            [f.session]: {
              ...state.conversations[f.session],
              signin: f.signin,
            },
          },
        }
      : {},
  // A queued message taken off, or the held queue let go.
  unqueue: (f: { session: string; item: string }) => (state) => ({
    queuing: state.queuing.filter((q) => q.id !== f.item),
    rows: state.rows.map((r) => ({
      ...r,
      ...(r.session === f.session &&
        r.queued && { queued: r.queued.filter((q) => q.id !== f.item) }),
      ...(r.team?.some((m) => m.session === f.session) && {
        team: r.team.map((m) =>
          m.session === f.session && m.queued
            ? { ...m, queued: m.queued.filter((q) => q.id !== f.item) }
            : m
        ),
      }),
    })),
  }),
  release: (f: Session) => (state) => ({
    rows: state.rows.map((r) => {
      if (r.session === f.session) {
        return { ...r, held: false };
      }
      if (!r.team?.some((m) => m.session === f.session)) {
        return r;
      }
      return {
        ...r,
        team: r.team.map((m) =>
          m.session === f.session ? { ...m, held: false } : m
        ),
      };
    }),
  }),
  // Its follows and what it left running, off the lists.
  unfollow: (f: { session: string; topics: string[] }) => (state) =>
    state.follows?.[f.session]
      ? {
          follows: {
            ...state.follows,
            [f.session]: state.follows[f.session].filter(
              (x) => !f.topics.includes(x.topic)
            ),
          },
        }
      : {},
  stopLeft:
    (f: { session: string; args?: { things?: string[] } }) => (state) => {
      const left = state.left?.[f.session];
      if (!left) {
        return {};
      }
      const stopped = f.args?.things;
      const things = stopped
        ? left.things.filter((t) => !stopped.includes(t.id))
        : [];
      return { left: { ...state.left, [f.session]: { ...left, things } } };
    },
  saveMcpServer: (f: { server: McpServer }) => (state) => ({
    mcpServers: state.mcpServers?.map((m) =>
      m.id === f.server.id ? { ...m, ...f.server } : m
    ),
  }),
  deleteMcpServer: (f: { server: string }) => (state) => ({
    mcpServers: state.mcpServers?.filter((m) => m.id !== f.server),
  }),
  deleteWorkspace: (f: { workspace: string }) => (state) => ({
    workspaces: state.workspaces.filter((w) => w.id !== f.workspace),
  }),
  deleteSignIn: (f: { signin: string }) => (state) =>
    state.accounts
      ? {
          accounts: {
            ...state.accounts,
            signins: state.accounts.signins.filter((s) => s.id !== f.signin),
          },
        }
      : {},
  // Settings' names and order: workspaces, accounts, devices; each list is read again on zerod's event.
  saveWorkspace: (f: { new?: boolean; workspace: Workspace }) => {
    if (f.new) {
      return (state) =>
        state.workspaces.some((w) => w.id === f.workspace.id)
          ? {}
          : { workspaces: [...state.workspaces, f.workspace] };
    }
    if (!f.workspace.id) {
      return;
    }
    return (state) => ({
      workspaces: state.workspaces.map((w) =>
        w.id === f.workspace.id ? { ...w, ...f.workspace } : w
      ),
    });
  },
  start: (f: Starting) => {
    const id = f.newSession;
    return id ? (state) => starting(state, f, id) : undefined;
  },
  arrangeTasks: (f: { sessions: string[]; workspace: string }) => (state) => ({
    workspaces: state.workspaces.map((w) =>
      w.id === f.workspace
        ? { ...w, tasks: f.sessions.length ? f.sessions : undefined }
        : w
    ),
  }),
  reorderWorkspaces: (f: { order: string[] }) => (state) => ({
    workspaces: [...state.workspaces].sort(
      (a, b) =>
        (f.order.indexOf(a.id) + 1 || Number.POSITIVE_INFINITY) -
        (f.order.indexOf(b.id) + 1 || Number.POSITIVE_INFINITY)
    ),
  }),
  signInAtLimit: (f: { signin: { id: string; use: boolean } }) => (state) =>
    state.accounts?.atLimit
      ? {
          accounts: {
            ...state.accounts,
            atLimit: { ...state.accounts.atLimit, [f.signin.id]: f.signin.use },
          },
        }
      : {},
  renameSignIn: (f: { signin: { id: string; label: string } }) => (state) =>
    state.accounts
      ? {
          accounts: {
            ...state.accounts,
            signins: state.accounts.signins.map((s) =>
              s.id === f.signin.id ? { ...s, label: f.signin.label } : s
            ),
          },
        }
      : {},
  defaultSignIn: (f: { signin: { cli: string; id: string } }) => (state) =>
    state.accounts
      ? {
          accounts: {
            ...state.accounts,
            defaults: {
              ...state.accounts.defaults,
              [f.signin.cli]: f.signin.id,
            },
          },
        }
      : {},
  removeDevice: (f: { key: string }) => (state) => ({
    devices: state.devices?.filter((d) => d.key !== f.key),
  }),
  padPurge: (f: { args: { pad: string } }) => (state) => ({
    padTrash: state.padTrash?.filter((p) => p.id !== f.args.pad),
  }),
  renameDevice: (f: { key: string; name: string }) => (state) => ({
    devices: state.devices?.map((d) =>
      d.key === f.key ? { ...d, name: f.name } : d
    ),
  }),
  deviceSsh: (f: { key: string; name: string }) => (state) => ({
    devices: state.devices?.map((d) =>
      d.key === f.key ? { ...d, ssh: f.name || null } : d
    ),
  }),
  // A pad renamed, moved to a folder or placed in a workspace; the list is read again on zerod's `pads` event.
  pad: (f: PadCall) => {
    if (f.tool === "create") {
      return (state) =>
        !state.pads || state.pads.pads.some((p) => p.id === f.args.id)
          ? {}
          : {
              pads: {
                ...state.pads,
                pads: [padOf(f.args), ...state.pads.pads],
              },
            };
    }
    if (f.tool === "delete" || f.tool === "restore") {
      return (state) => trashed(state, f.args.pad, f.tool === "delete");
    }
    const change = padChange(f);
    return change
      ? (state) =>
          state.pads
            ? {
                pads: {
                  ...state.pads,
                  pads: state.pads.pads.map((p) =>
                    p.id === f.args.pad ? { ...p, ...change } : p
                  ),
                },
              }
            : {}
      : undefined;
  },
  // A loop's words in the list at once (its page has them as typed); a new one at the list's end until zerod's list comes.
  saveLoop:
    (f: {
      name: string;
      description: string;
      body: string;
      workspace?: string;
      new?: boolean;
    }) =>
    (state) => {
      if (!f.new) {
        return {
          loops: state.loops?.map((l) =>
            l.name === f.name
              ? {
                  ...l,
                  description: f.description,
                  body: f.body,
                  ...(f.workspace && { workspace: f.workspace }),
                }
              : l
          ),
        };
      }
      if (!state.loops || state.loops.some((l) => l.name === f.name)) {
        return {};
      }
      return {
        loops: [
          ...state.loops,
          {
            name: f.name,
            description: f.description,
            body: f.body,
            workspace: f.workspace ?? "zero",
            children: [],
            uses: [],
          },
        ],
      };
    },
  later: (f: LaterCall) => {
    const id = f.tool === "save" && f.args.id;
    if (f.tool === "save" && id) {
      return (state) =>
        !state.later || state.later.some((i) => i.id === id)
          ? {}
          : { later: [laterOf({ ...f.args, id }), ...state.later] };
    }
    if (f.tool === "edit") {
      return (state) => ({
        later: state.later?.map((i) =>
          i.id === f.args.item
            ? {
                ...i,
                ...(f.args.done !== undefined && { done: f.args.done }),
                ...(f.args.keep && { suggested: false }),
              }
            : i
        ),
      });
    }
    if (f.tool === "delete") {
      return (state) => ({
        later: state.later?.filter((i) => i.id !== f.args.item),
      });
    }
  },
  saveForLater: (f: Session) => (state) => without(state, f.session),
  resumeLater: (f: { args: { item: string } }) => (state) => ({
    later: state.later?.map((i) =>
      i.id === f.args.item ? { ...i, done: true } : i
    ),
  }),
};
// Ids made here for what the page makes, so it shows and opens in the same frame; zerod checks each as it makes the
// thing, and refuses a taken or malformed one (crates/zerod, "the caller names what it makes"). A task's: the time in
// ms as 12 hex digits, then 4 random ones. A pad's or a Later item's: 6 of an alphabet without 0, 1, l or o.
const randomHex = (bytes: number) =>
  [...crypto.getRandomValues(new Uint8Array(bytes))]
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
export const sessionId = (now = Date.now()) =>
  now.toString(16).padStart(12, "0").slice(-12) + randomHex(2);
const SHORT = "abcdefghijkmnpqrstuvwxyz23456789";
export const shortId = () =>
  [...crypto.getRandomValues(new Uint8Array(6))]
    .map((b) => SHORT[b % SHORT.length])
    .join("");
// A workspace's, from its name: zerod takes ASCII a-z, 0-9 and "-", 1 to 64 of them; a name with none gets a short id.
export function workspaceId(name: string, taken: string[]) {
  const base =
    name
      .normalize("NFKD")
      .toLowerCase()
      .replace(/[^a-z0-9]+/gu, "-")
      .replace(/^-+|-+$/gu, "")
      .slice(0, 56) || shortId();
  let id = base;
  for (let n = 2; taken.includes(id); n += 1) {
    id = `${base}-${n}`;
  }
  return id;
}

// A pad and a Later item made here, as zerod lists them, until its list comes.
const padOf = (a: PadMade): PadSummary => ({
  id: a.id,
  title: String(a.title ?? "").trim() || "Untitled",
  folder: a.folder ?? "",
  link: `zero://pad/${a.id}`,
  updated: Math.floor(Date.now() / 1000),
  workspace: a.workspace ?? "zero",
});
const laterOf = (a: { id: string; note: string }): LaterItem => ({
  id: a.id,
  note: a.note,
  from: null,
  task: null,
  links: [],
  files: [],
  created: Math.floor(Date.now() / 1000),
  done: false,
  suggested: false,
  link: `zero://later/${a.id}`,
});

// A task started here, drawn until zerod's own row, task and conversation come: each only while zerod's isn't there.
function starting(state: State, f: Starting, id: string): Partial<State> {
  const task =
    String(f.prompt).trim().split("\n")[0].slice(0, 120) || "New task";
  const at = Date.now();
  const workspace = f.workspace ?? "zero";
  const drawn: Conversation = {
    id,
    provider: f.provider,
    cwd: f.cwd ?? "",
    workspace,
    model: f.model,
    effort: f.effort,
    permissions: f.permissions,
    signin: f.signin,
    advisor: f.advisor,
    // Below any seq zerod sends: its first change reads the whole conversation (`recent`) in this one's place.
    status: "starting",
    approvals: [],
    seq: -2,
    items: [
      {
        id: `${id}-prompt`,
        kind: {
          type: "user",
          text: f.prompt,
          images: f.images?.length ? f.images : undefined,
        },
        status: "done",
        at,
      },
    ],
  };
  return {
    ...(!state.tasks.some((t) => t.id === id) && {
      tasks: [
        ...state.tasks,
        { id, provider: f.provider, cwd: f.cwd ?? "", title: task, workspace },
      ],
    }),
    ...(!state.rows.some((r) => r.session === id) && {
      rows: [
        ...state.rows,
        {
          session: id,
          task,
          workspace,
          provider: f.provider,
          at,
          state: "working",
          online: true,
          asks: [],
        },
      ],
    }),
    ...(id in state.conversations
      ? {}
      : { conversations: { ...state.conversations, [id]: drawn } }),
  };
}

// An answer, wherever it was given: the inbox's copy of an approval (`request`) and the task's approval are one, so
// both go; the task's row loses the ask, and with its last one the row moves on (the agent carries on: zerod's rule).
function answered(
  state: State,
  ask: string | undefined,
  approval?: string,
  words?: (ask: Ask) => Partial<Ask>
): Partial<State> {
  const ids = new Set(
    state.asks
      .filter((a) => approval && a.request === approval)
      .map((a) => a.id)
  );
  if (ask) {
    ids.add(ask);
  }
  const request = approval ?? state.asks.find((a) => a.id === ask)?.request;
  if (request) {
    ids.add(request);
  }
  const moved = <T extends { asks?: Waiting[] }>(
    r: T,
    own: BoardState | undefined,
    set: (s: BoardState) => Partial<T>
  ): T => {
    const asks = r.asks?.filter((a) => !ids.has(a.id));
    if (!asks || asks.length === r.asks?.length) {
      return r;
    }
    return {
      ...r,
      asks,
      ...(own === "needsYou" && !asks.length ? set("working") : {}),
    };
  };
  const rows = state.rows.map((r) => {
    const row = moved(r, r.own ?? r.state, (s) =>
      r.own ? { own: s } : { state: s }
    );
    return r.team
      ? {
          ...row,
          team: r.team.map((m) => moved(m, m.state, (s) => ({ state: s }))),
        }
      : row;
  });
  const conversations = Object.fromEntries(
    Object.entries(state.conversations).map(([id, c]) => [
      id,
      c.approvals?.some((a) => ids.has(a.id))
        ? { ...c, approvals: c.approvals.filter((a) => !ids.has(a.id)) }
        : c,
    ])
  );
  return {
    rows,
    conversations,
    asks: state.asks.map((a) =>
      ids.has(a.id) && a.state === "waiting"
        ? { ...a, ...(a.id === ask ? words?.(a) : {}), state: "pending" }
        : a
    ),
  };
}
// A pick of what a task runs as: kept for its next turn while one runs, else its own now.
const runAs = (
  state: State,
  id: string,
  change: Record<string, unknown>
): Partial<State> => {
  const c = state.conversations[id];
  const busy =
    c &&
    (c.status === "working" ||
      c.status === "waiting" ||
      c.status === "starting");
  if (c && !busy) {
    return {
      conversations: { ...state.conversations, [id]: { ...c, ...change } },
    };
  }
  const next = (n: BoardRow["next"]) => ({
    ...n,
    ...change,
    ...("advisor" in change && {
      advisor: (change.advisor as string | null) ?? "",
    }),
  });
  return {
    rows: state.rows.map((r) => {
      if (r.session === id) {
        return { ...r, next: next(r.next) };
      }
      if (!r.team?.some((m) => m.session === id)) {
        return r;
      }
      return {
        ...r,
        team: r.team.map((m) =>
          m.session === id ? { ...m, next: next(m.next) } : m
        ),
      };
    }),
  };
};
// What a pad tool changes on the pad in the list: renamed, moved to a folder or placed in a workspace.
const padChange = ({ tool, args }: PadCall) => {
  if (tool === "rename") {
    return { title: args.title };
  }
  if (tool === "move") {
    return { folder: args.folder };
  }
  if (tool === "place") {
    return { workspace: args.workspace };
  }
  return null;
};
// A pad to the trash, or back from it.
const trashed = (state: State, id: string, out: boolean): Partial<State> => {
  if (!state.pads) {
    return {};
  }
  const from = out ? state.pads.pads : (state.padTrash ?? []);
  const pad = from.find((p) => p.id === id);
  if (!pad) {
    return {};
  }
  const pads = out
    ? state.pads.pads.filter((p) => p.id !== id)
    : [pad, ...state.pads.pads];
  const trash = out
    ? [pad, ...(state.padTrash ?? [])]
    : (state.padTrash ?? []).filter((p) => p.id !== id);
  return { pads: { ...state.pads, pads }, padTrash: trash };
};
// A task's name wherever it shows: its row, the list, its conversation.
const named = (state: State, id: string, label: string): Partial<State> => ({
  rows: state.rows.map((r) => (r.session === id ? { ...r, task: label } : r)),
  tasks: state.tasks.map((t) => (t.id === id ? { ...t, label } : t)),
  ...(state.conversations[id] && {
    conversations: {
      ...state.conversations,
      [id]: { ...state.conversations[id], label },
    },
  }),
});

/** The workspace to show: the one kept in this browser while the machine lists it, else Zero's own, else the first.
 *  With no list read yet, the kept one stands. */
export const shownWorkspace = (kept: string, workspaces: Workspace[]) =>
  // One only other machines have (lib/network.ts apart) isn't in this machine's list: it stands.
  kept.startsWith("@") ||
  !workspaces.length ||
  workspaces.some((w) => w.id === kept)
    ? kept
    : (workspaces.find((w) => w.id === "zero") ?? workspaces[0]).id;

// An agent's models in flight: told apart from a loaded empty list by identity (catalogue() makes a new array).
export const asking: Model[] = [];

// zerod's socket, beside the page that zerod (or its proxy) serves.
function socketUrl() {
  const scheme = location.protocol === "https:" ? "wss:" : "ws:";
  return `${scheme}//${location.host}/ws`;
}

// A list read again on its event, once a page has asked for it (`asked`); one that fails keeps the list it had.
function readAgain(asked: unknown, read: () => Promise<unknown>) {
  if (asked) {
    read().catch(() => undefined);
  }
}

// The list and the open task as the page last showed them (lib/shown.ts), drawn until zerod's answers take their place.
const shownBefore =
  typeof localStorage === "undefined"
    ? null
    : keptShown<BoardRow, Summary, Workspace, Conversation>();

class Zero {
  // zerod's own word, as its answers and events said it; what pages read (`state`) is this with the guesses over it.
  private truth: State = {
    status: "connecting",
    workspace:
      (typeof localStorage === "undefined"
        ? null
        : localStorage.getItem("zero.currentWorkspace")) ?? "zero",
    rows: shownBefore?.rows ?? [],
    tasks: shownBefore?.tasks ?? [],
    conversations: shownBefore?.conversations ?? {},
    earlier: shownBefore?.earlier ?? {},
    newer: {},
    asks: [],
    workspaces: shownBefore?.workspaces ?? [],
    macSpaces: shownBefore?.macSpaces,
    sending: [],
    queuing: [],
    steering: [],
    ran: [],
    answers: [],
    models: {},
  };
  // What the page shows: the truth with each guess still pending over it, built once per change, so a page's read is
  // the same object until something changes.
  state: State = this.truth;
  private guesses: Guess[] = [];
  private readonly listeners = new Set<() => void>();
  // Events a page follows itself, not kept in the state: `files` (a task folder's files changed; src/files/ops.ts).
  readonly events = new EventTarget();
  private socket: WebSocket | null = null;
  private next = 0;
  private readonly waiting = new Map<
    number,
    { resolve: (v: unknown) => void; reject: (e: Error) => void }
  >();
  private retry: ReturnType<typeof setTimeout> | null = null;
  private retries = 0;
  private woken?: boolean;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(change: Partial<State>) {
    this.truth = { ...this.truth, ...change };
    // A guess zerod answered goes once zerod's word on what it changed lands, so nothing jumps between the two.
    const changed = Object.keys(change);
    this.guesses = this.guesses.filter(
      (g) => !(g.answered && g.keys.some((k) => changed.includes(k)))
    );
    this.show();
  }

  private show() {
    // One copy, changed by each guess in turn; with none, the truth itself.
    this.state = this.guesses.length
      ? this.guesses.reduce(
          (state, g) => Object.assign(state, g.change(state)),
          { ...this.truth }
        )
      : this.truth;
    for (const listener of this.listeners) {
      listener();
    }
  }

  // A change shown at once while zerod makes it (rename, pause, archive…): undone if zerod refuses, the refusal passed
  // on for the page's error line. Answered, an exact guess (what zerod stores) is kept as zerod's word, whatever comes
  // first, its event or its answer; a rough one (`exact` false: what zerod shows then is its own to work out) stays
  // until zerod's word on it lands, at most 5 s. `change` finds its target by id and leaves the state alone if it's gone.
  guess<T>(
    change: (state: State) => Partial<State>,
    run: Promise<T>,
    exact = true
  ): Promise<T> {
    const guess: Guess = {
      change,
      keys: Object.keys(change(this.truth)),
      answered: false,
    };
    this.guesses = [...this.guesses, guess];
    this.show();
    const drop = () => {
      if (!this.guesses.includes(guess)) {
        return;
      }
      this.guesses = this.guesses.filter((g) => g !== guess);
      this.show();
    };
    return run.then(
      (value) => {
        if (exact && this.guesses.includes(guess)) {
          this.truth = { ...this.truth, ...change(this.truth) };
        }
        guess.answered = true;
        if (exact) {
          drop();
        } else {
          setTimeout(drop, 5000);
        }
        return value;
      },
      (e) => {
        drop();
        throw e;
      }
    );
  }

  private key: Key | undefined;
  // Whether zerod's first read is in on this page: before it, the state is what was kept, not to be kept again.
  private readOnce?: boolean;
  // Paired through a relay (a pair link, remote.ts): the transport is the relay link, not /ws.
  private relay?: boolean;

  // Opens the socket and proves the key kept from pairing; with none kept, waits for the code. Back in front or online
  // again (a phone woken, a laptop opened), a link gone is tried at once, not after its backoff.
  connect() {
    if (!this.woken && typeof window !== "undefined") {
      this.woken = true;
      // Kept as the page goes out of sight (a reload, Update, a phone locked): what the next load draws first.
      let hidden = 0;
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "hidden") {
          hidden = Date.now();
          this.keepWhatShows();
        } else {
          this.signInsShown();
          this.woke(hidden > 0 && Date.now() - hidden > WAIT.away);
        }
      });
      window.addEventListener("pagehide", () => this.keepWhatShows());
      window.addEventListener("online", () => this.woke(true));
    }
    if (this.socket) {
      return;
    }
    // A secret from before keys: no longer proof of anything. That browser pairs again.
    localStorage.removeItem("zero.secret");
    // Bounded: a key IndexedDB never gives back (or fails to) is a try that failed, counted towards the lost line, never
    // Connecting for good.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<never>((_, fail) => {
      timer = setTimeout(() => fail(new Error("late")), WAIT.link);
      return timer;
    });
    const read = Promise.all([
      relayPaired().catch((e: Error) => {
        this.set({ refused: e.message });
        return false;
      }),
      keys.get(),
    ]);
    Promise.race([read, late]).then(
      async ([relay, key]) => {
        clearTimeout(timer);
        if (this.socket) {
          return;
        }
        this.relay = relay;
        this.set({ relayed: relay || checksRelayed() });
        if (!(relay || key)) {
          return this.set({ status: "pairing" });
        }
        this.key = key;
        try {
          await this.open();
        } catch {
          // A failed open is dealt with where it fails (the socket closing): nothing more here.
        }
      },
      () => {
        clearTimeout(timer);
        return !this.socket && this.tryLater();
      }
    );
  }

  // A try that failed: said (the lost line past a blip's tries), and another after the backoff.
  // The relay's limit: no try before the time it names (Retry still tries at once); past it, forgotten.
  private tryLater() {
    // Lost past a blip, over the relay with another linked machine kept: the next one dialled at once (failover);
    // each machine tried, the backoff as before, then a new round.
    if (this.relay && !this.truth.blip && !this.atOnce && !this.truth.limited) {
      this.failover().then((now) => (now ? this.dialNext() : this.waitToTry()));
      return;
    }
    this.waitToTry();
  }
  private dialNext() {
    this.set({ status: "offline" });
    if (this.retry) {
      clearTimeout(this.retry);
    }
    this.retry = setTimeout(() => this.connect(), 0);
  }
  // The machines tried since the last one answered, and that one (its Mac id, and its name as hello gave it).
  private tried: string[] = [];
  private lastUp: { mac: string; name?: string } | null = null;
  /** Another kept machine put in use: whether to dial it at once (false: every one tried this round, or none other). */
  private async failover() {
    const [using, all] = await Promise.all([
      pairing.get(),
      pairing.all(),
    ]).catch(() => [undefined, [] as Pairing[]] as const);
    if (!using || using.code || all.length < 2) {
      return false;
    }
    if (!this.tried.includes(using.mac)) {
      this.tried.push(using.mac);
    }
    const next = nextMachine(
      all.map((p) => p.mac),
      this.tried,
      this.lastUp?.mac ?? null
    );
    if (next.wait) {
      this.tried = [];
    }
    if (next.mac !== using.mac) {
      await pairing.use(next.mac).catch(() => undefined);
    }
    return !next.wait;
  }
  // In on a relay link: which machine, said if it isn't the one before (awayFrom), and the linked ones kept.
  private async onMachine(name: string | undefined) {
    const using = await pairing.get();
    if (!using) {
      return;
    }
    this.tried = [];
    if (this.lastUp && this.lastUp.mac !== using.mac) {
      const { mac, name: was } = this.lastUp;
      this.set({ awayFrom: { mac, name: was } });
    } else if (this.truth.awayFrom?.mac === using.mac) {
      this.set({ awayFrom: undefined });
    }
    this.lastUp = { mac: using.mac, name };
    this.set({ on: shortOf(using.macKey) });
    await this.loadDevices().catch(() => undefined);
  }
  private waitToTry() {
    const limited =
      this.truth.limited && this.truth.limited.until > Date.now()
        ? this.truth.limited
        : null;
    // In a drop's first moments (`blip`) the link is tried every half second, not counted: the Mac's relay link is
    // back in a second or two, and a doubling wait would land past the blip. Doubling starts after it.
    const quick = !!this.truth.blip && !this.atOnce && !limited;
    if (!quick) {
      this.retries += 1;
    }
    this.set({ status: "offline", tries: this.retries, limited });
    let wait = backoff(this.retries - 1, this.relay ?? false);
    if (quick) {
      wait = BLIP_TRY;
    }
    if (this.atOnce) {
      wait = 0;
    }
    this.atOnce = false;
    if (limited) {
      wait = limited.until - Date.now();
    } else if (this.truth.damaged) {
      wait = DAMAGED_RETRY;
    }
    this.retry = setTimeout(() => this.connect(), wait);
  }

  // The code `zerod serve` printed, given with this browser's new public key: from now on it proves that key.
  async pair(code: string) {
    const key = await newKey();
    const response = await fetch("/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code,
        key: key.publicKey,
        name: browserName(navigator.userAgent),
      }),
    });
    const body = (await response.json().catch(() => ({}))) as {
      error?: string;
    };
    if (!response.ok) {
      throw new Error(body.error ?? "Zero didn't take that code.");
    }
    await keys.put(key);
    this.key = key;
    this.relay = false;
    this.set({ relayed: false });
    await this.open();
  }

  private authed: { resolve: () => void; reject: (e: Error) => void } | null =
    null;
  private proved = false;

  // The socket: zerod's challenge first, signed with the key; answered `authed`, or `refused` (unknown here now: pair
  // again).
  private open(): Promise<void> {
    this.close();
    this.proved = false;
    // A try after one that failed stays "offline": Reconnecting… holds between tries until the link is back or lost (C-6).
    if (this.truth.status !== "pairing" && this.truth.status !== "offline") {
      this.set({ status: "connecting" });
    }
    const socket = this.relay
      ? (new RemoteSocket() as unknown as WebSocket)
      : new WebSocket(socketUrl());
    this.socket = socket;
    socket.onmessage = (message) => this.receive(String(message.data));
    // A close's code and words: zerod's over the relay come as its `closed` event; /ws's own, here.
    socket.onclose = (event?: CloseEvent) => {
      if (event?.code && this.socket === socket) {
        keepClose(closedWords(event));
      }
      this.closed(socket);
    };
    // Not in after this long (a relay that took the socket, a machine that stays silent): closed, so it's tried again
    // and said, never Connecting for good.
    // Over the relay the link itself goes (remote.ts drop): one that never came up would be the one every Retry got.
    const late = setTimeout(
      () =>
        this.socket === socket &&
        !this.proved &&
        (socket instanceof RemoteSocket
          ? socket.drop("The link never came up in 20 s")
          : socket.close()),
      WAIT.link
    );
    return new Promise<void>((resolve, reject) => {
      this.authed = { resolve, reject };
    })
      .finally(() => clearTimeout(late))
      .then(() => this.loaded(socket));
  }

  // load(), bounded: an answer that never comes (hello, the list, the board) leaves no skeletons for good. Not done in
  // WAIT.load, it runs once more on the same link; then the link is given up as lost, with its Retry.
  private async loaded(socket: WebSocket, again = true): Promise<void> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<false>((resolve) => {
      timer = setTimeout(() => resolve(false), WAIT.load);
      return timer;
    });
    const done = await Promise.race([this.load().then(() => true), late]).catch(
      () => null
    );
    clearTimeout(timer);
    if (done || this.socket !== socket) {
      return;
    }
    if (done === null || !again) {
      // Given up: said as lost at once (closed() counts this try), not after three more.
      if (done === false) {
        this.retries = Math.max(this.retries, 3);
      }
      // Over the relay, the link itself goes too (remote.ts drop), so Retry makes a new one.
      return socket instanceof RemoteSocket
        ? socket.drop("The first reads never came")
        : socket.close();
    }
    // Once more on the same link, after the first try ran out.
    return this.loaded(socket, false);
  }

  private async load() {
    // hello's flags first, so what is off over a relay (or without one) shows from the start.
    // The first screen's data asked at once, one round trip: the board is subscribe's first event (connection.rs
    // feed), not an op of its own. A change in the moment between list's read and its answer can be overwritten by it;
    // asked in turn, every change in that whole round trip was missed instead.
    const board = new Promise<BoardRow[]>((resolve) => {
      this.firstBoard = resolve;
      return this.firstBoard;
    });
    // `summaries`: a zerod that has them (hello's `events`) sends only the tasks opened here whole, the rest as their
    // summary when it changes. Asked here rather than after hello, so the first screen stays one round trip; an older
    // zerod ignores it, and is lazy as before.
    const subscribed = this.call("subscribe", {
      lazy: true,
      macs: true,
      summaries: true,
    });
    // Bounded: a board that doesn't come in 3 s of the answer (a link whose first board went before) is asked for.
    const late = subscribed
      .then(() => new Promise((wait) => setTimeout(wait, 3000)))
      .then(() => this.firstBoard && this.call("board"));
    const [hello, tasks, workspaces, rows] = await Promise.all([
      this.call("hello").catch(() => null) as Promise<{
        relay?: boolean;
        bridge?: boolean;
        events?: string[];
        sandbox?: string;
        integrations?: LinkHints;
        name?: string;
      } | null>,
      // `macs`: the other Macs' tasks too, their ids ending "@<that Mac>" (federation.rs; lib/network.ts).
      this.call("list", { macs: true }),
      this.call("workspaces"),
      Promise.race([board, late as Promise<BoardRow[]>]),
      subscribed,
    ]);
    this.firstBoard = null;
    this.teams = teamsOf(rows);
    this.summaries = !!hello?.events?.includes("summary");
    this.set({
      said: hello?.events,
      relayed: this.relay || hello?.bridge === false || checksRelayed(),
      onRelay: hello?.relay,
      sandbox: hello?.sandbox,
      linkHints: hello?.integrations,
      machine: hello?.name,
      rows,
      tasks: (tasks as Summary[] | undefined) ?? [],
      ...this.spaces(workspaces),
    });
    this.network();
    await this.call("inbox", { macs: true });
    this.retries = 0;
    this.readOnce = true;
    this.relinked();
    this.calm();
    this.set({
      status: "ready",
      tries: 0,
      limited: null,
      damaged: null,
      closed: null,
    });
    if (this.relay) {
      this.onMachine(hello?.name);
    }
    // Read once here, so a row naming a setting (Continue in Ghostty) is right the first time it shows.
    this.loadSettings().catch(() => undefined);
    // A terminal open on this Mac shows on every page, from the start (TerminalBand).
    this.loadTerminals();
    this.reread();
  }

  // A new link: what's held was counted on the one before, and zerod's count can start lower after a restart, so its
  // answers and changes would all read as older. Uncounted, the next answer and change take their place.
  private relinked() {
    const conversations: Record<string, Conversation> = {};
    for (const [id, held] of Object.entries(this.truth.conversations)) {
      conversations[id] = { ...held, seq: UNCOUNTED };
    }
    this.set({ conversations });
  }

  // What this tab had read before the link went, again: after the first screen is in, so a tab that opened many tasks
  // is ready as soon as a new one, and each on its own, so one that fails keeps what it had and never fails the link.
  private async reread() {
    // The tasks open here may have moved on while away. One gone meanwhile (archived from another device: its
    // `archived` change was missed) is no longer listed, and leaves as that change would have made it.
    await inTurn(Object.keys(this.truth.conversations), (id) =>
      this.recent(id).catch(() => {
        if (
          this.truth.status !== "ready" ||
          this.truth.tasks.some((t) => t.id === id)
        ) {
          return;
        }
        const { [id]: _gone, ...rest } = this.truth.conversations;
        this.set({ conversations: rest });
      })
    );
    if (this.truth.later) {
      await this.laterList().catch(() => undefined);
    }
    // Pads changed while away: the list again, and the open pad reads itself again.
    if (this.truth.pads) {
      await this.padsList().then(
        () => this.set({ padsSeen: (this.truth.padsSeen ?? 0) + 1 }),
        () => undefined
      );
    }
    if (this.truth.loops) {
      await this.loopsList().then(
        () => this.set({ loopsSeen: (this.truth.loopsSeen ?? 0) + 1 }),
        () => undefined
      );
    }
  }

  // The machine's workspaces as read, and the one shown if it is no longer among them (deleted from another device, or
  // this browser now on another machine). Not while one made here is still on its way to zerod.
  private spaces(
    read: unknown
  ): Pick<State, "workspaces"> & Partial<Pick<State, "workspace">> {
    const workspaces = (read as Workspace[] | undefined) ?? [];
    const shown = this.making.has(this.truth.workspace)
      ? this.truth.workspace
      : shownWorkspace(this.truth.workspace, workspaces);
    if (shown === this.truth.workspace) {
      return { workspaces };
    }
    localStorage.setItem("zero.currentWorkspace", shown);
    return { workspaces, workspace: shown };
  }

  private closed(socket: WebSocket) {
    if (this.socket !== socket) {
      return;
    }
    this.socket = null;
    this.settle();
    // On the Pair screen with no key, there is nothing to try again. With one (its code just taken, then the socket
    // or its load gone), it is a paired browser's lost link: tried again and said, never the form left with no word.
    if (this.truth.status === "pairing" && !this.key) {
      return;
    }
    // A link that was in: said only past its first moments, so a restart's drop shows nothing.
    if (this.truth.status === "ready") {
      this.calm();
      this.set({ blip: true });
      this.blipping = setTimeout(() => this.set({ blip: false }), WAIT.blip);
    }
    this.tryLater();
  }
  private blipping: ReturnType<typeof setTimeout> | null = null;
  // The link back and proved, or the blip over without it (refused, as any request then).
  private linkBack() {
    return new Promise<void>((resolve, reject) => {
      const check = () => {
        if (
          this.socket?.readyState === WebSocket.OPEN &&
          this.proved &&
          this.truth.status === "ready"
        ) {
          return resolve();
        }
        if (!this.truth.blip) {
          return reject(new Error("Not connected to Zero"));
        }
        setTimeout(check, 100);
      };
      check();
    });
  }
  private calm() {
    if (this.blipping) {
      clearTimeout(this.blipping);
      this.blipping = null;
    }
    if (this.truth.blip) {
      this.set({ blip: false });
    }
  }

  // Back in front after WAIT.away hidden, or online again (a phone unlocked, a laptop opened): a link gone is tried at
  // once, and one that says it's in is asked whether it is (one that died meanwhile still says so).
  private woke(stale: boolean) {
    if (this.truth.status === "offline") {
      this.retryNow();
    } else if (stale && this.truth.status === "ready") {
      this.check().catch(() => undefined);
    }
  }

  // Whether the link answers: a `hello` with none in WAIT.hello gives it up, and the next is tried at once (no
  // backoff). One check at a time. A hello refused (the link closing already) is an answer: its close tries again.
  private checking: Promise<void> | null = null;
  check() {
    this.checking ??= this.hello().finally(() => {
      this.checking = null;
    });
    return this.checking;
  }
  private async hello() {
    const { socket } = this;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<false>((resolve) => {
      timer = setTimeout(() => resolve(false), WAIT.hello);
      return timer;
    });
    const inTime = await Promise.race([
      this.request("hello").then(
        () => true,
        () => true
      ),
      late,
    ]);
    clearTimeout(timer);
    if (!inTime && this.socket === socket) {
      keepClose(`Given up here: no answer to hello in ${WAIT.hello / 1000} s`);
      this.atOnce = true;
      this.unanswered();
    }
  }
  private atOnce?: boolean;

  // A read that never came: the link given up (its close tries again), whatever kind it is.
  private unanswered() {
    const { socket } = this;
    if (socket instanceof RemoteSocket) {
      socket.drop("A read and then a hello went unanswered");
    } else {
      socket?.close();
    }
  }

  /** The relay link let go for every tab, after another machine's pairing was put in use: each opens that one. */
  dropLink() {
    if (this.socket instanceof RemoteSocket) {
      this.socket.drop("Another machine's pairing was put in use");
    }
  }

  /** Another pairing put in use by this page (/link's code): the link let go for every tab, and opened again at once
   *  on it. The last refusal is forgotten, so one that comes now is this pairing's. */
  relink() {
    this.set({ refused: undefined });
    this.dropLink();
    this.close();
    this.connect();
  }

  // Can't reach's Retry: at once. Its tries go on counting, so a Retry while still down keeps the page saying so (and
  // the composer off) rather than flickering back to Reconnecting.
  retryNow() {
    if (this.truth.status !== "offline") {
      return;
    }
    // Asked for (Retry, the page back in front): what comes of it is said at once.
    this.calm();
    this.close();
    this.connect();
  }

  private close() {
    if (this.retry) {
      clearTimeout(this.retry);
    }
    const { socket } = this;
    this.socket = null;
    // Its close comes after it's no longer this.socket, so closed() won't: what waits on it is settled here.
    this.settle();
    socket?.close();
  }

  // Every call and proof waiting on the socket gone, refused: none waits for good.
  private settle() {
    this.authed?.reject(new Error("Zero closed the connection"));
    this.authed = null;
    for (const { reject } of this.waiting.values()) {
      reject(new Error("Zero closed the connection"));
    }
    this.waiting.clear();
    // A read sent on the link gone is never joined on the next one.
    this.reads.clear();
  }

  // What the page is making, by the id it gave, to the id zerod made it under (null: refused). A read of it waits until
  // zerod has it, as the page opens it in the same frame it's made.
  private readonly making = new Map<string, Promise<string | null>>();
  private make<T>(
    id: string,
    run: Promise<T>,
    idOf: (made: T) => string = () => id
  ): Promise<T> {
    const at = run.then(idOf, () => null);
    this.making.set(id, at);
    at.then(() => this.making.get(id) === at && this.making.delete(id));
    return run;
  }
  // Whether `id` is made (true too for one never made here).
  private async ready(id: string) {
    const at = this.making.get(id);
    return !at || (await at) === id;
  }

  // An op for zerod; one whose outcome is known (guessed) shows it at once. A shared read with no fields joins the one
  // in flight: the page's parts asking as they mount get one answer.
  call(op: string, fields: Record<string, unknown> = {}): Promise<unknown> {
    if (shared.has(op) && !Object.keys(fields).length) {
      return this.read(op);
    }
    // The fields its callers send for the op (`guessed` names each op's).
    const guess = guessed[op] as Guesser<Record<string, unknown>> | undefined;
    const change: ((state: State) => Partial<State>) | undefined =
      guess?.(fields);
    if (change) {
      return this.guess(change, this.request(op, fields), !rough.has(op));
    }
    const answer = this.request(op, fields);
    // Read whole for a moment, not opened (rename, a copy): zerod follows any task it reads whole, so it leaves again.
    if (op === "recent" && this.left(String(fields.session))) {
      answer.then(
        () => this.leaveTask(String(fields.session)),
        () => undefined
      );
    }
    return answer;
  }

  // Shared reads in flight, by op. An op that may change something forgets them: a read asked after it is sent anew.
  private signInsSoon?: ReturnType<typeof setTimeout>;
  // A tab out of sight reads them once it is back in sight (signInsShown), not on each notice.
  private signInsMissed?: boolean;
  private signInsAgain() {
    if (
      typeof document !== "undefined" &&
      document.visibilityState === "hidden"
    ) {
      this.signInsMissed = !!this.truth.accounts;
      return;
    }
    if (this.truth.accounts && !this.signInsSoon) {
      this.signInsSoon = setTimeout(() => {
        this.signInsSoon = undefined;
        this.signIns(true).catch(() => undefined);
      }, 1000);
    }
  }
  private signInsShown() {
    if (this.signInsMissed) {
      this.signInsMissed = false;
      this.signIns(true).catch(() => undefined);
    }
  }
  private readonly reads = new Map<string, Promise<unknown>>();
  private read(op: string, fresh = false) {
    const going = this.reads.get(op);
    if (going && !fresh) {
      return going;
    }
    const read = this.request(op);
    this.reads.set(op, read);
    const done = () => {
      if (this.reads.get(op) === read) {
        this.reads.delete(op);
      }
    };
    read.then(done, done);
    return read;
  }

  // The last answer to a page's own read (Storage, Worktrees, Browsers), by op: opened again, the page draws it at once
  // and reads again. An op that may change something forgets them, so none is drawn from before a change made here.
  private readonly answers = new Map<string, unknown>();
  async readKept<T>(op: string) {
    const answer = (await this.call(op)) as T;
    this.answers.set(op, answer);
    return answer;
  }
  answered<T>(op: string) {
    return this.answers.get(op) as T | undefined;
  }

  request(op: string, fields: Record<string, unknown> = {}): Promise<unknown> {
    if (!quiet.has(op)) {
      this.reads.clear();
      this.answers.clear();
    }
    const { socket } = this;
    // Before the key's proof is taken, anything else sent first is a refusal, and a refused browser forgets its key.
    if (!socket || socket.readyState !== WebSocket.OPEN || !this.proved) {
      // In a drop's first moments, asked once the link is back (the blip's length at most): never sent on the old
      // link, so nothing is sent twice.
      if (this.truth.blip) {
        return this.linkBack().then(() => this.request(op, fields));
      }
      return Promise.reject(new Error("Not connected to Zero"));
    }
    this.next += 1;
    const id = this.next;
    socket.send(JSON.stringify({ ...fields, op, id }));
    return new Promise((resolve, reject) =>
      this.waiting.set(id, { resolve, reject })
    );
  }

  private receive(line: string) {
    let message: Message | Reply;
    try {
      message = JSON.parse(line);
    } catch {
      return;
    }
    if (message.event === "challenge") {
      this.prove(message.challenge);
      return;
    }
    if (typeof message.event === "string") {
      return this.event(message);
    }
    const waiting = this.waiting.get(message.id);
    if (!waiting) {
      return;
    }
    this.waiting.delete(message.id);
    if (message.ok) {
      waiting.resolve(message.result ?? null);
    } else {
      waiting.reject(new Error(message.error ?? "Zero refused the request"));
    }
  }

  private async prove(challenge: string) {
    const { socket } = this;
    const { key } = this;
    if (!(socket && key)) {
      return socket?.close();
    }
    const signature = await sign(key, String(challenge));
    if (this.socket === socket) {
      socket.send(
        JSON.stringify({ op: "auth", key: key.publicKey, signature })
      );
    }
  }

  private event(message: Message) {
    switch (message.event) {
      case "damaged":
        return this.set({ damaged: String(message.error) });
      case "closed":
        keepClose(String(message.why));
        return this.set({ closed: String(message.why) });
      case "authed":
        this.proved = true;
        this.set({ damaged: null });
        this.authed?.resolve();
        this.authed = null;
        return;
      // The relay's daily limit (remote-link.ts relayLimit): not a refused pairing; its link closes after this.
      case "limited":
        this.set({ limited: relayLimit(String(message.text)) });
        return;
      case "refused":
        return this.refused(message.error);
      // Another kept machine's pairing in use now: the link closes after this and comes back on it.
      case "forgot":
        return this.set({ forgot: message.mac });
      case "board":
        return this.board(message.rows ?? []);
      // A sign-in started, finished, let go, removed or made the default: the list again, once a page has asked, and
      // once a second at most (a storm of notices read it 4,843 times in 345 s).
      case "signins":
        return this.signInsAgain();
      // Asked again only once the page has asked; one that fails keeps the list it had.
      case "later":
        return readAgain(this.truth.later, () => this.laterList());
      case "mcp":
        return readAgain(this.truth.mcpServers, () => this.loadMcpServers());
      // A terminal opened or ended on this Mac (TerminalBand); its output, to the terminal page alone.
      case "terminals":
        return this.loadTerminals();
      case "terminalOutput":
      case "terminalEnded":
        for (const hear of this.terminalHears) {
          hear(message);
        }
        return;
      // A Mac linked, gone or back is told only here: its tasks' states are read again.
      case "devices":
        if (this.truth.tasks.some((t) => t.device)) {
          this.relist();
        }
        return readAgain(this.truth.devices, () => this.loadDevices());
      case "browsers":
        return this.set({ browsersSeen: (this.truth.browsersSeen ?? 0) + 1 });
      case "uses":
        return this.set({ uses: message.tasks ?? {} });
      case "left":
        return this.set({ left: message.tasks ?? {} });
      case "following":
        return this.set({ followingSeen: (this.truth.followingSeen ?? 0) + 1 });
      case "pads":
        this.set({ padsSeen: (this.truth.padsSeen ?? 0) + 1 });
        return readAgain(this.truth.pads, () => this.padsList());
      case "loops":
        this.set({ loopsSeen: (this.truth.loopsSeen ?? 0) + 1 });
        return readAgain(this.truth.loops, () => this.loopsList());
      // A device paired or removed, told to every device: a line in Devices for a minute, and its list again.
      case "device":
        return this.device(message);
      case "workspaces":
        this.call("workspaces").then(
          (w) => this.set(this.spaces(w)),
          () => undefined
        );
        return;
      // A task left here may still come, sent before zerod read the leave: it isn't kept. Nor is a summary (it has its
      // `attention`), which a linked machine's task not opened here comes as: held, it would read as an empty task.
      case "session":
        return "attention" in message.conversation ||
          this.left(message.conversation.id)
          ? undefined
          : this.fresh(message.conversation, message.earlier ?? 0);
      case "change":
        if (message.change.type !== "archived" && this.left(message.session)) {
          return untaken(message.session, message.seq, null, "not open here");
        }
        return this.change(message.session, message.seq, message.change);
      case "summary":
        return this.summarized(message.conversation);
      case "asks": {
        const asks: Ask[] = message.asks ?? [];
        return this.set({ asks });
      }
      case "ask":
        return this.ask(message.ask);
      case "removed":
        return this.set({
          asks: this.truth.asks.filter((a) => a.id !== message.ask),
        });
      case "files":
        this.events.dispatchEvent(
          new CustomEvent("files", { detail: message })
        );
        return;
      case "output":
        return this.set({
          asks: this.truth.asks.map((a) =>
            a.id === message.ask
              ? { ...a, output: (a.output ?? "") + message.chunk }
              : a
          ),
        });
      default:
        break;
    }
  }

  private refused(error: string | undefined) {
    // A pair link not taken (remote.ts has forgotten it): this browser's own pairing, if it has one, still holds (a
    // joined one too, so its mark stays). Or a browser forgotten (remote-link.ts): its pairing went, said here, not
    // as a key lost.
    if (this.relay) {
      const forgotten = error === FORGOTTEN;
      if (forgotten) {
        localStorage.removeItem(JOINED);
      }
      this.relay = false;
      this.set({
        relayed: false,
        refused: error ?? "Zero didn't take that pair link",
      });
      this.authed?.reject(new Error(this.truth.refused));
      this.authed = null;
      this.close();
      // The list kept from last time (lib/shown.ts) never stays drawn over a link that refused this browser: it would
      // look in. Once zerod has answered on this load, the list is its word, and the lost line says the rest.
      if (forgotten || !this.readOnce) {
        this.forgetDrawn();
      }
      // Forgotten: its pairing went (remote-link.ts), so the way in at once, with why.
      if (forgotten && !this.key) {
        return this.set({ status: "pairing" });
      }
      // A try, counted: a refusal that comes again each time (a pairing the link can't see) ends as the lost line
      // with its words, never Connecting for good.
      return this.tryLater();
    }
    this.key = undefined;
    keys.remove();
    this.forgetDrawn();
    this.authed?.reject(new Error(error ?? "This browser isn't paired"));
    this.authed = null;
    this.close();
    return this.set({ status: "pairing" });
  }

  // The kept copy, out of this browser and off the page.
  private forgetDrawn() {
    forgetShown();
    this.set({
      rows: [],
      tasks: [],
      workspaces: [],
      conversations: {},
      earlier: {},
    });
  }

  private board(rows: BoardRow[]) {
    // The first, while load() waits for it: it sets the board with the list it asked beside it.
    if (this.firstBoard) {
      this.firstBoard(rows);
      this.firstBoard = null;
      return;
    }
    this.set({ rows });
    // A machine's rows streaming here whose workspaces aren't read yet (refused while its link came up): read now.
    this.network();
    // Who leads whom changed (a worker started, put away, moved under another lead or made a task of its own):
    // the list again, for names and leads.
    const teams = teamsOf(rows);
    if (teams !== this.teams) {
      this.teams = teams;
      this.relist();
    }
  }

  private device(message: Extract<Message, { event: "device" }>) {
    const notice = {
      change: message.change,
      name: message.name,
      kind: message.kind,
      at: message.at,
    } as DeviceNotice;
    this.set({
      deviceNotices: [...(this.truth.deviceNotices ?? []).slice(-4), notice],
    });
    if (this.truth.devices) {
      this.loadDevices().catch(() => undefined);
    }
  }

  private ask(ask: Ask) {
    // A run's output as streamed here stays when its ask comes again without it (as a lost run's does).
    const asks = this.truth.asks.some((a) => a.id === ask.id)
      ? this.truth.asks.map((a) =>
          a.id === ask.id ? { ...ask, output: ask.output || a.output } : a
        )
      : [...this.truth.asks, ask];
    return this.set({ asks });
  }

  // zerod's newest page of a conversation. Held as a window (newer > 0), the window stays: only the rest is taken.
  private fresh(conversation: Conversation, earlier: number) {
    const held = this.truth.conversations[conversation.id];
    if (!(held && this.truth.newer[conversation.id])) {
      return this.keep(conversation, earlier);
    }
    this.set({
      conversations: {
        ...this.truth.conversations,
        [conversation.id]: { ...conversation, items: held.items },
      },
    });
  }

  // A conversation as zerod sent it, with any older pages already loaded here kept before it.
  private keep(arrived: Conversation, arrivedEarlier: number) {
    let conversation = arrived;
    let earlier = arrivedEarlier;
    const held = this.truth.conversations[conversation.id];
    const first = conversation.items[0]?.id;
    const overlap =
      held && first ? held.items.findIndex((i) => i.id === first) : -1;
    if (overlap > 0) {
      conversation = {
        ...conversation,
        items: [...held.items.slice(0, overlap), ...conversation.items],
      };
      earlier = Math.max(0, earlier - overlap);
    }
    // A task started here: its first message as drawn stays until zerod has its own (zerod records it only once the
    // agent takes it, after its MCP servers), then goes, so the message never blinks out nor shows twice.
    const drawn = `${conversation.id}-prompt`;
    const prompt = held?.items.find((i) => i.id === drawn);
    if (prompt) {
      const rest = conversation.items.filter((i) => i.id !== drawn);
      conversation = {
        ...conversation,
        items: rest.some((i) => i.kind.type === "user")
          ? rest
          : [prompt, ...rest],
      };
    }
    // Not going on from what was held (a gap while away, a rewind's cut): the kept outline may miss marks, so it's read
    // again. outline.ts extend takes the items held as unbroken since it was read.
    const newest = held?.items.at(-1)?.id;
    if (!(newest && conversation.items.some((i) => i.id === newest))) {
      this.outlines.delete(conversation.id);
    }
    const sent = new Set(
      conversation.items.map((i) =>
        i.kind.type === "user" ? i.kind.sent : undefined
      )
    );
    for (const [id, told] of this.recording) {
      if (sent.has(id)) {
        this.recording.delete(id);
        told();
      }
    }
    this.set({
      conversations: {
        ...this.truth.conversations,
        [conversation.id]: conversation,
      },
      earlier: { ...this.truth.earlier, [conversation.id]: earlier },
      sending: this.truth.sending.filter((s) => !sent.has(s.id)),
      ...this.heard(conversation.items),
    });
  }

  // Answers whose message from Zero is in these items: drawn by it from now on.
  private heard(items: Item[]): Partial<State> {
    if (!this.truth.answers.length) {
      return {};
    }
    const answers = onTheirWay(this.truth.answers, items);
    return answers.length === this.truth.answers.length ? {} : { answers };
  }

  // A task not opened here, as `list` gives it: its row in place, or a new one. Never a conversation. Taken in
  // together every SUMMARIES ms: each is a render of every list of tasks, and fifty busy tasks send many a second.
  private readonly summarizing = new Map<string, Summary>();
  private summarized(task: Summary) {
    if (!this.summarizing.size) {
      setTimeout(() => this.takeSummaries(), SUMMARIES);
    }
    this.summarizing.set(task.id, task);
  }
  private takeSummaries() {
    const came = this.summarizing;
    const { tasks } = this.truth;
    const fresh = [...came.values()].filter(
      (c) => !tasks.some((t) => t.id === c.id)
    );
    this.set({
      tasks: [...tasks.map((t) => came.get(t.id) ?? t), ...fresh],
    });
    came.clear();
  }

  // One change to a conversation held here, in order; a gap fetches it again.
  private change(session: string, seq: number, change: Change) {
    // Archived (here, from another device, or put away by Zero): it's no longer here to show, nor its row, even one
    // never opened here.
    if (change.type === "archived") {
      this.summarizing.delete(session);
      const { [session]: _gone, ...rest } = this.truth.conversations;
      return this.set({ conversations: rest, ...without(this.truth, session) });
    }
    const held = this.truth.conversations[session];
    if (!held) {
      return untaken(session, seq, null, "not held");
    }
    // Uncounted since a new link (relinked): the read under way puts zerod's whole word in its place. One that read
    // was refused (another machine's link not up yet after a restart) reads again now, or it would miss every change
    // from here on: a message sent, never seen as recorded, would hold the box for good.
    if (held.seq === UNCOUNTED) {
      untaken(session, seq, held.seq, "uncounted since a new link: read again");
      this.readAgain(session);
      return;
    }
    if (seq <= held.seq) {
      return untaken(session, seq, held.seq, "older than what's held");
    }
    if (seq !== held.seq + 1) {
      untaken(session, seq, held.seq, "a gap: read again");
      this.readAgain(session);
      return;
    }
    // A rewind undone, or one back past what's held: the conversation as zerod has it now.
    if (
      change.type === "unrewound" ||
      (change.type === "rewound" &&
        !held.items.some((i) => i.id === change.before))
    ) {
      this.toLatest(session);
      return;
    }
    // Held as a window: an item past it isn't drawn; it counts as one more below. But a message sent from this page:
    // its end is read, so the message shows where it was sent and its box is free.
    if (
      this.truth.newer[session] &&
      change.type === "item" &&
      !held.items.some((i) => i.id === change.item.id)
    ) {
      const { kind } = change.item;
      if (
        kind.type === "user" &&
        this.truth.sending.some((s) => s.id === kind.sent)
      ) {
        untaken(session, seq, held.seq, "past the window: its end read");
        this.toLatest(session).catch(() => this.readAgain(session));
        return;
      }
      untaken(session, seq, held.seq, "past the window: counted below");
      return this.set({
        conversations: {
          ...this.truth.conversations,
          [session]: { ...held, seq },
        },
        newer: {
          ...this.truth.newer,
          [session]: this.truth.newer[session] + 1,
        },
      });
    }
    if (change.type === "rewound") {
      this.set({ newer: { ...this.truth.newer, [session]: 0 } });
    }
    stepped += 1;
    const next = apply({ ...held, seq, step: stepped }, change);
    this.keep(next, this.truth.earlier[session] ?? 0);
  }

  // The user saw a task's reply (its answer's item): zerod settles Replied for every device. Once per answer.
  private readonly told = new Map<string, string>();
  markSeen(session: string) {
    const answer = this.truth.conversations[session]?.items.findLast(
      (i) => i.kind.type === "agent" && i.kind.finalAnswer
    )?.id;
    // Held as a window, its last answer held isn't the task's.
    if (
      !answer ||
      this.truth.newer[session] ||
      this.told.get(session) === answer ||
      this.truth.status !== "ready"
    ) {
      return;
    }
    this.told.set(session, answer);
    // Refused (another Mac's task, as an older zerod answers), it isn't asked again for this answer.
    this.call("seen", { session, answer }).catch(() => undefined);
    this.events.dispatchEvent(new CustomEvent("seen", { detail: session }));
  }

  // The tasks open on this page (its page, a docked ask's About, a report) by how many hold each: zerod follows one while
  // any does (it keeps them per connection, and one `leave` lets go whatever opened it).
  private readonly opens = new Map<string, number>();
  // Whether zerod sends a task not opened here as its summary alone (hello's `events`): leaving one is then said.
  private summaries?: boolean;
  private left(session: string) {
    return this.summaries === true && !this.opens.has(session);
  }

  // Tasks left lately, the latest last: their newest page kept, so one opened again draws it at once (zerod's
  // `recent` then puts what changed meanwhile in its place).
  private readonly lately: string[] = [];

  // A task opened on the page; what it gives back closes it. The last one closed, zerod leaves it; its newest page
  // stays for the LATELY tasks left last, the others' conversations go from here, their summaries all that is left.
  openTask(session: string) {
    this.opens.set(session, (this.opens.get(session) ?? 0) + 1);
    const at = this.lately.indexOf(session);
    if (at >= 0) {
      this.lately.splice(at, 1);
    }
    return () => {
      const n = (this.opens.get(session) ?? 1) - 1;
      if (n > 0) {
        this.opens.set(session, n);
        return;
      }
      this.opens.delete(session);
      if (!this.left(session)) {
        return;
      }
      this.leaveTask(session);
      this.outlines.delete(session);
      const items = this.truth.conversations[session]?.items.length ?? 0;
      // Held as a window far up, it isn't the page a task opens on: it goes.
      if (items && !this.truth.newer[session]) {
        this.trim(session, items - RECENT, items);
        this.lately.push(session);
      } else {
        this.forgetConversation(session);
      }
      // Let go once the pass that closed this is over: a task opened in the same pass (React runs the closing
      // and the opening effects together) leaves the list first, and keeps its copy.
      queueMicrotask(() => this.letGoOldest());
    };
  }

  private letGoOldest() {
    while (this.lately.length > LATELY) {
      const oldest = this.lately.shift();
      if (oldest && !this.opens.has(oldest)) {
        this.forgetConversation(oldest);
      }
    }
  }

  // Only zerod's word, once this page has had it: the list, the rail, and the open tasks' newest pages (none held as
  // a window far up).
  private keepWhatShows() {
    if (!this.readOnce) {
      return;
    }
    const { rows, tasks, workspaces, macSpaces } = this.truth;
    const conversations: Record<string, Conversation> = {};
    const earlier: Record<string, number> = {};
    for (const id of this.opens.keys()) {
      const held = this.truth.conversations[id];
      if (held && !this.truth.newer[id]) {
        const cut = Math.max(0, held.items.length - RECENT);
        conversations[id] = { ...held, items: held.items.slice(cut) };
        earlier[id] = (this.truth.earlier[id] ?? 0) + cut;
      }
    }
    keepShown({ rows, tasks, workspaces, macSpaces, conversations, earlier });
  }

  private forgetConversation(session: string) {
    const { [session]: _c, ...conversations } = this.truth.conversations;
    const { [session]: _e, ...earlier } = this.truth.earlier;
    const { [session]: _n, ...newer } = this.truth.newer;
    this.set({ conversations, earlier, newer });
  }

  // zerod told to leave a task none here holds (one read whole for a moment follows it too: rename, a copy).
  private leaveTask(session: string) {
    if (this.left(session)) {
      this.request("leave", { session }).catch(() => undefined);
    }
  }

  // A task opened: its latest items, and how many came before. Not kept for one left meanwhile, nor older than held.
  // A conversation read again for a change it can't take: once at a time, however many changes come meanwhile; a
  // refusal leaves it to the next change.
  private readAgain(session: string) {
    if (this.readingAgain.has(session)) {
      return;
    }
    this.readingAgain.add(session);
    this.recent(session)
      .catch(() => undefined)
      .finally(() => this.readingAgain.delete(session));
  }
  private readonly readingAgain = new Set<string>();

  async recent(session: string) {
    if (this.left(session) || !(await this.ready(session))) {
      return;
    }
    // Never answered: this read fails (its page says so, with Try again), and the link is asked whether it's there;
    // only a link that doesn't answer that either is given up, for every tab.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<never>((_, fail) => {
      timer = setTimeout(() => {
        this.check().catch(() => undefined);
        fail(new Error(UNANSWERED));
      }, WAIT.answer);
      return timer;
    });
    // Refused (no such task, the link down): told, so a page waiting on it (the splash) stops waiting.
    const asked = Promise.race([
      this.call("recent", { session }),
      late,
    ]).finally(() => clearTimeout(timer));
    const result = (await asked.catch((e) => {
      this.events.dispatchEvent(
        new CustomEvent("refused", { detail: session })
      );
      throw e;
    })) as
      | {
          conversation?: Conversation;
          earlier?: number;
          // Moved to another machine (zerod's moving.rs): where it is now.
          movedTo?: { device: string; session: string };
        }
      | undefined;
    if (result?.movedTo) {
      return result.movedTo;
    }
    const held = this.truth.conversations[session];
    if (
      result?.conversation &&
      !this.left(session) &&
      !(held && result.conversation.seq < held.seq)
    ) {
      this.fresh(result.conversation, result.earlier ?? 0);
    }
  }

  // Back to the conversation's end from a window: its newest page in place of what's held.
  async toLatest(session: string) {
    this.set({ newer: { ...this.truth.newer, [session]: 0 } });
    await this.recent(session);
  }

  // A window of the conversation from that item, in place of what's held (the rail's jump to a message far away).
  async jump(session: string, from: string) {
    const got = (await this.call("window", { session, from, limit: 60 })) as
      | {
          items: Item[];
          earlier: number;
          later: number;
        }
      | undefined;
    const held = this.truth.conversations[session];
    if (!(held && got?.items.length)) {
      return;
    }
    this.set({
      conversations: {
        ...this.truth.conversations,
        [session]: { ...held, items: got.items },
      },
      earlier: { ...this.truth.earlier, [session]: got.earlier },
      newer: { ...this.truth.newer, [session]: got.later },
    });
  }

  // A page of a conversation read once while it comes in: every part of the page that asks for it gets that one read.
  private readonly paging = new Map<string, Promise<void>>();
  private page(key: string, read: () => Promise<void>) {
    let going = this.paging.get(key);
    if (!going) {
      going = read().finally(() => this.paging.delete(key));
      this.paging.set(key, going);
    }
    return going;
  }

  // The page after the last item held, put after it, while the window doesn't reach the end.
  loadLater(session: string) {
    const last = this.truth.conversations[session]?.items.at(-1);
    const before = this.truth.newer[session];
    if (!(last && before)) {
      return Promise.resolve();
    }
    return this.page(`later ${session} ${last.id}`, () =>
      this.pageAfter(session, last, before)
    );
  }
  private async pageAfter(session: string, last: Item, before: number) {
    const got = (await this.call("window", {
      session,
      after: last.id,
      limit: 40,
    })) as { items: Item[]; later: number } | undefined;
    const now = this.truth.conversations[session];
    if (!now || now.items.at(-1)?.id !== last.id) {
      return;
    }
    const known = new Set(now.items.map((i) => i.id));
    this.set({
      conversations: {
        ...this.truth.conversations,
        [session]: {
          ...now,
          items: [
            ...now.items,
            ...(got?.items ?? []).filter((i) => !known.has(i.id)),
          ],
        },
      },
      // Items that came meanwhile, not drawn, still below.
      newer: {
        ...this.truth.newer,
        [session]:
          (got?.later ?? 0) + (this.truth.newer[session] ?? 0) - before,
      },
    });
  }

  // Only items [from, to) kept: what's let go is counted as earlier and later, read again as the page scrolls to it.
  trim(session: string, from: number, to: number) {
    const held = this.truth.conversations[session];

    if (!held || (from <= 0 && to >= held.items.length)) {
      return;
    }
    this.set({
      conversations: {
        ...this.truth.conversations,
        [session]: { ...held, items: held.items.slice(from, to) },
      },
      earlier: {
        ...this.truth.earlier,
        [session]: (this.truth.earlier[session] ?? 0) + from,
      },
      newer: {
        ...this.truth.newer,
        [session]: (this.truth.newer[session] ?? 0) + held.items.length - to,
      },
    });
  }

  // A task's page left: it keeps its newest page, as when it was opened, and its rail is read again next time.
  leave(session: string) {
    this.outlines.delete(session);
    if (this.truth.newer[session]) {
      this.toLatest(session).catch(() => undefined);
      return;
    }
    const items = this.truth.conversations[session]?.items.length ?? 0;
    this.trim(session, items - RECENT, items);
  }

  // The page before the first item held, put in front of it; `landing` runs just before it does. `from`: every item
  // from that one instead (the rail's jump to a message not loaded yet).
  loadEarlier(session: string, landing?: () => void, from?: string) {
    const first = this.truth.conversations[session]?.items[0];
    if (!(first && this.truth.earlier[session])) {
      return Promise.resolve();
    }
    return this.page(`earlier ${session} ${first.id} ${from ?? ""}`, () =>
      this.pageBefore(session, first, landing, from)
    );
  }
  private async pageBefore(
    session: string,
    first: Item,
    landing?: () => void,
    from?: string
  ) {
    const page =
      ((await this.call("items", {
        session,
        before: first.id,
        from,
        limit: 40,
      })) as Item[] | undefined) ?? [];
    const now = this.truth.conversations[session];
    if (!now || now.items[0]?.id !== first.id) {
      return;
    }
    const known = new Set(now.items.map((i) => i.id));
    const older = page.filter((i) => !known.has(i.id));
    landing?.();
    this.set({
      conversations: {
        ...this.truth.conversations,
        [session]: { ...now, items: [...older, ...now.items] },
      },
      earlier: {
        ...this.truth.earlier,
        [session]: older.length
          ? Math.max(0, this.truth.earlier[session] - older.length)
          : 0,
      },
    });
  }

  // The user's messages to a task, loaded or not, oldest first, each with the start of the answer it got (its ending
  // to Zero taken off): the conversation's rail.
  // Read once (238 KB for a long task): after that, each new message and answer extends it from the items held, one
  // call after another, so a burst of changes never reads it twice at once.
  outline(session: string) {
    const items = () => this.truth.conversations[session]?.items ?? [];
    // Held as a window, the items aren't the newest: the outline as kept until back at the end.
    const read = (this.outlines.get(session) ?? Promise.reject())
      .then((kept) =>
        this.truth.newer[session]
          ? kept
          : (extend(kept, items()) ?? Promise.reject())
      )
      .catch(async () => {
        await this.ready(session);
        const marks =
          ((await this.call("outline", { session })) as Mark[] | undefined) ??
          [];
        return extend({ marks }, items(), true) ?? { marks };
      });
    this.outlines.set(session, read);
    return read.then(({ marks }) =>
      marks.map((m) => (m.answer ? { ...m, answer: spoken(m.answer) } : m))
    );
  }
  private readonly outlines = new Map<string, Promise<Outline>>();

  async send(
    session: string,
    text: string,
    images: string[] = [],
    previews: string[] = [],
    id = `web-${crypto.randomUUID()}`,
    // A model or effort picked between turns, for this message on (zerod's ModelChoice).
    choice: { model?: string | null; effort?: string | null } = {},
    // Told once zerod's item for it is in the conversation (zerod records it before starting the agent).
    recorded?: () => void
  ) {
    if (recorded) {
      this.recording.set(id, recorded);
    }
    this.set({
      sending: [
        ...this.truth.sending,
        { id, session, text, at: Date.now(), images },
      ],
    });
    this.remember(images, previews);
    try {
      await this.call("send", {
        session,
        text,
        item: id,
        images,
        model: choice.model ?? undefined,
        effort: choice.effort ?? undefined,
      });
    } catch (error) {
      this.set({ sending: this.truth.sending.filter((s) => s.id !== id) });
      throw error;
    } finally {
      this.recording.delete(id);
    }
  }
  private readonly recording = new Map<string, () => void>();

  // For after the current turn (between turns zerod sends it now), under an id its strip row and its item keep. Shown
  // at once, until the board has had a moment to show zerod's copy.
  async queue(
    session: string,
    text: string,
    images: string[] = [],
    previews: string[] = []
  ) {
    const id = `queuing-${crypto.randomUUID()}`;
    this.set({
      queuing: [...this.truth.queuing, { id, session, text, images }],
    });
    this.remember(images, previews);
    const gone = () =>
      this.set({ queuing: this.truth.queuing.filter((q) => q.id !== id) });
    try {
      await this.call("queue", { session, text, images, item: id });
    } catch (error) {
      gone();
      throw error;
    }
    setTimeout(gone, 3000);
  }
  // Taken back; false when zerod has sent it on already.
  async unqueue(session: string, item: string) {
    const taken = await this.call("unqueue", { session, item }).then(
      () => true,
      () => false
    );
    if (taken) {
      this.set({ queuing: this.truth.queuing.filter((q) => q.id !== item) });
    }
    return taken;
  }
  // A queued message sent now, into the turn under way: out of the queue from the click, back in it if zerod has it
  // still. Taken off but not sent, it throws: its words are for the box again.
  async steer(session: string, item: Queued) {
    this.set({ steering: [...this.truth.steering, item.id] });
    const done = () =>
      this.set({
        steering: this.truth.steering.filter((id) => id !== item.id),
      });
    if (!(await this.unqueue(session, item.id))) {
      return done();
    }
    try {
      await this.send(session, item.text, item.images, [], item.id);
    } finally {
      // Once the board has had a moment to drop it too.
      setTimeout(done, 3000);
    }
  }
  // A held queue let go on.
  async release(session: string) {
    await this.call("release", { session });
  }

  // A task started: its id at once, drawn until zerod's copy comes; `started`, the id zerod made it under. A clock too far
  // from zerod's makes the id refused: started again without one, under the id zerod makes.
  startTask(
    prompt: string,
    workspace: string | null,
    provider: Provider,
    as: {
      cwd?: string;
      model?: string;
      effort?: string;
      advisor?: string;
      permissions: Permissions;
      signin?: string;
      browser?: string;
      // Another linked machine's key: the task starts there (federation.rs FORWARD), its id suffixed "@<its short id>".
      device?: string;
    },
    images: string[] = [],
    previews: string[] = []
  ) {
    this.remember(images, previews);
    const fields = {
      provider,
      prompt,
      workspace: workspace ?? undefined,
      ...as,
      images,
    };
    const id = sessionId();
    const started = this.call("start", { ...fields, newSession: id })
      .catch((e: Error) =>
        e.message.startsWith("Not an id zerod makes")
          ? this.call("start", fields)
          : Promise.reject(e)
      )
      .then((result) => {
        const session = (result as { session?: string } | null)?.session;
        if (!session) {
          throw new Error("Zero started no task");
        }
        return session;
      });
    this.make(id, started, (session) => session);
    return { id, started };
  }

  // A file kept on the Mac for a message, its path back: whole when it fits in one part, past that in parts, UPLOAD.flight
  // at once (zerod takes them in any order, one sent again the same bytes again). `progress`: the share answered, 0 to 1.
  // `signal`: Remove, which stops it. A part unanswered, or its link lost, is sent again (sendPart); a link away past
  // WAIT.back fails it, and the same file sent again (Retry) sends only the parts not yet answered.
  // For another Mac's task (`device`, its key), kept on that Mac.
  async upload(
    file: File,
    device?: string | null,
    { progress, signal }: UploadWatch = {}
  ): Promise<string> {
    const bytes = async (from = 0, to = file.size) =>
      base64(await file.slice(from, to).arrayBuffer());
    const there = device ? { device } : {};
    if (file.size <= PART) {
      const fields = { name: file.name, data: await bytes(), ...there };
      return (await this.sendPart("upload", fields, signal)) as string;
    }
    const before = sending.get(file);
    const kept =
      before && before.device === (device ?? null)
        ? before
        : {
            device: device ?? null,
            upload: crypto.randomUUID(),
            done: new Set<number>(),
          };
    sending.set(file, kept);
    const { upload, done } = kept;
    const told = () => progress?.(Math.min(1, (done.size * PART) / file.size));
    told();
    const left = Array.from(
      { length: Math.ceil(file.size / PART) },
      (_, i) => i * PART
    )
      .filter((at) => !done.has(at))
      .values();
    // When any part was last answered: the others wait their turn on a slow link, which isn't a link gone.
    const heard = { at: Date.now() };
    // Each lane takes the next part left, until none is; one failing stops the others taking more.
    let failed = false;
    const lane = async (): Promise<void> => {
      const at = left.next();
      if (at.done || failed) {
        return;
      }
      const fields = {
        upload,
        at: at.value,
        data: await bytes(at.value, at.value + PART),
        ...there,
      };
      await this.sendPart("uploadPart", fields, signal, heard).catch((e) => {
        failed = true;
        throw e;
      });
      heard.at = Date.now();
      done.add(at.value);
      told();
      return lane();
    };
    await Promise.all(Array.from({ length: UPLOAD.flight }, lane));
    // Forgotten if refused too: Retry then sends the whole file anew.
    // ponytail: an uploadDone whose answer is lost is refused when sent again ("No such upload": zerod moved the file).
    sending.delete(file);
    return (await this.sendPart(
      "uploadDone",
      { upload, size: file.size, name: file.name, ...there },
      signal
    )) as string;
  }

  // An upload's request until it's answered: one with no answer to it or its fellows (`heard`) in WAIT.part has the link asked whether it's there
  // (check, which gives up a link that doesn't answer), and is sent again once the link is in; a link lost is waited
  // for, WAIT.back at most. zerod's own refusal (a quota) fails at once, as does Remove (`signal`).
  private async sendPart(
    op: string,
    fields: Record<string, unknown>,
    signal?: AbortSignal,
    heard = { at: 0 },
    tries = 1
  ): Promise<unknown> {
    signal?.throwIfAborted();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const sent = Date.now();
    const late = new Promise<never>((_, fail) => {
      const look = () => {
        const left = Math.max(sent, heard.at) + WAIT.part - Date.now();
        if (left > 0) {
          timer = setTimeout(look, left);
        } else {
          fail(new Error(UNANSWERED));
        }
      };
      look();
    });
    try {
      return await Promise.race([this.call(op, fields), late]);
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      if (!linkFailed(why) || tries >= UPLOAD.tries) {
        throw e;
      }
      if (why === UNANSWERED) {
        this.check().catch(() => undefined);
      }
      await this.linkIn(signal, e);
      return this.sendPart(op, fields, signal, heard, tries + 1);
    } finally {
      clearTimeout(timer);
    }
  }

  // The link in again (past a blip too), or `why` once it has been away WAIT.back.
  private linkIn(signal: AbortSignal | undefined, why: unknown) {
    const until = Date.now() + WAIT.back;
    return new Promise<void>((resolve, reject) => {
      const look = () => {
        if (signal?.aborted) {
          return reject(signal.reason);
        }
        if (this.truth.status === "ready" && !this.truth.blip) {
          return resolve();
        }
        if (Date.now() >= until) {
          return reject(why);
        }
        setTimeout(look, 10);
      };
      look();
    });
  }

  // An image, or a video's frame, as a JPEG no larger than `side`: fetched once a path and side.
  // Another Mac's (`device`, its key): fetched from that Mac.
  // `session`: the task whose words name the picture, as listed (another machine's with its suffix), which zerod
  // serves from anywhere (a file the agent saved in /tmp).
  image(path: string, side: number, { device, session }: PictureSource = {}) {
    const key = `${side} ${path}`;
    let got = this.pictures.get(key);
    if (got) {
      this.see(key, this.seen.get(key));
    } else {
      got = (
        this.call("image", {
          path,
          side,
          ...(device && { device }),
          ...(session && { session }),
        }) as Promise<string>
      ).then((data) => {
        const url = `data:image/jpeg;base64,${data}`;
        this.see(key, url);
        return url;
      });
      got.catch(() => this.pictures.delete(key));
      this.pictures.set(key, got);
    }
    return got;
  }
  private readonly pictures = new Map<string, Promise<string>>();
  // ponytail: a worker renamed after it's listed keeps its old name here until its team changes or a reconnect.
  private teams = "";
  private firstBoard: ((rows: BoardRow[]) => void) | null = null;
  private listing: Promise<unknown> | null = null;
  private again?: boolean;
  // Other Macs' tasks listed: their names (the devices list) and each one's workspaces, asked once a Mac shows. An
  // away Mac refuses: its groups keep their ids until it's back (a relist then).
  private network() {
    const order = [
      ...new Set(
        [...this.truth.tasks, ...this.truth.rows]
          .map((t) => t.device)
          .filter((k): k is string => !!k)
      ),
    ];
    if (!order.length) {
      return;
    }
    if (!this.truth.devices) {
      this.loadDevices().catch(() => undefined);
    }
    for (const key of order) {
      this.machineSpaces(key);
    }
  }
  // Another machine's workspaces (`macSpaces`), read once a page (those kept from the last are drawn until then); its
  // tasks are drawn once they're known (network.ts machines).
  private readonly spacesRead = new Set<string>();
  machineSpaces(key: string) {
    if (this.spacesRead.has(key)) {
      return;
    }
    this.spacesRead.add(key);
    this.call("workspaces", { device: key }).then(
      (got) =>
        this.set({
          macSpaces: {
            ...this.truth.macSpaces,
            [key]: (got as Workspace[] | undefined) ?? [],
          },
        }),
      () => {
        // Refused (away, or its link still coming up): read again on its next board, its tasks meanwhile by those
        // kept. Never an empty list: that read as "none of its workspaces", and put every task of its in Zero's.
        this.spacesRead.delete(key);
      }
    );
  }
  private relist() {
    if (this.listing) {
      this.again = true;
      return;
    }
    this.listing = this.call("list", { macs: true })
      .then((tasks) => {
        this.set({ tasks: (tasks as Summary[] | undefined) ?? [] });
        return this.network();
      })
      .catch(() => undefined)
      .finally(() => {
        this.listing = null;
        // Changed again while it was asked: the list may have missed it.
        if (this.again) {
          this.again = false;
          this.relist();
        }
      });
  }
  // A message's images as this browser has them, before it's sent: zerod's copy can come before the call's answer.
  private remember(images: string[], previews: string[]) {
    for (const [n, path] of images.entries()) {
      if (previews[n]) {
        this.see(`${MESSAGE_SIDE} ${path}`, previews[n]);
      }
    }
  }
  // Kept as the newest seen; past PICTURES bytes the least recently seen go, fetched again if shown again.
  private see(key: string, url: string | undefined) {
    if (url === undefined) {
      return;
    }
    for (const gone of seeAgain(this.seen, key, url, PICTURES)) {
      this.pictures.delete(gone);
    }
  }
  // Each image as this page already has it, by side and path: fetched, or the preview it was sent with. Drawn from
  // here at once, a picture never shows its placeholder twice (and zerod's copy of a message never jumps).
  readonly seen = new Map<string, string>();

  // A pick that runs (Run) keeps its card in view.
  choose = (ask: string, option: number) => {
    const picked = this.truth.asks.find((a) => a.id === ask);
    if (picked?.kind === "run" && option === 0) {
      this.keepRun(ask);
    }
    return this.answering(ask, this.call("choose", { ask, option }), true);
  };
  // "Always run commands starting with …": the rule added to the rules as zerod has them now (configure replaces the
  // list), then the run approved. Refused, nothing is answered.
  alwaysRun = async (ask: string, rule: RunRule) => {
    await this.loadSettings();
    const rules = this.truth.settings?.runRules;
    if (rules === null) {
      throw new Error("Zero can't read your rules for commands now.");
    }
    try {
      await this.configure({
        runRules: withRunRule(rules ?? { ask: [], run: [] }, rule),
      });
    } catch (e) {
      throw new Error(`Zero couldn't keep the rule: ${errorText(e)}`, {
        cause: e,
      });
    }
    return this.choose(ask, 0);
  };
  // An answer's card goes at once (zero.guess); refused, it comes back saying why.
  private answering<T>(id: string, run: Promise<T>, held = false) {
    if (held) {
      this.held = id;
    }
    if (this.truth.answerRefused?.[id]) {
      this.set({ answerRefused: { ...this.truth.answerRefused, [id]: "" } });
    }
    const told =
      this.truth.asks.find((a) => a.id === id)?.waits === false &&
      !this.truth.ran.includes(id);
    if (told) {
      this.set({ answers: [...this.truth.answers, id] });
    }
    return run.catch((e) => {
      if (this.held === id) {
        this.held = null;
      }
      this.set({
        answerRefused: { ...this.truth.answerRefused, [id]: errorText(e) },
        answers: this.truth.answers.filter((a) => a !== id),
      });
      throw e;
    });
  }
  // The last answer: zerod holds it (state "pending") for Settings › Inbox's time before its agent gets it.
  private held: string | null = null;
  // Esc after an answer: false when there's none still held. A run's card isn't kept once it's back to waiting.
  takeBack = () => {
    const ask = this.held;
    if (
      !ask ||
      this.state.asks.find((a) => a.id === ask)?.state !== "pending"
    ) {
      return false;
    }
    this.held = null;
    this.putAway(ask);
    this.call("takeBack", { ask }).catch(() => undefined);
    return true;
  };
  cancelRun = (ask: string) => this.call("cancelRun", { ask });
  // The password for a run's sudo, to it alone; none cancels, and sudo fails.
  runPassword = (ask: string, text?: string) =>
    this.call("runPassword", text === undefined ? { ask } : { ask, text });
  private keepRun(ask: string) {
    if (!this.truth.ran.includes(ask)) {
      this.set({ ran: [...this.truth.ran, ask] });
    }
  }
  // A run's pick taken back: its card is the waiting one again.
  putAway = (ask: string) =>
    this.set({ ran: this.truth.ran.filter((id) => id !== ask) });
  answer = (ask: string, option: number, text: string) =>
    this.answering(ask, this.call("answerAsk", { ask, option, text }), true);
  reply = (ask: string, text: string) =>
    this.answering(ask, this.call("reply", { ask, text }), true);
  decide = (session: string, approval: string, choice: string) =>
    this.answering(
      approval,
      this.call("decide", { session, approval, choice })
    );
  interrupt = (session: string) => this.call("interrupt", { session });
  // An agent's models, asked for once (again after a failure). OpenCode's are an account's, the ones its key opens
  // (`signin`, else zerod's default account): asked again for another account, the last one asked kept. A zerod
  // that lists OpenCode's for no account takes no notice of `signin`.
  private readonly modelsFor: Partial<Record<Provider, string>> = {};
  models(provider: Provider, signin?: string | null) {
    const account = (provider === "opencode" && signin) || undefined;
    if (this.truth.models[provider] && this.modelsFor[provider] === account) {
      return;
    }
    this.modelsFor[provider] = account;
    const mine = () => this.modelsFor[provider] === account;
    this.set({ models: { ...this.truth.models, [provider]: asking } });
    const op =
      provider === "claude"
        ? this.call("claudeModels")
        : this.call("agentModels", { provider, signin: account });
    op.then(
      (list) =>
        mine() &&
        this.set({
          models: {
            ...this.truth.models,
            [provider]: catalogue(provider, list),
          },
        }),
      () =>
        mine() &&
        this.set({ models: { ...this.truth.models, [provider]: undefined } })
    );
  }
  // Scratchpads: a tool of pads.rs's (PROTOCOL.md), and the list kept here.
  // A pad made gets its id here (args.id); any other tool on one being made waits until it is.
  pad = (
    tool: string,
    args: Record<string, unknown> = {}
  ): Promise<unknown> => {
    if (tool === "create") {
      const id = (args.id as string | undefined) ?? shortId();
      return this.make(id, this.call("pad", { tool, args: { ...args, id } }));
    }
    const making = typeof args.pad === "string" && this.making.get(args.pad);
    return making
      ? making.then(() => this.call("pad", { tool, args }))
      : this.call("pad", { tool, args });
  };
  padsList = async () => {
    const [pads, trash] = await Promise.all([
      this.pad("list"),
      this.pad("trash"),
    ]);
    this.set({
      pads: pads as PadList,
      padTrash: (trash as { pads: PadSummary[] }).pads,
    });
  };
  // Loops (notes.rs): the list kept here; a new one goes in the workspace shown, one already made stays in its own.
  loopsList = async () =>
    this.set({
      loops: ((await this.call("loops", {})) as Loop[] | undefined) ?? [],
    });
  loop = async (name: string) => {
    await this.ready(name);
    return (await this.call("loop", { name })) as Loop;
  };
  // A new loop, empty, in the list and openable at once; refused, it goes, and the error says why.
  makeLoop = (name: string) =>
    this.make(
      name,
      this.call("saveLoop", {
        name,
        description: "",
        body: "",
        new: true,
      }) as Promise<Loop>
    );
  saveLoop = async (name: string, description: string, body: string) =>
    (await this.call("saveLoop", { name, description, body })) as Loop;
  // Out of the list at once: Loops opens the first it lists, and the `loops` event's list comes after.
  deleteLoop = async (name: string) => {
    const out = (state: State) => ({
      loops: state.loops?.filter((l) => l.name !== name),
    });
    await this.guess(out, this.request("deleteLoop", { name }));
  };
  // Later: its list, kept here and asked again as zerod says it changed; an item in full; a tool of later.rs's.
  laterList = async () =>
    this.set({
      later: ((await this.later("list")) as LaterItem[] | undefined) ?? [],
    });
  laterItem = async (item: string) => {
    await this.ready(item);
    return (await this.later("view", { item })) as LaterItem;
  };
  later = (
    tool: "list" | "view" | "save" | "edit" | "delete",
    args: Record<string, unknown> = {}
  ) => this.call("later", { tool, args });
  // A note saved: its id at once, in the list until zerod's comes; `made`, zerod's answer.
  saveNote = (note: string, artifact: string) => {
    const id = shortId();
    return {
      id,
      made: this.make(
        id,
        this.later("save", {
          id,
          note,
          artifact,
          asked: true,
        }) as Promise<LaterItem>
      ),
    };
  };
  // A task saved whole, back on the board where it was, its item done. `session`, its id: its page waits on it.
  resumeLater = async (item: string, session?: string) => {
    const run = this.call("resumeLater", { args: { item } }) as Promise<{
      session: string;
    }>;
    return (await (session ? this.make(session, run) : run)).session;
  };
  // New task's project folders, kept by zerod; a folder added, the list it answers with.
  projectFolders = async () =>
    this.set({
      projects:
        ((await this.call("projectFolders")) as Project[] | undefined) ?? [],
    });
  addProjectFolder = async (cwd: string) => {
    const projects =
      ((await this.call("addProjectFolder", { cwd })) as
        | Project[]
        | undefined) ?? [];
    this.set({ projects });
    return projects;
  };
  // The folders in `cwd` (none: the user's home), to add a project from.
  browseFolders = async (cwd?: string, device?: string) =>
    (await this.call("browseFolders", {
      ...(cwd ? { cwd } : {}),
      ...(device ? { device } : {}),
    })) as {
      path: string;
      folders: string[];
    };
  // Another model or effort: now between turns, from the next turn during one.
  switchModel = (
    session: string,
    provider: Provider,
    model: string | null,
    effort: string | null
  ) => this.call("switch", { session, provider, model, effort });
  // Mid-turn, kept for the next turn (the board's `next`, "" for none); between turns, from the agent's next start.
  setAdvisor = (session: string, advisor: string | null) =>
    this.call("setAdvisor", { session, advisor });
  setPermissions = (session: string, permissions: Permissions) =>
    this.call("setPermissions", { session, permissions });
  // Going back to a message of yours (zerod rewind.rs): what it would do, then the conversation, its folder or both.
  rewindPreview = async (session: string, message: string) =>
    (await this.call("rewindPreview", { session, message })) as RewindPreview;
  rewind = async (
    session: string,
    message: string,
    conversation: boolean,
    code: boolean,
    messages?: number
  ) =>
    (await this.call("rewind", {
      session,
      message,
      conversation,
      code,
      messages,
    })) as Rewound;
  // Just after: the folder back as `undo` kept it, the conversation back too if `conversation` (its `unrewound`).
  unrewind = (
    session: string,
    undo: string | null | undefined,
    conversation: boolean
  ) =>
    this.call("unrewind", { session, undo: undo ?? undefined, conversation });
  branch = async (session: string, message: string) =>
    (await this.call("branch", { session, message })) as Rewound;
  // The accounts, asked for again each time a task's page shows its pick (one may have been added meanwhile).
  // The branch a task's folder is on now, which may not be the one it began on (zerod's branchNow, c2a09bef). Null off a
  // repository or on no branch, and from a zerod without the op or one that refuses: nothing to offer, nothing said.
  branchNow = (session: string) =>
    this.call("branchNow", { session }).then(
      (a) => (a as { branch?: string | null } | null)?.branch || null,
      () => null
    );
  // `fresh`: after zerod said they changed, not joining a read sent before.
  signIns = async (fresh = false) =>
    this.set({
      accounts: accountsOf(
        (await (fresh
          ? this.read("signIns", true)
          : this.call("signIns"))) as Partial<Accounts>
      ),
    });
  // Signing an account in by its CLI's own flow, run by zerod: Claude's setup-token (its page; the code it shows,
  // typed here, goes to the CLI) or Codex's device code (its page and the code to type there). The token stays with
  // zerod: none of these answers carries it.
  // `label` names the account as it starts; none, zerod calls it Claude or Codex. claudeSignIn is Claude Code's
  // /login, run on zerod's machine (the login stays there), `replaces` a login signed in again as Codex's;
  // claudeToken its year-long setup-token.
  claudeSignIn = async (label?: string, replaces?: string) =>
    (await this.call("claudeSignIn", { signin: { label, replaces } })) as {
      id: string;
      page: string | null;
    };
  claudeToken = async (label?: string) =>
    (await this.call("claudeToken", { signin: { label } })) as {
      id: string;
      page: string | null;
    };
  codexDevice = async (label?: string) =>
    (await this.call("codexSignIn", { signin: { device: true, label } })) as {
      id: string;
      page: string | null;
      code: string | null;
    };
  // Codex's own browser sign-in ("Sign in with ChatGPT"): its page answers localhost:1455 on zerod's machine.
  // `replaces`: an account signed in again; once in, the new sign-in takes its place and tasks.
  codexSignIn = async (label?: string, replaces?: string) =>
    (await this.call("codexSignIn", { signin: { label, replaces } })) as {
      id: string;
      page: string | null;
    };
  // The address that page ended on, from a browser elsewhere: zerod gives it to the sign-in waiting there.
  codexCallback = (url: string) =>
    this.call("codexSignInCallback", { signin: { url } });
  signInCode = (id: string, code: string) =>
    this.call("signInCode", { signin: { id, code } });
  // An API key typed here, over the loopback bridge only (a relay refuses it).
  saveKey = (signin: {
    cli: Provider;
    label: string;
    variable?: string;
    value: string;
  }) => this.call("saveSignIn", { signin: { ...signin, kind: "apiKey" } });
  deleteSignIn = (id: string) => this.call("deleteSignIn", { signin: id });
  defaultSignIn = (cli: Provider, id: string) =>
    this.call("defaultSignIn", { signin: { cli, id } });
  // Another of its agent's accounts, between turns: the next message resumes the task as it.
  switchAccount = (session: string, signin: string) =>
    this.call("switchAccount", { session, signin });
  // The workspace shown, kept in this browser (zerod has no such setting: the Mac keeps its own too).
  showWorkspace = (id: string) => {
    localStorage.setItem("zero.currentWorkspace", id);
    this.set({ workspace: id });
  };
  // A workspace made, its id from its name, shown at once; `made`, zerod's answer.
  makeWorkspace = (workspace: {
    name: string;
    glyph: string;
    color: string;
  }) => {
    const id = workspaceId(
      workspace.name,
      this.state.workspaces.map((w) => w.id)
    );
    return {
      id,
      made: this.make(
        id,
        this.call("saveWorkspace", {
          new: true,
          workspace: { ...workspace, id },
        }) as Promise<Workspace>
      ),
    };
  };
  // A workspace changed; removed (its tasks go back to Zero); put in
  // the user's order. zerod sends `workspaces` after each, and the list is asked again.
  saveWorkspace = async (workspace: Partial<Workspace> & { name: string }) =>
    (await this.call("saveWorkspace", {
      workspace: { id: "", glyph: "", color: "", ...workspace },
    })) as Workspace;
  deleteWorkspace = (id: string) =>
    this.call("deleteWorkspace", { workspace: id });
  reorderWorkspaces = async (order: string[]) =>
    (await this.call("reorderWorkspaces", { order })) as Workspace[];
  // A task moved to another workspace (a `placed` change follows).
  placeInWorkspace = (session: string, workspace: string) =>
    this.call("placeInWorkspace", { session, workspace });
  // Out of the list, its workers with it; back from the archive with them.
  // A task renamed, shown at once. `label` sets the ticket too: its current one read from zerod first (the page's copy
  // may be older), so it stays.
  rename = (session: string, label: string) =>
    this.guess(
      (state) => named(state, session, label),
      (async () => {
        const { conversation } = (await this.call("recent", {
          session,
        })) as { conversation: { ticket?: string | null } };
        await this.request("label", {
          session,
          label,
          ticket: conversation.ticket ?? null,
        });
      })()
    );
  archive = (session: string) => this.call("archive", { session });
  fail = (failure: string | null) => this.set({ failure });
  // Archived tasks, read when All tasks' archived page asks; unarchived, out of it at once (zerod sends no event for it).
  loadArchived = async () =>
    this.set({
      archived: ((await this.call("archived")) as Archived[] | undefined) ?? [],
    });
  unarchive = async (session: string) => {
    const out = (state: State) => ({
      archived: state.archived?.filter((a) => a.id !== session),
    });
    await this.guess(out, this.request("unarchive", { session }));
  };
  removeProjectFolder = async (cwd: string) => {
    const projects =
      ((await this.call("removeProjectFolder", { cwd })) as
        | Project[]
        | undefined) ?? [];
    this.set({ projects });
    return projects;
  };

  // zerod's settings, read again after each change (zerod sends no event for them).
  // zerod answers ops side by side: a read sent before a change can answer after the read that follows it, so only the
  // latest read is kept.
  private settingsRead = 0;
  loadSettings = async () => {
    this.settingsRead += 1;
    const read = this.settingsRead;
    const settings =
      ((await this.call("settings")) as ZeroSettings | undefined) ?? {};
    if (read === this.settingsRead) {
      this.set({ settings });
    }
  };
  // Only what changed: zerod keeps every field not given. The write switches are kept apart by zerod, set the same way.
  configure = async (change: SettingsChange) => {
    await this.guess(
      (state) => ({
        settings: { ...state.settings, ...change } as ZeroSettings,
      }),
      this.request("configure", change)
    );
    await this.loadSettings();
  };
  // The models the user added, the whole list (configure replaces it).
  setModels = (models: CustomModel[]) => this.configure({ models });
  // MCP servers, without their values; one saved (no id: zerod makes one from its name), removed, or started again in
  // the running tasks that have it. zerod sends `mcp` after a save or a removal.
  loadMcpServers = async () =>
    this.set({
      mcpServers:
        ((await this.call("mcpServers")) as McpServer[] | undefined) ?? [],
    });
  // What Zero knows of the server's sign-in is its own to say: not sent back.
  saveMcpServer = async ({
    signedIn: _,
    waiting: __,
    notNow: ___,
    ...server
  }: McpServer) => (await this.call("saveMcpServer", { server })) as McpServer;
  deleteMcpServer = (id: string) =>
    this.call("deleteMcpServer", { server: id });
  reloadMcpServer = (id: string) =>
    this.call("reloadMcpServer", { server: id });
  // Connections: who each is connected as. Linear's page to connect at (its OAuth); Slack's token pasted here, over
  // zerod's own bridge only (a relay refuses it). Each answers the connections as they are after it.
  private readonly connections = async (
    op: string,
    fields: Record<string, unknown> = {}
  ) => {
    const integrations = (await this.call(op, fields)) as Integrations;
    this.set({ integrations });
    return integrations;
  };
  loadIntegrations = () => this.connections("integrations");
  connectLinear = async () =>
    ((await this.call("connectLinear")) as { url: string }).url;
  disconnectLinear = () => this.connections("disconnectLinear");
  connectSlack = (token: string) => this.connections("connectSlack", { token });
  disconnectSlack = (team: string) =>
    this.connections("disconnectSlack", { team });
  refreshSlack = () => this.connections("refreshSlack");

  // Devices: the browsers and phones paired, one removed (this browser's own pairing ends with it), and a link for one
  // more browser, for 5 minutes (only through a relay).
  // Linking another zerod as a Mac (PROTOCOL.md), its fields under `args`.
  macLink = () =>
    this.call("pairCode", { args: { kind: "mac" } }) as Promise<MacLink>;
  takeMacLink = (link: string) =>
    this.call("pairWith", { args: { link } }) as Promise<{
      pairing: string;
      check: string;
      name: string;
      shares?: string[];
    }>;
  // Answers once both pages said, or refused (either cancelled, or 5 minutes).
  confirmMac = (id: string, ok: boolean) =>
    this.call("pairConfirm", { args: { pairing: id, ok } });
  loadMacPairings = async () =>
    this.set({
      macPairings:
        ((await this.call("tunnel")) as { pairings?: MacPairing[] } | undefined)
          ?.pairings ?? [],
    });
  loadFollowing = async (session: string) => {
    const list =
      ((await this.call("following", { session })) as Followed[] | undefined) ??
      [];
    this.set({ follows: { ...this.truth.follows, [session]: list } });
  };
  loadDevices = async () => {
    const devices =
      ((await this.call("devices")) as Device[] | undefined) ?? [];
    this.set({ devices });
    if (this.relay) {
      await keepLinked(devices);
    }
  };
  // A zerod without terminals (Zero before the standalone) refuses the op: none open, nothing shown.
  loadTerminals = async () => {
    const listed = (await this.call("terminals").catch(() => null)) as {
      open?: OpenTerminal[];
      waiting?: OpenTerminal[];
    } | null;
    this.set({
      terminals: listed?.open ?? [],
      terminalsWaiting: listed?.waiting ?? [],
    });
  };
  // The terminal page's output and its end (terminalOutput, terminalEnded): this connection's alone, never stored.
  private readonly terminalHears = new Set<(message: TerminalEvent) => void>();
  hearTerminal = (hear: (message: TerminalEvent) => void) => {
    this.terminalHears.add(hear);
    return () => this.terminalHears.delete(hear);
  };
  // zerod answers whether the removed device could know this Mac's Secret Key (it joined with it): then it can join
  // again with it, and the page says to set a new one. An older zerod answers null: none said.
  removeDevice = async (key: string) =>
    ((await this.call("removeDevice", { key })) as { knewKey?: boolean } | null)
      ?.knewKey === true;
  // Over a relay, only this browser (`you`); on the loopback bridge, any browser or phone.
  renameDevice = (key: string, name: string) =>
    this.call("renameDevice", { key, name });
  // A Mac's SSH host for its tasks opened here; empty clears it.
  deviceSsh = (key: string, name: string) =>
    this.call("deviceSsh", { key, name });
  pairBrowser = async () => (await this.call("pairBrowser")) as PairLink;
  // A link for Chrome's Zero extension, made only on the page on zerod's own machine: it finds zerod at
  // this page's port (`local`), on loopback.
  extensionLink = async () => {
    const made = (await this.call("pairExtension")) as MacLink;
    return { ...made, link: `${made.link}&local=${location.port}` };
  };
  // Git: who a login is on GitHub, and whether it can push (a check's title).
  gitAccount = async (login: string) =>
    (await this.call("gitAccount", { args: { login } })) as {
      login: string;
      name?: string | null;
      email?: string | null;
    };
  gitCheck = async (login: string) =>
    ((await this.call("gitCheck", { args: { login } })) as { title: string })
      .title;
  // A remote MCP server's sign-in page: Claude Code hears its answer on zerod's machine only.
  mcpSignIn = async (server: string) =>
    ((await this.call("mcpSignIn", { args: { server } })) as { page: string })
      .page;
  // Accounts: each account's usage read again now (a signins event follows), and its turns by the hour.
  readUsage = () => this.call("readUsage");
  // The Claude logins the user refused zerod in macOS's Keychain question, asked for again (once a minute at most).
  readClaudeLogins = () => this.call("readClaudeLogins");
  accountActivity = async () =>
    (await this.call("accountActivity")) as ActivityAnswer;
  // zerod starts again on the same port; this page's connection closes and connects again.
  restart = () => this.call("restart");
}

// What zerod sends this page (PROTOCOL.md, Events): an event by its name, else the answer to an op by its id.
type Message =
  | { event: "challenge"; challenge: string }
  | {
      event:
        | "authed"
        | "signins"
        | "later"
        | "mcp"
        | "devices"
        | "browsers"
        | "following"
        | "pads"
        | "loops"
        | "workspaces"
        | "terminals";
    }
  | TerminalEvent
  | { event: "limited"; text?: string }
  | { event: "damaged"; error?: string }
  | { event: "closed"; why?: string }
  | { event: "refused"; error?: string }
  | { event: "forgot"; mac?: string }
  | { event: "board"; rows?: BoardRow[] }
  | { event: "uses"; tasks?: Record<string, Uses> }
  | { event: "left"; tasks?: Record<string, Left> }
  | ({ event: "device" } & DeviceNotice)
  | { event: "session"; conversation: Conversation; earlier?: number }
  | { event: "summary"; conversation: Summary }
  | { event: "change"; session: string; seq: number; change: Change }
  | { event: "asks"; asks?: Ask[] }
  | { event: "ask"; ask: Ask }
  | { event: "removed"; ask: string }
  | { event: "files"; session: string; paths?: string[] }
  | { event: "output"; ask: string; chunk: string };
export type TerminalEvent =
  | { event: "terminalOutput"; at: number; data: string }
  | { event: "terminalEnded"; why: string; code?: number | null };
export interface OpenTerminal {
  key: string;
  name: string;
  since: number;
}
interface Reply {
  error?: string;
  event?: undefined;
  id: number;
  ok: boolean;
  result?: unknown;
}
// One change to a conversation (model.rs Change), as apply takes it.
export type Change =
  | { type: "usage"; usage: TaskUsage | null }
  | { type: "failed"; failure?: Failure | null }
  | { type: "stalled"; reason?: string | null; command?: string | null }
  | { type: "title"; title: string | null }
  | { type: "named"; label: string | null; ticket?: string | null }
  | { type: "place"; place: string | null }
  | { type: "moved"; cwd: string }
  | { type: "attribute"; name: string; value?: string | null }
  | { type: "placed"; workspace: string | null }
  | {
      type: "thread";
      thread: string | null;
      model?: string | null;
      effort?: string | null;
    }
  | { type: "terminal"; terminal?: Conversation["terminal"] }
  | {
      type: "switched";
      provider: Provider;
      model?: string | null;
      effort?: string | null;
    }
  | { type: "permitted"; permissions: Permissions }
  | { type: "signedIn"; signin: string | null }
  | { type: "advised"; advisor?: string | null }
  | { type: "rewound"; before: string }
  | { type: "unrewound" | "archived" }
  | { type: "status"; status: SessionStatus }
  | { type: "approval"; approval: Approval }
  | { type: "resolved"; approval: string }
  | { type: "issue"; issue: Issue }
  | { type: "item"; item: Item }
  | { type: "delta"; item: string; text: string };

// A change as zerod's model applies it (ZeroCore's Conversation.apply), for what the web shows.
export function apply(c: Conversation, change: Change): Conversation {
  switch (change.type) {
    case "usage":
      return { ...c, usage: change.usage };
    case "failed":
      return { ...c, failure: change.failure ?? null };
    case "stalled":
      return {
        ...c,
        stalled: change.reason ?? null,
        stuck: change.command ?? null,
      };
    case "title":
      return { ...c, title: change.title };
    case "named":
      return { ...c, label: change.label, ticket: change.ticket };
    case "place":
      return { ...c, place: change.place };
    // Moved out of its own folder into a project (Move to project): it works there from its next start.
    case "moved":
      return { ...c, cwd: change.cwd };
    case "attribute": {
      const { [change.name]: _, ...rest } = c.attributes ?? {};
      return {
        ...c,
        attributes:
          change.value === null || change.value === undefined
            ? rest
            : { ...rest, [change.name]: change.value },
      };
    }
    case "placed":
      return { ...c, workspace: change.workspace };
    // The model and effort only when the thread says which.
    case "thread":
      return {
        ...c,
        thread: change.thread,
        model: change.model ?? c.model,
        effort: change.effort ?? c.effort,
      };
    case "terminal":
      return { ...c, terminal: change.terminal ?? null };
    case "switched":
      return {
        ...c,
        provider: change.provider,
        model: change.model,
        effort: change.effort,
      };
    case "permitted":
      return { ...c, permissions: change.permissions };
    case "signedIn":
      return { ...c, signin: change.signin };
    case "advised":
      return { ...c, advisor: change.advisor ?? null };
    // As zerod's rewind_to: the message and what followed go, and what waited on the turn.
    case "rewound": {
      const at = c.items.findIndex((i) => i.id === change.before);
      return at < 0 ? c : { ...c, items: c.items.slice(0, at), approvals: [] };
    }
    case "status":
      return { ...c, status: change.status };
    case "approval": {
      const { approval } = change;
      return {
        ...c,
        approvals: [
          ...c.approvals.filter((a) => a.id !== approval.id),
          approval,
        ],
      };
    }
    case "resolved":
      return {
        ...c,
        approvals: c.approvals.filter((a) => a.id !== change.approval),
      };
    case "issue": {
      const { issue } = change;
      return {
        ...c,
        issues: [
          ...(c.issues ?? []).filter((i) => i.ticket !== issue.ticket),
          issue,
        ],
      };
    }
    case "item": {
      const { item } = change;
      const at = c.items.findIndex((i) => i.id === item.id);
      const items =
        at < 0
          ? [...c.items, item]
          : c.items.map((i, n) => (n === at ? item : i));
      return { ...c, items };
    }
    case "delta": {
      const items = c.items.map((i) => {
        if (i.id !== change.item) {
          return i;
        }
        const k = i.kind;
        if (k.type === "command") {
          return { ...i, kind: { ...k, output: k.output + change.text } };
        }
        if ("text" in k) {
          return {
            ...i,
            kind: { ...k, text: k.text + change.text } as ItemKind,
          };
        }
        return i;
      });
      return { ...c, items };
    }
    default:
      return c;
  }
}

// How long summary events gather before the list takes them, in ms.
export const SUMMARIES = 250;
// zerod's first page of a conversation (server.rs RECENT), what a task left keeps.
const RECENT = 40;
// A conversation held across a new link (relinked): no count zerod's answers or changes are compared with. A new
// task's drawing has its own, -2.
const UNCOUNTED = -1;
// A change not drawn as it came, and why: in the console, to read after the fact (which task, its seq, the page's).
const untaken = (
  session: string,
  seq: number,
  held: number | null,
  why: string
) => console.info("zero: change not taken", { session, seq, held, why });
// The last change streamed in, across every conversation (Conversation `step`).
let stepped = 0;
// The tasks left lately whose newest page stays, for a page drawn at once when opened again (40 items each).
const LATELY = 8;
// The pictures this page keeps, in characters of their data URLs (a byte each): 50 MB.
const PICTURES = 50_000_000;

// `key` set to `url` as the newest in `seen` (a Map keeps the order things went in); the oldest dropped while the
// whole is over `cap` characters, the newest always kept. The keys dropped.
export function seeAgain(
  seen: Map<string, string>,
  key: string,
  url: string,
  cap: number
) {
  seen.delete(key);
  seen.set(key, url);
  let size = 0;
  for (const v of seen.values()) {
    size += v.length;
  }
  const gone: string[] = [];
  for (const [k, v] of seen) {
    if (size <= cap || k === key) {
      break;
    }
    seen.delete(k);
    size -= v.length;
    gone.push(k);
  }
  return gone;
}

// An upload's part, as zerod takes them.
const PART = 192_512;
// An upload's parts in flight at once, and how many times a part is sent before the upload fails.
export const UPLOAD = { flight: 4, tries: 6 };
// What upload() is told: how far it got, and Remove.
export interface UploadWatch {
  progress?: (share: number) => void;
  signal?: AbortSignal;
}
// Each file's upload so far, by the file: the same file sent again (Retry) sends only its parts not yet answered.
const sending = new WeakMap<
  File,
  { device: string | null; upload: string; done: Set<number> }
>();
// A message's image, fetched at this side: 200 px high at 1.6 times as wide, at 2x.
export const MESSAGE_SIDE = 640;

// The task an ask belongs to, as zerod says it: its agent's ref, else the id after `zerod-` in its name. Never its
// session: that one is the asker's own word, and a card is drawn under the task this names.
// Another Mac's ask: the same, with the ask's "@<that Mac>".
export const askTask = (ask: Ask) => {
  const id = ask.agent.ref || ask.agent.name.replace(ZEROD, "");
  const mac =
    ask.device && ask.id.includes("@")
      ? ask.id.slice(ask.id.lastIndexOf("@"))
      : "";
  return id && mac && !id.includes("@") ? `${id}${mac}` : id;
};
// An ask that waits on the user's answer: not a note or a message, which only tell.
// A run under way, or one picked here and about to start: its card shows its output. Ended (ran, failed, stopped,
// timed out, lost), it's final and leaves at once, as on the Mac (DockSlot: `!state.isFinal`); its step in the
// conversation says how it ended.
export const showsRun = (ask: Ask, ran: string[]) =>
  ask.kind === "run" &&
  (ask.state === "running" ||
    (ask.state === "pending" && ran.includes(ask.id)));
export const waiting = (ask: Ask) =>
  ask.state === "waiting" && ask.kind !== "note" && ask.kind !== "message";
// What the Inbox lists and counts, one source for both (the Mac counts every ask not yet final): the waiting ones and
// the runs still showing.
export const inInbox = (ask: Ask, ran: string[]) =>
  waiting(ask) || showsRun(ask, ran);
// How many asks the Inbox holds: the rail's dot and the sidebar's count.
export const useInboxCount = () =>
  useZero((s) => s.asks.filter((a) => inInbox(a, s.ran)).length);

export const zero = new Zero();

// A hot update would make a second Zero that nothing connects, and every page it re-imports would read that one:
// skeletons for good, no line saying why. The page loads again instead. The server's own copy (SSR) has no page.
if (import.meta.hot && typeof window !== "undefined") {
  import.meta.hot.accept(() => location.reload());
}
// What a failed call says: zero.call rejects with zerod's error.
export const errorText = (e: unknown) =>
  e instanceof Error ? e.message : String(e);

export function useZero<T>(pick: (state: State) => T): T {
  return useSyncExternalStore(
    zero.subscribe,
    () => pick(zero.state),
    () => pick(zero.state)
  );
}

// A lead's workers, a row each under it, oldest first (an id starts with its start time).
// A task's queue as its strip shows it: zerod's (on its row, or its lead's), then what was queued here since.
// None the conversation has already (zerod sent it on, its item keeps the id as `sent`).
export function queueOf(
  state: Pick<State, "rows" | "queuing" | "steering">,
  session: string,
  items: Item[] = []
) {
  const row =
    state.rows.find((r) => r.session === session) ??
    state.rows.flatMap((r) => r.team ?? []).find((m) => m.session === session);
  const board = row?.queued ?? [];
  const echoes = state.queuing.filter(
    (q) => q.session === session && !board.some((b) => b.id === q.id)
  );
  const sent = new Set(
    items.map((i) => (i.kind.type === "user" ? i.kind.sent : undefined))
  );
  return {
    queued: [...board, ...echoes].filter(
      (q) => !(state.steering.includes(q.id) || sent.has(q.id))
    ),
    held: !!row?.held,
  };
}

// Its workers and theirs: what goes with it when it's archived.
export const teamOf = (tasks: Summary[], lead: string): Summary[] =>
  tasks
    .filter((t) => t.parent === lead)
    .flatMap((t) => [t, ...teamOf(tasks, t.id)]);

// A task's workers as the user dragged them (`order`: their workspace's `tasks`); one never dragged after them, oldest
// first.
export function workersOf(
  tasks: Summary[],
  lead: string,
  order: string[] = []
): Summary[] {
  const place = (t: Summary) => {
    const at = order.indexOf(t.id);
    return at < 0 ? order.length : at;
  };
  return tasks
    .filter((t) => t.parent === lead)
    .sort((a, b) => place(a) - place(b) || (a.id < b.id ? -1 : 1));
}

// Where a task sits in the sidebar: the lead whose row it's under, and the worker rows from that lead's down to it
// (shown though folded, so its own row shows). None for a lead.
export function placeOf(
  tasks: Summary[],
  id: string
): { lead: string; path: string[] } | null {
  const parent = (of: string) => tasks.find((t) => t.id === of)?.parent;
  const path = [id];
  for (
    let lead = parent(id), steps = 0;
    lead && steps < 50;
    lead = parent(lead), steps += 1
  ) {
    if (!parent(lead)) {
      return { lead, path };
    }
    path.unshift(lead);
  }
  return null;
}

// A task's name without its items: its label, else its title, else its folder's last part (PROTOCOL.md, Shapes).
// A task's workspace as this machine knows it: one it has no such workspace for (moved here from another) is in Zero's.
export const knownSpace = (
  id: string | null | undefined,
  workspaces: Workspace[]
) => (id && workspaces.some((w) => w.id === id) ? id : "zero");

export const nameOf = (task: Summary) =>
  task.label || task.title || task.cwd.split("/").filter(Boolean).pop() || "";
// A task by its id, as the Inbox's Agents list names it: its row's title, else its name, else "A task" (put away).
export function taskName(
  id: string,
  rows: BoardRow[],
  tasks: Summary[],
  fallback = "A task"
) {
  const listed = tasks.find((t) => t.id === id);
  return (
    rows.find((r) => r.session === id)?.task ??
    (listed ? nameOf(listed) : fallback)
  );
}

// Each lead and its team, as one string: changed, who leads whom changed.
const teamsOf = (rows: BoardRow[]) =>
  rows
    .map(
      (r) =>
        `${r.session}:${(r.team ?? [])
          .map((m) => m.session)
          .sort()
          .join(",")}`
    )
    .sort()
    .join(" ");

// The checks' switch, in a dev build only: the page acts as one through a relay (its gates and read-only cards) while it
// still talks to the mock over /ws. A production build drops it.
const checksRelayed = () =>
  import.meta.env.DEV && localStorage.getItem("zero.checks.relayed") === "1";
