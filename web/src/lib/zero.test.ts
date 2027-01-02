import { expect, test } from "bun:test";
import { sleep } from "bun";
import {
  apply,
  archivedWhileOpen,
  type BoardRow,
  backoff,
  inInbox,
  linkFailed,
  linkLost,
  linkWord,
  lostLine,
  lostTip,
  lostWords,
  markWaits,
  onAnotherLine,
  SUMMARIES,
  sessionId,
  shortId,
  showsRun,
  WAIT,
  workspaceId,
  zero,
} from "./zero";

const ABCDEFGHIJKMNPQRSTUVWXYZ = /^[abcdefghijkmnpqrstuvwxyz23456789]{6}$/u;
const WORKSPACE_ID = /^[a-z2-9]{6}$/u;

// What the page sends zerod: the ops and their fields, as the socket gets them.
test("the advisor is in the start request and in setAdvisor", async () => {
  const sent: [string, Record<string, unknown>][] = [];
  zero.call = (op, fields = {}) => {
    sent.push([op, fields]);
    return Promise.resolve(op === "start" ? { session: "s1" } : null);
  };
  const { id, started } = zero.startTask("Hi", null, "claude", {
    model: "opus",
    advisor: "fable",
    permissions: "auto",
  });
  expect(await started).toBe("s1");
  await zero.setAdvisor("s1", "opus");
  await zero.setAdvisor("s1", null);
  expect(sent[0]).toEqual([
    "start",
    {
      provider: "claude",
      prompt: "Hi",
      workspace: undefined,
      model: "opus",
      advisor: "fable",
      permissions: "auto",
      images: [],
      newSession: id,
    },
  ]);
  expect(sent.slice(1)).toEqual([
    ["setAdvisor", { session: "s1", advisor: "opus" }],
    ["setAdvisor", { session: "s1", advisor: null }],
  ]);
});

// A task's follows, kept by task: a details pane opened again draws its Links at once, then reads them again.
test("a task's follows are kept in the store, each read replacing the last", async () => {
  const lists = [
    [{ topic: "github:pr:1" }],
    [{ topic: "github:pr:1" }, { topic: "slack:C1" }],
  ];
  zero.call = async (op, fields = {}) =>
    op === "following" && fields.session === "s1" ? lists.shift() : [];
  await zero.loadFollowing("s1");
  expect(zero.state.follows?.s1).toEqual([{ topic: "github:pr:1" }] as never);
  await zero.loadFollowing("s2");
  await zero.loadFollowing("s1");
  expect(zero.state.follows?.s1?.map((f) => f.topic)).toEqual([
    "github:pr:1",
    "slack:C1",
  ]);
  expect(zero.state.follows?.s2).toEqual([]);
});

// Optimistic changes (zero.guess): shown at once, undone on a refusal, and nothing jumps when zerod's word lands.
const truth = (change: Record<string, unknown>) =>
  (zero as unknown as { set: (c: Record<string, unknown>) => void }).set(
    change
  );
const lead = (task: string, own: BoardRow["state"] = "idle"): BoardRow => ({
  session: "s1",
  task,
  state: own,
  own,
  asks: [],
});
function answers() {
  const pending: {
    resolve: (v: unknown) => void;
    reject: (e: Error) => void;
  }[] = [];
  // The tests above put their own `call` on it: the class's again, which guesses.
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
  // A guess an earlier test left waiting would sit over this one's state.
  (zero as unknown as { guesses: unknown[] }).guesses = [];
  zero.request = () =>
    new Promise((resolve, reject) => pending.push({ resolve, reject }));
  return pending;
}

test("a guess shows at once; answered, it stays until zerod's row lands, in either order", async () => {
  truth({
    rows: [lead("Old")],
    tasks: [{ id: "s1", provider: "claude", cwd: "/", label: "Old" }],
  });
  let pending = answers();
  const seen: string[] = [];
  const off = zero.subscribe(() => seen.push(zero.state.rows[0]?.task));
  const renamed = zero.call("label", { session: "s1", label: "New" });
  expect(zero.state.rows[0].task).toBe("New");
  expect(zero.state.tasks[0].label).toBe("New");
  // The reply first, then the row.
  pending[0].resolve(null);
  await renamed;
  expect(zero.state.rows[0].task).toBe("New");
  truth({ rows: [lead("New")] });
  // The row first, then the reply.
  pending = answers();
  const again = zero.call("label", { session: "s1", label: "Newer" });
  truth({ rows: [lead("Newer")] });
  pending[0].resolve(null);
  await again;
  truth({ rows: [lead("Newer")] });
  off();
  expect(seen.filter((t, i) => t !== seen[i - 1])).toEqual(["New", "Newer"]);
});

test("a refused guess is undone and the refusal passed on", async () => {
  truth({ rows: [lead("Old")] });
  const pending = answers();
  const paused = zero.call("pause", { sessions: ["s1"] });
  expect(zero.state.rows[0].own).toBe("paused");
  pending[0].reject(new Error("No such task"));
  await expect(paused).rejects.toThrow("No such task");
  expect(zero.state.rows[0].own).toBe("idle");
});

test("zerod's own changes while a guess waits stay its own: a refusal undoes the guess alone", async () => {
  truth({ rows: [lead("Old")] });
  const pending = answers();
  const renamed = zero.call("label", { session: "s1", label: "New" });
  const status = zero.call("setStatus", { session: "s1", state: "done" });
  // zerod's board while both wait: the page shows the guesses over it.
  truth({ rows: [{ ...lead("Old"), now: "Reading" }] });
  expect(zero.state.rows[0]).toMatchObject({
    task: "New",
    own: "done",
    now: "Reading",
  });
  pending[0].reject(new Error("refused"));
  await expect(renamed).rejects.toThrow();
  expect(zero.state.rows[0]).toMatchObject({
    task: "Old",
    own: "done",
    now: "Reading",
  });
  pending[1].resolve(null);
  await status;
  truth({ rows: [{ ...lead("Old", "done"), now: "Reading" }] });
  expect(zero.state.rows[0]).toMatchObject({ task: "Old", own: "done" });
});

test("a worker paused on its lead's row; archived, a task and its workers leave the board", () => {
  truth({
    rows: [{ ...lead("Lead"), team: [{ session: "w1", state: "working" }] }],
    tasks: [
      { id: "s1", provider: "claude", cwd: "/" },
      { id: "w1", provider: "claude", cwd: "/", parent: "s1" },
    ],
  });
  answers();
  zero.call("pause", { sessions: ["w1"] });
  expect(zero.state.rows[0].team?.[0].state).toBe("paused");
  zero.call("archive", { session: "s1" });
  expect(zero.state.rows).toEqual([]);
  expect(zero.state.tasks).toEqual([]);
});

test("Settings', Later's, loops' and pads' changes show at once", () => {
  truth({
    workspaces: [
      { id: "w1", name: "Old" },
      { id: "w2", name: "Two" },
    ],
    later: [
      {
        id: "l1",
        note: "N",
        links: [],
        files: [],
        created: 0,
        done: false,
        suggested: false,
        link: "",
      },
    ],
    loops: [
      {
        name: "ship",
        description: "Old",
        body: "",
        workspace: "zero",
        children: [],
        uses: [],
      },
    ],
    settings: { takeBack: 2 },
    pads: {
      pads: [
        {
          id: "p1",
          title: "Old",
          folder: "",
          link: "",
          updated: 0,
          workspace: "zero",
        },
      ],
      folders: ["Saved"],
    },
  });
  answers();
  zero.saveWorkspace({ id: "w1", name: "New" });
  zero.reorderWorkspaces(["w2", "w1"]);
  zero.later("edit", { item: "l1", done: true });
  zero.saveLoop("ship", "New", "Body");
  zero.configure({ takeBack: 5 });
  expect(zero.state.workspaces.map((w) => w.name)).toEqual(["Two", "New"]);
  expect(zero.state.later?.[0].done).toBe(true);
  expect(zero.state.loops?.[0].description).toBe("New");
  expect(zero.state.settings?.takeBack).toBe(5);
  zero.pad("rename", { pad: "p1", title: "New" });
  zero.pad("move", { pad: "p1", folder: "Saved" });
  expect(zero.state.pads?.pads[0]).toMatchObject({
    title: "New",
    folder: "Saved",
  });
});

test("an answered rename stays though zerod's other news lands before its row", async () => {
  truth({
    rows: [lead("Old")],
    tasks: [{ id: "s1", provider: "claude", cwd: "/", label: "Old" }],
  });
  const pending = answers();
  const renamed = zero.call("label", { session: "s1", label: "New" });
  pending[0].resolve(null);
  await renamed;
  // A streamed item of another task, then zerod's board: the list isn't read again.
  truth({ conversations: {} });
  expect(zero.state.rows[0].task).toBe("New");
  truth({ rows: [lead("New")] });
  expect(zero.state.tasks[0].label).toBe("New");
});

test("a status shows where zerod shows it: Done waits behind a running turn", () => {
  truth({
    rows: [
      lead("Busy", "working"),
      { ...lead("Quiet", "answered"), session: "s2" },
    ],
  });
  answers();
  zero.call("setStatus", { session: "s1", state: "done" });
  zero.call("setStatus", { session: "s2", state: "done" });
  expect(zero.state.rows.map((r) => r.own)).toEqual(["working", "done"]);
});

test("a status shows at once unless zerod keeps it back, and then it says why", () => {
  const rows: BoardRow[] = [
    { ...lead("Handed", "handed"), session: "h" },
    {
      ...lead("Asked", "needsYou"),
      session: "a",
      asks: [{ id: "q", title: "Which?" }],
    },
    { ...lead("Ended asking", "needsYou"), session: "e" },
    { ...lead("Paused", "paused"), session: "p" },
    {
      ...lead("Busy", "working"),
      session: "w",
      team: [{ session: "m", state: "working" as const }],
    },
  ];
  truth({ rows });
  answers();
  for (const id of ["h", "a", "e", "p"]) {
    zero.call("setStatus", { session: id, state: "done" });
  }
  zero.call("setStatus", { session: "w", state: "waiting" });
  zero.call("setStatus", { session: "m", state: "blocked" });
  expect(zero.state.rows.map((r) => r.own)).toEqual([
    "done",
    "needsYou",
    "done",
    "paused",
    "waiting",
  ]);
  expect(zero.state.rows[4].team?.[0].state).toBe("blocked");
  expect([
    markWaits(rows, "a", "done"),
    markWaits(rows, "p", "waiting"),
    markWaits(rows, "w", "done"),
    markWaits(rows, "w", "blocked"),
  ]).toEqual([
    "Answer what it asks first",
    "Resume it first",
    "Not while it works: stop it first",
    null,
  ]);
});

test("an answer, a stop, a pick of model or permissions and a queued message's removal show at once", async () => {
  const ask = {
    id: "q1",
    kind: "choice",
    title: "Which?",
    body: "",
    options: ["A", "B"],
    state: "waiting",
    output: "",
    agent: { name: "zerod-s1", host: "mac" },
    createdAt: "",
  };
  const conversation = (status: string) => ({
    id: "s1",
    provider: "claude",
    cwd: "/",
    status,
    items: [],
    seq: 0,
    approvals: [{ id: "p1" }],
    model: "opus",
  });
  truth({
    asks: [ask],
    conversations: {
      s1: conversation("idle"),
      s2: { ...conversation("working"), id: "s2" },
    },
    rows: [
      {
        ...lead("Lead"),
        queued: [{ id: "m1", text: "Then this" }],
        held: true,
      },
      { ...lead("Busy", "working"), session: "s2" },
    ],
    queuing: [],
  } as never);
  const pending = answers();
  const chosen = zero.choose("q1", 1);
  expect(zero.state.asks[0].state).toBe("pending");
  zero.decide("s1", "p1", "allow");
  expect(zero.state.conversations.s1.approvals).toEqual([]);
  zero.switchModel("s1", "claude", "sonnet", null);
  zero.switchModel("s2", "claude", "sonnet", null);
  zero.setPermissions("s2", "unrestricted");
  expect(zero.state.conversations.s1.model).toBe("sonnet");
  expect(zero.state.conversations.s2.model).toBe("opus");
  expect(zero.state.rows[1].next).toMatchObject({
    model: "sonnet",
    permissions: "unrestricted",
  });
  // Another agent picked takes the task over: its model, not the old agent's; an effort alone changes neither.
  zero.switchModel("s1", "codex", null, "high");
  expect(zero.state.conversations.s1).toMatchObject({
    provider: "codex",
    model: null,
    effort: "high",
  });
  zero.switchModel("s1", "codex", null, "low");
  expect(zero.state.conversations.s1).toMatchObject({
    provider: "codex",
    model: null,
    effort: "low",
  });
  zero.interrupt("s2");
  expect(zero.state.conversations.s2.status).toBe("idle");
  zero.unqueue("s1", "m1");
  zero.release("s1");
  expect(zero.state.rows[0]).toMatchObject({ queued: [], held: false });
  // Refused: the card comes back, saying why.
  pending[0].reject(new Error("It expired"));
  await expect(chosen).rejects.toThrow();
  expect(zero.state.asks[0].state).toBe("waiting");
  expect(zero.state.answerRefused?.q1).toBe("It expired");
});

test("an answer to an ask that doesn't wait: its line from the click, until Zero's message on it is in", () => {
  truth({
    asks: [
      {
        id: "q1",
        kind: "choice",
        title: "Which?",
        body: "",
        options: ["A", "B"],
        state: "waiting",
        waits: false,
        agent: { name: "zerod-s1" },
      },
    ],
    conversations: {
      s1: {
        id: "s1",
        provider: "claude",
        cwd: "/",
        status: "idle",
        items: [],
        seq: 0,
      },
    },
    answers: [],
    ran: [],
  } as never);
  answers();
  zero.choose("q1", 1);
  expect(zero.state.asks[0]).toMatchObject({ state: "pending", answer: "B" });
  expect(zero.state.answers).toEqual(["q1"]);
  (zero as unknown as { event: (m: Record<string, unknown>) => void }).event({
    event: "change",
    session: "s1",
    seq: 1,
    change: {
      type: "item",
      item: {
        id: "g1",
        status: "done",
        kind: {
          type: "user",
          text: '<!-- from: zero -->\nThe user answered your ask q1 ("Which?"): B',
        },
      },
    },
  });
  expect(zero.state.answers).toEqual([]);
});

test("a pad to the trash and back, at once", () => {
  const pad = {
    id: "p1",
    title: "Notes",
    folder: "",
    link: "",
    updated: 0,
    workspace: "zero",
  };
  truth({ pads: { pads: [pad], folders: [] }, padTrash: [] });
  answers();
  zero.pad("delete", { pad: "p1" });
  expect(zero.state.pads?.pads).toEqual([]);
  expect(zero.state.padTrash?.map((p) => p.id)).toEqual(["p1"]);
});

test("an answer moves its task's row and settles the approval's inbox copy too; a stop holds until the board moves", async () => {
  const ask = (id: string, request?: string) => ({
    id,
    kind: request ? "permission" : "choice",
    title: id,
    body: "",
    options: ["A"],
    state: "waiting",
    output: "",
    request,
    agent: { name: "zerod-s1", host: "mac" },
    createdAt: "",
  });
  truth({
    asks: [ask("q1"), ask("perm-p1", "p1")],
    conversations: {
      s1: {
        id: "s1",
        provider: "claude",
        cwd: "/",
        status: "working",
        items: [],
        seq: 0,
        approvals: [{ id: "p1" }],
      },
    },
    rows: [
      {
        ...lead("Lead", "needsYou"),
        asks: [
          { id: "q1", title: "q1" },
          { id: "perm-p1", title: "Allow this command?" },
        ],
        team: [
          {
            session: "w1",
            state: "needsYou",
            asks: [{ id: "q2", title: "q2" }],
          },
        ],
      },
    ],
  } as never);
  const pending = answers();
  zero.choose("q1", 0);
  expect(zero.state.rows[0]).toMatchObject({
    own: "needsYou",
    asks: [{ id: "perm-p1" }],
  });
  zero.decide("s1", "p1", "allow");
  expect(zero.state.asks.map((a) => a.state)).toEqual(["pending", "pending"]);
  expect(zero.state.rows[0]).toMatchObject({ own: "working", asks: [] });
  expect(zero.state.conversations.s1.approvals).toEqual([]);
  zero.reply("q2", "Yes");
  expect(zero.state.rows[0].team?.[0]).toMatchObject({
    state: "working",
    asks: [],
  });
  // A stop's ack can come before its turn ends: the guess isn't written into zerod's data.
  const stopped = zero.interrupt("s1");
  expect(zero.state.conversations.s1.status).toBe("idle");
  pending[3].resolve(null);
  await stopped;
  const held = (
    zero as unknown as { truth: { conversations: Record<string, object> } }
  ).truth.conversations.s1;
  truth({ conversations: { s1: { ...held, seq: 1 } } });
  expect(zero.state.conversations.s1.status).toBe("working");
});

test("a refused approval comes back with its reason, kept under its id", async () => {
  truth({
    asks: [],
    conversations: {
      s1: {
        id: "s1",
        provider: "claude",
        cwd: "/",
        status: "working",
        items: [],
        seq: 0,
        approvals: [{ id: "p1" }],
      },
    },
  } as never);
  const pending = answers();
  const decided = zero.decide("s1", "p1", "allow");
  expect(zero.state.conversations.s1.approvals).toEqual([]);
  pending[0].reject(new Error("It was answered on the Mac"));
  await expect(decided).rejects.toThrow();
  expect(zero.state.conversations.s1.approvals).toEqual([
    { id: "p1" },
  ] as never);
  expect(zero.state.answerRefused?.p1).toBe("It was answered on the Mac");
});

test("settings, follows, what a task left and a pad's restore show at once", () => {
  truth({
    conversations: {
      s1: {
        id: "s1",
        provider: "claude",
        cwd: "/",
        status: "idle",
        items: [],
        seq: 0,
        approvals: [],
      },
    },
    rows: [lead("Lead")],
    follows: { s1: [{ topic: "pr/1" }, { topic: "pr/2" }] },
    left: { s1: { things: [{ id: "t1" }, { id: "t2" }] } },
    mcpServers: [
      { id: "m1", name: "One", on: true },
      { id: "m2", name: "Two", on: true },
    ],
    workspaces: [
      { id: "w1", name: "Home" },
      { id: "w2", name: "Work" },
    ],
    accounts: { signins: [{ id: "a1" }, { id: "a2" }] },
    later: [{ id: "l1", done: false, suggested: true }],
    pads: { pads: [], folders: [] },
    padTrash: [
      {
        id: "p1",
        title: "Notes",
        folder: "",
        link: "",
        updated: 0,
        workspace: "zero",
      },
    ],
  } as never);
  answers();
  zero.call("setAdvisor", { session: "s1", advisor: "opus" });
  zero.call("switchAccount", { session: "s1", signin: "a2" });
  expect(zero.state.conversations.s1).toMatchObject({
    advisor: "opus",
    signin: "a2",
  });
  zero.call("unfollow", { session: "s1", topics: ["pr/1"] });
  expect(zero.state.follows?.s1).toEqual([{ topic: "pr/2" }] as never);
  zero.call("stopLeft", { session: "s1", args: { things: ["t1"] } });
  expect(zero.state.left?.s1.things.map((t) => t.id)).toEqual(["t2"]);
  zero.call("stopLeft", { session: "s1" });
  expect(zero.state.left?.s1.things).toEqual([]);
  zero.call("saveMcpServer", { server: { id: "m1", on: false } });
  zero.call("deleteMcpServer", { server: "m2" });
  expect(zero.state.mcpServers).toEqual([
    { id: "m1", name: "One", on: false },
  ] as never);
  zero.call("deleteWorkspace", { workspace: "w1" });
  expect(zero.state.workspaces.map((w) => w.id)).toEqual(["w2"]);
  zero.call("deleteSignIn", { signin: "a1" });
  expect(zero.state.accounts?.signins.map((s) => s.id)).toEqual(["a2"]);
  zero.call("later", { tool: "edit", args: { item: "l1", keep: true } });
  expect(zero.state.later?.[0].suggested).toBe(false);
  zero.call("pad", { tool: "restore", args: { pad: "p1" } });
  expect(zero.state.pads?.pads.map((p) => p.id)).toEqual(["p1"]);
  expect(zero.state.padTrash).toEqual([]);
});

test("a device's removal and a pad's purge show at once; refused, they come back", async () => {
  const pad = {
    id: "p1",
    title: "Notes",
    folder: "",
    link: "",
    updated: 0,
    workspace: "zero",
  };
  truth({
    devices: [
      { key: "k1", name: "Phone" },
      { key: "k2", name: "Mac" },
    ],
    padTrash: [pad],
  } as never);
  const pending = answers();
  const removed = zero.removeDevice("k1");
  zero.call("padPurge", { args: { pad: "p1" } });
  expect(zero.state.devices?.map((d) => d.key)).toEqual(["k2"]);
  expect(zero.state.padTrash).toEqual([]);
  pending[0].reject(new Error("It's this browser's last way in"));
  await expect(removed).rejects.toThrow();
  expect(zero.state.devices?.map((d) => d.key)).toEqual(["k1", "k2"]);
});

test("a removed device that could know the Secret Key is said; an older zerod's null says nothing", async () => {
  truth({
    devices: [
      { key: "k1", name: "Phone" },
      { key: "k2", name: "Mac" },
    ],
  } as never);
  const pending = answers();
  const knew = zero.removeDevice("k1");
  const quiet = zero.removeDevice("k2");
  pending[0].resolve({ knewKey: true });
  pending[1].resolve(null);
  expect(await knew).toBe(true);
  expect(await quiet).toBe(false);
});

test("Esc takes back the last answer only while zerod holds it", () => {
  const sent: string[] = [];
  (zero as unknown as { call: (op: string) => Promise<unknown> }).call = (
    op
  ) => {
    sent.push(op);
    return Promise.resolve(null);
  };
  const ask = (id: string, state: string) => ({
    id,
    state,
    kind: "question",
    options: [],
  });
  truth({ asks: [ask("a1", "pending"), ask("a2", "answered")], ran: ["a1"] });
  // An earlier test's answer.
  (zero as unknown as { held: unknown }).held = null;
  expect(zero.takeBack()).toBe(false);
  zero.reply("a1", "Yes");
  expect(zero.takeBack()).toBe(true);
  expect(zero.state.ran).toEqual([]);
  expect(zero.takeBack()).toBe(false);
  // Given to its agent: past the window.
  zero.reply("a2", "Yes");
  expect(zero.takeBack()).toBe(false);
  expect(sent).toEqual(["reply", "takeBack", "reply"]);
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});

// What the page makes gets its id here (crates/zerod's "the caller names what it makes"): shown and opened at once.
test("the page's ids are the shapes zerod takes", () => {
  const at = Date.UTC(2026, 11, 2, 12);
  expect(sessionId(at)).toMatch(
    new RegExp(`^${at.toString(16).padStart(12, "0")}[0-9a-f]{4}$`, "u")
  );
  for (let n = 0; n < 50; n += 1) {
    expect(shortId()).toMatch(ABCDEFGHIJKMNPQRSTUVWXYZ);
  }
  expect(workspaceId("Café Work!", [])).toBe("cafe-work");
  expect(workspaceId("Café Work!", ["cafe-work", "cafe-work-2"])).toBe(
    "cafe-work-3"
  );
  expect(workspaceId("日本", [])).toMatch(WORKSPACE_ID);
  expect(workspaceId("x".repeat(100), []).length).toBeLessThanOrEqual(64);
});

// zerod's requests, each with its fields, answered by the test.
function made() {
  const sent: {
    op: string;
    fields: Record<string, any>;
    resolve: (v: unknown) => void;
    reject: (e: Error) => void;
  }[] = [];
  answers();
  zero.request = (op, fields = {}) =>
    new Promise((resolve, reject) =>
      sent.push({ op, fields, resolve, reject })
    );
  return sent;
}
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

test("a new task shows and opens at once; refused, it goes", async () => {
  truth({ rows: [], tasks: [], conversations: {} });
  const sent = made();
  const { id, started } = zero.startTask(
    "Fix the build\nThen the docs",
    "work",
    "claude",
    { permissions: "auto" }
  );
  expect(sent[0].fields.newSession).toBe(id);
  expect(zero.state.rows.map((r) => [r.session, r.task, r.state])).toEqual([
    [id, "Fix the build", "working"],
  ]);
  expect(zero.state.tasks.map((t) => t.id)).toEqual([id]);
  expect(zero.state.conversations[id].items[0].kind).toEqual({
    type: "user",
    text: "Fix the build\nThen the docs",
    images: undefined,
  });
  // Its page reads it only once zerod has it.
  const read = zero.recent(id);
  await tick();
  expect(sent.length).toBe(1);
  sent[0].reject(new Error("That id is taken"));
  await expect(started).rejects.toThrow("That id is taken");
  await read;
  expect(sent.length).toBe(1);
  expect(zero.state.rows).toEqual([]);
  expect(zero.state.tasks).toEqual([]);
  expect(zero.state.conversations[id]).toBeUndefined();
});

test("a task refused for its id's time starts again under zerod's id", async () => {
  truth({ rows: [], tasks: [], conversations: {} });
  const sent = made();
  const { id, started } = zero.startTask("Hi", null, "codex", {
    permissions: "auto",
  });
  const read = zero.recent(id);
  sent[0].reject(new Error("Not an id zerod makes: its time is a day away"));
  await tick();
  expect(sent[1].op).toBe("start");
  expect(sent[1].fields.newSession).toBeUndefined();
  sent[1].resolve({ session: "zerods" });
  expect(await started).toBe("zerods");
  await read;
  // The page goes to zerod's id: the one it opened isn't read.
  expect(sent.map((s) => s.op)).toEqual(["start", "start"]);
});

test("a new pad is listed at once and read once made; refused, it goes", async () => {
  truth({ pads: { pads: [], folders: [] } });
  const sent = made();
  const create = zero.pad("create", {
    title: "Plan",
    folder: "Work",
    workspace: "zero",
  });
  const { id } = sent[0].fields.args;
  expect(id).toMatch(WORKSPACE_ID);
  expect(zero.state.pads?.pads.map((p) => [p.id, p.title, p.folder])).toEqual([
    [id, "Plan", "Work"],
  ]);
  const read = zero.pad("read", { pad: id });
  await tick();
  expect(sent.length).toBe(1);
  sent[0].resolve({ id, title: "Plan" });
  await create;
  await tick();
  expect(sent[1].op).toBe("pad");
  expect(sent[1].fields).toEqual({ tool: "read", args: { pad: id } });
  sent[1].resolve({ id });
  await read;

  const again = zero.pad("create", { title: "Two" });
  sent[2].reject(new Error("That id is taken"));
  await expect(again).rejects.toThrow("That id is taken");
  expect(zero.state.pads?.pads.map((p) => p.title)).toEqual(["Plan"]);
});

test("a new note, workspace and loop are listed at once; refused, each goes", async () => {
  truth({
    later: [],
    workspaces: [{ id: "zero", name: "Zero" }],
    loops: [],
    workspace: "zero",
  });
  const sent = made();
  const note = zero.saveNote("Rework the export", "");
  const space = zero.makeWorkspace({ name: "Side work", glyph: "", color: "" });
  const loop = zero.makeLoop("nightly");
  expect(
    sent.map((s) => [
      s.op,
      s.fields.args?.id ?? s.fields.workspace?.id ?? s.fields.name,
      s.fields.new,
    ])
  ).toEqual([
    ["later", note.id, undefined],
    ["saveWorkspace", "side-work", true],
    ["saveLoop", "nightly", true],
  ]);
  expect(zero.state.later?.map((i) => [i.id, i.note])).toEqual([
    [note.id, "Rework the export"],
  ]);
  expect(zero.state.workspaces.map((w) => w.id)).toEqual(["zero", "side-work"]);
  expect(zero.state.loops?.map((l) => [l.name, l.workspace])).toEqual([
    ["nightly", "zero"],
  ]);
  for (const s of sent) {
    s.reject(new Error("That id is taken"));
  }
  await Promise.allSettled([note.made, space.made, loop]);
  expect(zero.state.later).toEqual([]);
  expect(zero.state.workspaces.map((w) => w.id)).toEqual(["zero"]);
  expect(zero.state.loops).toEqual([]);
});

test("a new task's drawing gives way to zerod's copy: one row, one task, one first message", async () => {
  truth({ rows: [], tasks: [], conversations: {} });
  const sent = made();
  const { id, started } = zero.startTask("Hi", null, "claude", {
    permissions: "auto",
  });
  sent[0].resolve({ session: id });
  await started;
  // zerod's first change lands on the drawing: the whole conversation is read instead of it being applied.
  (
    zero as unknown as { change: (s: string, seq: number, c: unknown) => void }
  ).change(id, 1, {
    type: "item",
    item: { id: "u1", kind: { type: "user", text: "Hi" }, status: "done" },
  });
  await tick();
  expect(sent[1].op).toBe("recent");
  expect(zero.state.conversations[id].items.map((i) => i.id)).toEqual([
    `${id}-prompt`,
  ]);
  sent[1].resolve({
    conversation: {
      id,
      provider: "claude",
      cwd: "/",
      status: "working",
      approvals: [],
      seq: 1,
      items: [{ id: "u1", kind: { type: "user", text: "Hi" }, status: "done" }],
    },
  });
  await tick();
  truth({
    rows: [{ session: id, task: "Hi", state: "working", asks: [] }],
    tasks: [{ id, provider: "claude", cwd: "/" }],
  });
  expect(zero.state.rows.map((r) => r.session)).toEqual([id]);
  expect(zero.state.tasks.map((t) => t.id)).toEqual([id]);
  expect(zero.state.conversations[id].items.map((i) => i.id)).toEqual(["u1"]);
});

test("a new task's first message stays drawn until zerod has it, then once", async () => {
  truth({ rows: [], tasks: [], conversations: {} });
  const sent = made();
  const { id, started } = zero.startTask("Hi", null, "claude", {
    permissions: "auto",
  });
  sent[0].resolve({ session: id });
  await started;
  const change = (
    zero as unknown as { change: (s: string, seq: number, c: unknown) => void }
  ).change.bind(zero);
  change(id, 1, { type: "status", status: "starting" });
  await tick();
  // zerod's copy before its agent took the prompt (Claude Code is given its MCP servers first): no items yet.
  sent[1].resolve({
    conversation: {
      id,
      provider: "claude",
      cwd: "/",
      status: "starting",
      approvals: [],
      seq: 1,
      items: [],
    },
  });
  await tick();
  expect(zero.state.conversations[id].items.map((i) => i.id)).toEqual([
    `${id}-prompt`,
  ]);
  change(id, 2, {
    type: "item",
    item: { id: "u1", kind: { type: "user", text: "Hi" }, status: "done" },
  });
  expect(zero.state.conversations[id].items.map((i) => i.id)).toEqual(["u1"]);
});

test("a finished ask removed from the Inbox goes at once; refused, it comes back", async () => {
  const ask = (id: string) => ({
    id,
    state: "answered",
    kind: "question",
    title: id,
    options: [],
    agent: { name: "a" },
    createdAt: "",
  });
  truth({ asks: [ask("a1"), ask("a2")] });
  const pending = answers();
  const removed = zero.call("dismiss", { ask: "a1" });
  expect(zero.state.asks.map((a) => a.id)).toEqual(["a2"]);
  pending[0].reject(new Error("Zero lost the link"));
  await expect(removed).rejects.toThrow();
  expect(zero.state.asks.map((a) => a.id)).toEqual(["a1", "a2"]);
});

test("a link gone is tried again quickly, then less often, up to a minute: never every few seconds for good", () => {
  expect([0, 1, 2, 3].map((n) => backoff(n))).toEqual([500, 1000, 2000, 4000]);
  expect(backoff(7)).toBe(60_000);
  expect(backoff(40)).toBe(60_000);
  // zerod's own page, not the relay: at most 5 s.
  expect([0, 3, 4, 40].map((n) => backoff(n, false))).toEqual([
    500, 4000, 5000, 5000,
  ]);
});

// C-6: a try after one that failed keeps "offline", so Reconnecting… holds between the two.
test("a try after a failed one stays offline until the link is in", () => {
  const z = zero as unknown as {
    open: () => Promise<void>;
    close: () => void;
    relay: boolean;
  };
  const real = globalThis.WebSocket;
  const realLocation = globalThis.location;
  globalThis.location = { protocol: "http:", host: "zerod" } as never;
  globalThis.WebSocket = class {
    readyState = 0;
    close() {
      this.readyState = 3;
    }
  } as never;
  truth({ status: "offline", tries: 2 });
  z.relay = false;
  z.open().catch(() => undefined);
  expect(zero.state.status).toBe("offline");
  truth({ status: "ready" });
  z.open().catch(() => undefined);
  expect(zero.state.status).toBe("connecting");
  z.close();
  globalThis.location = realLocation;
  globalThis.WebSocket = real;
});

test("the link counts as lost only past a blip's few tries, and never once in", () => {
  expect(linkLost({ status: "offline", tries: 1 })).toBe(false);
  expect(linkLost({ status: "connecting", tries: 4 })).toBe(true);
  expect(linkLost({ status: "offline", tries: 9 })).toBe(true);
  expect(linkLost({ status: "ready", tries: 9 })).toBe(false);
});

test("zerod's damaged secrets count as lost at once, its words in Can't reach's place", () => {
  const damaged = "Zero's secrets don't parse";
  expect(linkLost({ status: "offline", tries: 1, damaged })).toBe(true);
  expect(linkLost({ status: "ready", tries: 0, damaged })).toBe(false);
  expect(lostWords({ damaged })).toBe(damaged);
  expect(lostWords({ limited: { text: "Limit", until: 1 }, damaged })).toBe(
    "Limit"
  );
  expect(lostWords({})).toBeUndefined();
  expect(lostLine({ damaged })).toBe("Secrets unreadable");
});

test("a workspace shown that the machine no longer lists gives way to Zero's own, else the first", async () => {
  const { shownWorkspace } = await import("./zero");
  const list = [
    { id: "zero", name: "Zero" },
    { id: "site", name: "Site" },
  ];
  expect(shownWorkspace("site", list)).toBe("site");
  expect(shownWorkspace("gone", list)).toBe("zero");
  expect(shownWorkspace("gone", [{ id: "site", name: "Site" }])).toBe("site");
  // Not read yet: nothing to check it against.
  expect(shownWorkspace("gone", [])).toBe("gone");
});

test("a run that ended leaves the dock and the inbox at once, however it ended", () => {
  const run = (state: string, status?: string) =>
    ({ id: "r1", kind: "run", state, status, options: [] }) as never;
  expect(showsRun(run("running"), [])).toBe(true);
  expect(showsRun(run("pending"), ["r1"])).toBe(true);
  for (const status of [undefined, "stopped", "timeout", "lost"]) {
    expect(inInbox(run("answered", status), ["r1"])).toBe(false);
  }
  expect(inInbox(run("declined"), ["r1"])).toBe(false);
});

// model.rs Change: `failed { failure }`, `usage { usage }`, `stalled { reason, command? }`.
test("a task's failure, usage and stall follow zerod's changes", () => {
  const c = {
    id: "s1",
    provider: "claude",
    cwd: "/",
    status: "idle",
    items: [],
    approvals: [],
    seq: 0,
  } as never;
  const failure = {
    kind: "limit" as const,
    message: "You hit your limit",
    again: "Zero carries it on at 5:00 PM.",
  };
  expect(apply(c, { type: "failed", failure }).failure).toEqual(
    failure as never
  );
  expect(
    apply(apply(c, { type: "failed", failure }), {
      type: "failed",
      failure: null,
    }).failure
  ).toBeNull();
  const usage = {
    limited: true,
    resetsAt: 1_800_000_000,
    windows: [{ name: "5 hours", used: 1, resetsAt: 1_800_000_000 }],
  };
  expect(apply(c, { type: "usage", usage }).usage).toEqual(usage);
  const stalled = apply(c, {
    type: "stalled",
    reason: "A command has run for 20 minutes.",
    command: "c1",
  });
  expect([stalled.stalled, stalled.stuck]).toEqual([
    "A command has run for 20 minutes.",
    "c1",
  ]);
  const over = apply(stalled, { type: "stalled", reason: null });
  expect([over.stalled, over.stuck]).toEqual([null, null]);
});

test("each `browsers` event from zerod is counted; none yet is unset", () => {
  const hear = (message: Record<string, unknown>) =>
    (zero as unknown as { event: (m: Record<string, unknown>) => void }).event(
      message
    );
  truth({ browsersSeen: undefined });
  expect(zero.state.browsersSeen).toBeUndefined();
  hear({ event: "browsers" });
  hear({ event: "browsers" });
  expect(zero.state.browsersSeen).toBe(2);
  truth({ browsersSeen: undefined });
});

test("a task's branch now is zerod's word; none, refused or an older zerod: null, nothing thrown", async () => {
  const replies: Record<string, () => unknown> = {
    on: () => ({ branch: "fix/cart" }),
    detached: () => ({ branch: null }),
    old: () => {
      throw new Error("Unknown op branchNow");
    },
  };
  zero.call = async (op, fields = {}) =>
    op === "branchNow" ? replies[String(fields.session)]() : null;
  expect(await zero.branchNow("on")).toBe("fix/cart");
  expect(await zero.branchNow("detached")).toBeNull();
  expect(await zero.branchNow("old")).toBeNull();
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});

// The relay's limit: the lost line at once, with its words; no Join again; cleared once the link is in.
test("a relay limit is the lost line at once, never Join again, and goes when the link is up", () => {
  const limited = {
    text: "Today's 2 GB through the relay are used: phones reach this Mac again after 00:00 UTC.",
    until: Date.now() + 3_600_000,
  };
  expect(linkLost({ status: "offline", tries: 1, limited })).toBe(true);
  expect(linkLost({ status: "ready", tries: 1, limited })).toBe(false);
  const hear = (message: Record<string, unknown>) =>
    (zero as unknown as { event: (m: Record<string, unknown>) => void }).event(
      message
    );
  hear({ event: "limited", text: limited.text });
  expect(zero.state.limited?.text).toBe(limited.text);
  hear({ event: "limited", text: "2 phones at once at most" });
  expect(zero.state.limited).toBeNull();
});

// C-1: the page's parts ask as they mount; one read each goes out. A change sent between makes the next read new.
test("signIns, settings and projectFolders asked together go out once each; after a change, anew", async () => {
  const z = zero as unknown as {
    call?: unknown;
    request?: unknown;
    socket: unknown;
    proved: boolean;
    receive: (line: string) => void;
  };
  z.call = Object.getPrototypeOf(z).call;
  z.request = Object.getPrototypeOf(z).request;
  const sent: string[] = [];
  const ids: number[] = [];
  z.socket = {
    readyState: WebSocket.OPEN,
    send: (line: string) => {
      sent.push(JSON.parse(line).op);
      return ids.push(JSON.parse(line).id);
    },
  };
  z.proved = true;
  const answer = () => {
    for (const id of ids.splice(0)) {
      z.receive(JSON.stringify({ id, ok: true, result: null }));
    }
  };
  const all = [
    zero.signIns(),
    zero.signIns(),
    zero.signIns(),
    zero.loadSettings(),
    zero.loadSettings(),
    zero.projectFolders(),
    zero.projectFolders(),
  ];
  zero.call("recent", { session: "s1" }).catch(() => undefined);
  all.push(zero.signIns());
  answer();
  await Promise.all(all);
  expect(sent).toEqual(["signIns", "settings", "projectFolders", "recent"]);
  sent.length = 0;
  const before = zero.loadSettings();
  zero.call("configure", { theme: "dark" }).catch(() => undefined);
  const after = zero.loadSettings();
  const event = zero.signIns(true);
  const joined = zero.signIns();
  answer();
  await Promise.all([before, after, event, joined]);
  expect(sent).toEqual(["settings", "configure", "settings", "signIns"]);
  z.socket = null;
  z.proved = false;
});

// A storm of `signins` notices (4,843 reads in 345 s on one Mac): one read a second at most, made after the burst's first.
test("signins notices in a burst read the accounts once, a second later", async () => {
  const z = zero as unknown as {
    read: (op: string, fresh?: boolean) => Promise<unknown>;
    event: (m: Record<string, unknown>) => void;
  };
  const reads: string[] = [];
  z.read = (op) => {
    reads.push(op);
    return Promise.resolve({ signins: [] });
  };
  zero.call = () => Promise.resolve({ signins: [] });
  await zero.signIns();
  for (let i = 0; i < 50; i += 1) {
    z.event({ event: "signins" });
  }
  expect(reads).toEqual([]);
  await sleep(1100);
  expect(reads).toEqual(["signIns"]);
  z.event({ event: "signins" });
  await sleep(1100);
  expect(reads).toEqual(["signIns", "signIns"]);
  z.read = Object.getPrototypeOf(z).read;
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});

// Out of sight, a tab reads nothing on `signins` notices; back in sight, it reads the accounts once, at once.
test("a hidden tab skips signins notices and reads once on coming back in sight", async () => {
  const z = zero as unknown as {
    read: (op: string, fresh?: boolean) => Promise<unknown>;
    event: (m: Record<string, unknown>) => void;
    signInsShown: () => void;
  };
  const reads: string[] = [];
  z.read = (op) => {
    reads.push(op);
    return Promise.resolve({ signins: [] });
  };
  zero.call = () => Promise.resolve({ signins: [] });
  await zero.signIns();
  const page = globalThis as { document?: unknown };
  page.document = { visibilityState: "hidden" };
  for (let i = 0; i < 5; i += 1) {
    z.event({ event: "signins" });
  }
  await sleep(1100);
  expect(reads).toEqual([]);
  page.document = undefined;
  z.signInsShown();
  z.signInsShown();
  expect(reads).toEqual(["signIns"]);
  z.read = Object.getPrototypeOf(z).read;
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});

test("pictures kept to their cap: the least recently seen go first, the newest always stays", async () => {
  const { seeAgain } = await import("./zero");
  const seen = new Map<string, string>();
  expect(seeAgain(seen, "a", "x".repeat(40), 100)).toEqual([]);
  expect(seeAgain(seen, "b", "x".repeat(40), 100)).toEqual([]);
  // Seen again: the newest, so b is the oldest now.
  expect(seeAgain(seen, "a", "x".repeat(40), 100)).toEqual([]);
  expect(seeAgain(seen, "c", "x".repeat(40), 100)).toEqual(["b"]);
  expect([...seen.keys()]).toEqual(["a", "c"]);
  expect(seeAgain(seen, "d", "x".repeat(500), 100)).toEqual(["a", "c"]);
  expect([...seen.keys()]).toEqual(["d"]);
});

test("a conversation held as a window: changes past it count below, a far jump and the way back to the end", async () => {
  const item = (id: string, type: "user" | "agent" = "agent") => ({
    id,
    kind:
      type === "user"
        ? { type, text: id }
        : { type, text: id, finalAnswer: true },
    status: "done",
  });
  const base = {
    id: "w1",
    provider: "claude",
    cwd: "/",
    status: "working",
    approvals: [],
    seq: 1,
  };
  truth({
    conversations: {
      w1: {
        ...base,
        items: ["u1", "a1", "u2", "a2"].map((id) =>
          item(id, id[0] === "u" ? "user" : "agent")
        ),
      },
    },
    earlier: { w1: 10 },
    newer: {},
  });
  const change = (seq: number, c: unknown) =>
    (
      zero as unknown as {
        change: (s: string, seq: number, c: unknown) => void;
      }
    ).change("w1", seq, c);
  zero.trim("w1", 2, 4);
  expect(zero.state.conversations.w1.items.map((i) => i.id)).toEqual([
    "u2",
    "a2",
  ]);
  expect(zero.state.earlier.w1).toBe(12);
  zero.trim("w1", 0, 1);
  expect(zero.state.newer.w1).toBe(1);
  // Windowed: a new item isn't drawn, it counts below; a delta to one held still lands.
  change(2, { type: "item", item: item("a3") });
  expect(zero.state.conversations.w1.items.map((i) => i.id)).toEqual(["u2"]);
  expect(zero.state.newer.w1).toBe(2);
  expect(zero.state.conversations.w1.seq).toBe(2);
  const sent = made();
  const jumped = zero.jump("w1", "u9");
  expect([sent[0].op, sent[0].fields]).toEqual([
    "window",
    { session: "w1", from: "u9", limit: 60 },
  ]);
  sent[0].resolve({
    items: [item("u9", "user"), item("a9")],
    earlier: 30,
    later: 5,
  });
  await jumped;
  expect(zero.state.conversations.w1.items.map((i) => i.id)).toEqual([
    "u9",
    "a9",
  ]);
  expect([zero.state.earlier.w1, zero.state.newer.w1]).toEqual([30, 5]);
  // The page after, while an item came meanwhile: still one below.
  const more = zero.loadLater("w1");
  expect(sent[1].fields).toEqual({ session: "w1", after: "a9", limit: 40 });
  change(3, { type: "item", item: item("a10") });
  sent[1].resolve({ items: [item("u10", "user")], later: 0 });
  await more;
  expect(zero.state.conversations.w1.items.map((i) => i.id)).toEqual([
    "u9",
    "a9",
    "u10",
  ]);
  expect(zero.state.newer.w1).toBe(1);
  // Back to the end: zerod's newest page in place of the window.
  const back = zero.toLatest("w1");
  expect(zero.state.newer.w1).toBe(0);
  await tick();
  sent[2].resolve({
    conversation: {
      ...base,
      seq: 3,
      items: [item("u10", "user"), item("a10")],
    },
    earlier: 40,
  });
  await back;
  expect(zero.state.conversations.w1.items.map((i) => i.id)).toEqual([
    "u9",
    "a9",
    "u10",
    "a10",
  ]);
});

// A stand-in for zerod's upload ops: each answered after `delay` ms unless `answer` says otherwise; what was sent,
// and the most parts in flight at once.
function uploads(
  answer?: (op: string, at?: number, tries?: number) => unknown
) {
  const sent: [string, number | undefined][] = [];
  const most = { open: 0, now: 0 };
  (zero as { call?: unknown }).call = async (
    op: string,
    fields: { at?: number }
  ) => {
    sent.push([op, fields.at]);
    const tries = sent.filter(([o, at]) => o === op && at === fields.at).length;
    most.now += 1;
    most.open = Math.max(most.open, most.now);
    try {
      await new Promise((done) => setTimeout(done, 1));
      const said = answer?.(op, fields.at, tries);
      if (said instanceof Promise || said instanceof Error) {
        return await (said instanceof Error ? Promise.reject(said) : said);
      }
      const paths: Record<string, string> = {
        upload: "/tmp/small.bin",
        uploadDone: "/tmp/big.bin",
      };
      return paths[op] ?? null;
    } finally {
      most.now -= 1;
    }
  };
  return { sent, most };
}
const PART = 192_512;
const parts = (sent: [string, number | undefined][]) =>
  sent.filter(([op]) => op === "uploadPart").map(([, at]) => at as number);
const restore = () => {
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
};

test("a file up to one part goes whole", async () => {
  const { sent } = uploads();
  try {
    expect(await zero.upload(new File([new Uint8Array(PART)], "a.jpg"))).toBe(
      "/tmp/small.bin"
    );
    expect(sent.map(([op]) => op)).toEqual(["upload"]);
  } finally {
    restore();
  }
});

test("a larger file goes up four parts at a time, says how far it got, then is done", async () => {
  const { sent, most } = uploads();
  const shares: number[] = [];
  const size = 3_000_001;
  try {
    const path = await zero.upload(
      new File([new Uint8Array(size)], "big.bin"),
      null,
      {
        progress: (share) => shares.push(share),
      }
    );
    expect(path).toBe("/tmp/big.bin");
    expect(parts(sent).toSorted((a, b) => a - b)).toEqual(
      Array.from({ length: Math.ceil(size / PART) }, (_, i) => i * PART)
    );
    expect(most.open).toBe(4);
    expect(sent.at(-1)?.[0]).toBe("uploadDone");
    expect(shares.at(-1)).toBe(1);
    expect(shares).toEqual(shares.toSorted((a, b) => a - b));
  } finally {
    restore();
  }
});

// The phone's upload of 2026-12-23: part 59's answer never came and its spinner spun for good.
test("a part whose answer never comes is sent again, and the file is still kept", async () => {
  const was = { ...WAIT };
  WAIT.part = 20;
  truth({ status: "ready", blip: false });
  const { sent } = uploads((op, at, tries) =>
    op === "uploadPart" && at === 2 * PART && tries === 1
      ? new Promise(() => undefined)
      : undefined
  );
  // The link is asked whether it's there (a hello), as a late read asks it.
  let asked = 0;
  zero.check = () => {
    asked += 1;
    return Promise.resolve();
  };
  try {
    const path = await zero.upload(
      new File([new Uint8Array(5 * PART)], "big.bin")
    );
    expect(path).toBe("/tmp/big.bin");
    expect(parts(sent).filter((at) => at === 2 * PART).length).toBe(2);
    expect(asked).toBe(1);
  } finally {
    Reflect.deleteProperty(zero, "check");
    restore();
    Object.assign(WAIT, was);
  }
});

test("a link lost mid-upload is waited for, and only the parts not yet answered go again", async () => {
  const was = { ...WAIT };
  truth({ status: "ready", blip: false });
  const { sent } = uploads((op, at, tries) => {
    if (op === "uploadPart" && at === 3 * PART && tries === 1) {
      truth({ status: "connecting" });
      setTimeout(() => truth({ status: "ready" }), 30);
      return new Error("Zero closed the connection");
    }
  });
  try {
    expect(
      await zero.upload(new File([new Uint8Array(8 * PART)], "big.bin"))
    ).toBe("/tmp/big.bin");
    const sentParts = parts(sent);
    expect(sentParts.filter((at) => at === 3 * PART).length).toBe(2);
    expect(sentParts.length).toBe(9);
  } finally {
    restore();
    Object.assign(WAIT, was);
  }
});

test("a link that stays away fails the upload, and its Retry sends only what didn't arrive", async () => {
  const was = { ...WAIT };
  WAIT.back = 30;
  truth({ status: "ready", blip: false });
  let down = true;
  const { sent } = uploads((op, at) => {
    if (down && op === "uploadPart" && at === 5 * PART) {
      truth({ status: "offline" });
      return new Error("Zero closed the connection");
    }
  });
  const file = new File([new Uint8Array(6 * PART)], "big.bin");
  try {
    await expect(zero.upload(file)).rejects.toThrow(
      "Zero closed the connection"
    );
    down = false;
    truth({ status: "ready" });
    const before = sent.length;
    expect(await zero.upload(file)).toBe("/tmp/big.bin");
    expect(parts(sent.slice(before))).toEqual([5 * PART]);
  } finally {
    restore();
    Object.assign(WAIT, was);
  }
});

// Four parts in flight on a slow link each wait for those before them: an answer to any says the link is there.
test("a slow link's parts are not sent twice while answers still come", async () => {
  const was = { ...WAIT };
  WAIT.part = 60;
  truth({ status: "ready", blip: false });
  let line = Promise.resolve();
  const { sent } = uploads((op) => {
    if (op === "uploadPart") {
      line = line.then(() => sleep(25));
      return line;
    }
  });
  try {
    await zero.upload(new File([new Uint8Array(8 * PART)], "big.bin"));
    expect(parts(sent).length).toBe(8);
  } finally {
    restore();
    Object.assign(WAIT, was);
  }
});

test("Retry starts anew for another machine, and after a refused uploadDone", async () => {
  truth({ status: "ready", blip: false });
  let refuse = true;
  const { sent } = uploads((op) =>
    refuse && op === "uploadDone" ? new Error("No such upload") : undefined
  );
  const file = new File([new Uint8Array(3 * PART)], "big.bin");
  try {
    await expect(zero.upload(file)).rejects.toThrow("No such upload");
    refuse = false;
    expect(await zero.upload(file)).toBe("/tmp/big.bin");
    expect(parts(sent).length).toBe(6);
  } finally {
    restore();
  }
  let down = true;
  const more = uploads((op, at) =>
    down && op === "uploadPart" && at === 2 * PART
      ? new Error("This device has 4 GiB of uploads on this Mac")
      : undefined
  );
  try {
    await expect(zero.upload(file, "mac-a")).rejects.toThrow("4 GiB");
    down = false;
    const before = more.sent.length;
    await zero.upload(file, "mac-b");
    expect(parts(more.sent.slice(before)).length).toBe(3);
  } finally {
    restore();
  }
});

test("zerod's own refusal fails the upload at once, and Remove stops it", async () => {
  const { sent } = uploads((op) =>
    op === "uploadPart"
      ? new Error("This device has 4 GiB of uploads on this Mac")
      : undefined
  );
  try {
    await expect(
      zero.upload(new File([new Uint8Array(3 * PART)], "big.bin"))
    ).rejects.toThrow("4 GiB");
    expect(parts(sent).length).toBeLessThanOrEqual(3);
  } finally {
    restore();
  }
  const stop = new AbortController();
  const more = uploads((_op, at) => {
    if (at === PART) {
      stop.abort();
    }
  });
  try {
    await expect(
      zero.upload(new File([new Uint8Array(40 * PART)], "big.bin"), null, {
        signal: stop.signal,
      })
    ).rejects.toThrow();
    expect(parts(more.sent).length).toBeLessThan(10);
    expect(more.sent.some(([op]) => op === "uploadDone")).toBe(false);
  } finally {
    restore();
  }
});

// zerod's quiet subscriber (hello names "summary"): a task not open here comes as its summary; one open is followed
// until the last thing holding it closes, then left.
test("the quiet subscriber: summaries for the rest, the open tasks followed, left at the last close", async () => {
  const z = zero as unknown as {
    summaries: boolean;
    event: (m: Record<string, unknown>) => void;
  };
  const talk = (seq: number, items: string[] = []) => ({
    id: "q1",
    provider: "claude",
    cwd: "/",
    status: "working",
    approvals: [],
    seq,
    items: items.map((id) => ({ id, kind: { type: "user", text: id } })),
  });
  truth({
    conversations: {},
    earlier: {},
    newer: {},
    rows: [{ session: "q2", task: "Two", state: "idle", asks: [] }],
    tasks: [
      { id: "q1", provider: "claude", cwd: "/", title: "Old" },
      { id: "q2", provider: "claude", cwd: "/" },
    ],
  });
  z.summaries = true;
  const sent = made();
  // A summary changes its row, or adds one, and never makes a conversation.
  z.event({ event: "summary", conversation: { ...talk(4), title: "New" } });
  z.event({ event: "summary", conversation: { ...talk(1), id: "q3" } });
  // Taken in together, a moment later; one archived meanwhile doesn't come back.
  z.event({ event: "summary", conversation: { ...talk(1), id: "q4" } });
  z.event({
    event: "change",
    session: "q4",
    seq: 2,
    change: { type: "archived" },
  });
  expect(zero.state.tasks[0].title).toBe("Old");
  await sleep(SUMMARIES);
  expect(zero.state.tasks.map((t) => [t.id, t.title])).toEqual([
    ["q1", "New"],
    ["q2", undefined],
    ["q3", undefined],
  ]);
  // Not open here: its snapshot and changes aren't kept; archived, its row goes all the same.
  z.event({ event: "session", conversation: talk(5, ["a"]) });
  z.event({ event: "change", session: "q1", seq: 6, change: { type: "x" } });
  z.event({
    event: "change",
    session: "q2",
    seq: 2,
    change: { type: "archived" },
  });
  expect(zero.state.conversations).toEqual({});
  expect(zero.state.tasks.map((t) => t.id)).toEqual(["q1", "q3"]);
  expect(zero.state.rows).toEqual([]);
  // Opened twice (its page, a docked ask's About): read, and an older answer than held dropped.
  const closePage = zero.openTask("q1");
  const closeAbout = zero.openTask("q1");
  const read = zero.recent("q1");
  await tick();
  sent[0].resolve({ conversation: talk(7, ["a", "b"]), earlier: 0 });
  await read;
  expect(zero.state.conversations.q1.seq).toBe(7);
  const stale = zero.recent("q1");
  await tick();
  sent[1].resolve({ conversation: talk(6, ["a"]), earlier: 0 });
  await stale;
  expect(zero.state.conversations.q1.seq).toBe(7);
  // One closed: still followed. The last: left, its newest page kept to draw at once next time, its row kept.
  closePage();
  expect(sent.map((s) => s.op)).toEqual(["recent", "recent"]);
  const late = zero.recent("q1");
  await tick();
  closeAbout();
  expect([sent[3].op, sent[3].fields]).toEqual(["leave", { session: "q1" }]);
  expect(zero.state.conversations.q1.seq).toBe(7);
  // An answer that comes after it closed isn't kept.
  sent[2].resolve({ conversation: talk(8, ["a"]), earlier: 0 });
  await late;
  expect(zero.state.conversations.q1.seq).toBe(7);
  expect(zero.state.tasks.map((t) => t.id)).toEqual(["q1", "q3"]);
  // Read whole for a moment (a rename, a copy): zerod follows it, so it's left again once answered.
  const peek = zero.call("recent", { session: "q3" });
  sent[4].resolve({ conversation: talk(1), earlier: 0 });
  await peek;
  await tick();
  expect([sent[5].op, sent[5].fields]).toEqual(["leave", { session: "q3" }]);
  // An older zerod: nothing is left, and what was held stays (the memory fix trims it).
  z.summaries = false;
  const closeOld = zero.openTask("q1");
  const readOld = zero.recent("q1");
  await tick();
  sent[6].resolve({ conversation: talk(9, ["a"]), earlier: 0 });
  await readOld;
  closeOld();
  expect(sent.length).toBe(7);
  expect(zero.state.conversations.q1.seq).toBe(9);
});

// Another machine's task not opened here comes as a `session` event all the same (federation.rs `shown`): a summary,
// told by its `attention`, and the first ones before hello says what this zerod can do.
test("a linked machine's summary is never its conversation; an empty one read is", async () => {
  const z = zero as unknown as {
    summaries?: boolean;
    event: (m: Record<string, unknown>) => void;
  };
  const talk = (seq: number, items: string[] = []) => ({
    id: "m1@peer",
    device: "key",
    provider: "claude",
    cwd: "/",
    status: "idle",
    approvals: [],
    seq,
    items: items.map((id) => ({ id, kind: { type: "user", text: id } })),
  });
  const summary = (seq: number) => ({
    event: "session",
    conversation: { ...talk(seq), attention: "answer" },
    earlier: 0,
  });
  const held = () =>
    Object.values(zero.state.conversations).map((c) => c.items.length);
  truth({ conversations: {}, earlier: {}, newer: {}, rows: [], tasks: [] });
  z.summaries = undefined;
  z.event(summary(5));
  expect(held()).toEqual([]);
  z.summaries = true;
  const sent = made();
  const close = zero.openTask("m1@peer");
  const read = zero.recent("m1@peer");
  await tick();
  // Opened, not answered yet: still nothing read, and what comes next isn't older than it.
  z.event(summary(9));
  expect(held()).toEqual([]);
  sent[0].resolve({ conversation: talk(7, ["a", "b"]), earlier: 0 });
  await read;
  expect(held()).toEqual([2]);
  z.event(summary(9));
  expect(held()).toEqual([2]);
  // Read whole and empty: a new task, shown as empty.
  truth({ conversations: {} });
  z.event({ event: "session", conversation: talk(1), earlier: 0 });
  expect(held()).toEqual([0]);
  // A read refused leaves nothing, and says so: its page shows why in the skeleton's place.
  truth({ conversations: {} });
  z.event(summary(10));
  const refused = zero.recent("m1@peer");
  await tick();
  sent[1].reject(new Error("The other Mac went offline"));
  await expect(refused).rejects.toThrow("went offline");
  expect(held()).toEqual([]);
  close();
});

// A task left keeps its newest page (40 items) to draw at once when opened again: the 8 left last, no more, and none
// held as a window far up.
test("the tasks left lately keep their newest page, 8 of them", async () => {
  const z = zero as unknown as { summaries: boolean };
  const ids = Array.from({ length: 10 }, (_, n) => `k${n}`);
  const talk = (id: string) => ({
    id,
    provider: "claude",
    cwd: "/",
    status: "idle",
    approvals: [],
    seq: 1,
    items: Array.from({ length: 50 }, (_, n) => ({
      id: `${id}-${n}`,
      kind: { type: "user", text: "x" },
    })),
  });
  truth({
    conversations: Object.fromEntries(ids.map((id) => [id, talk(id)])),
    earlier: {},
    newer: { k9: 3 },
    rows: [],
    tasks: [],
  });
  z.summaries = true;
  made();
  for (const id of ids) {
    zero.openTask(id)();
  }
  await tick();
  expect(Object.keys(zero.state.conversations).sort()).toEqual(ids.slice(1, 9));
  expect(zero.state.conversations.k8.items.length).toBe(40);
  expect(zero.state.earlier.k8).toBe(10);
  // Opened again, it is the latest left once closed: the next one left drops k1, not it.
  zero.openTask("k1")();
  truth({
    conversations: { ...zero.state.conversations, k10: talk("k10") },
  });
  zero.openTask("k10")();
  await tick();
  expect(zero.state.conversations.k2).toBeUndefined();
  expect(zero.state.conversations.k1.items.length).toBe(40);
});

// A Settings page's own read: its last answer is drawn at once when it opens again, until a change is sent.
test("a page's last read is kept until an op that may change something", async () => {
  const sent = made();
  expect(zero.answered("storage")).toBeUndefined();
  const read = zero.readKept<{ walking: boolean }>("storage");
  await tick();
  sent[0].resolve({ walking: false });
  await read;
  expect(zero.answered("storage")).toEqual({ walking: false });
  zero.request = Object.getPrototypeOf(zero).request;
  // Quiet: kept. A change (sent or not): forgotten.
  await zero.request("devices").catch(() => undefined);
  expect(zero.answered("storage")).toEqual({ walking: false });
  await zero.request("clearStorage").catch(() => undefined);
  expect(zero.answered("storage")).toBeUndefined();
});

// What the page shows, kept as it hides for the next load to draw at once: zerod's word only, the open task's newest
// page, nothing before the first read.
test("the page keeps what it showed as it hides, once zerod has answered", () => {
  const kept = new Map<string, string>();
  globalThis.localStorage = {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => kept.set(k, v),
    removeItem: (k: string) => kept.delete(k),
  } as unknown as Storage;
  const z = zero as unknown as {
    readOnce?: boolean;
    keepWhatShows: () => void;
  };
  const items = Array.from({ length: 50 }, (_, n) => ({
    id: `h-${n}`,
    kind: { type: "user", text: "x" },
  }));
  truth({
    rows: [{ session: "h1", task: "One", state: "idle", asks: [] }],
    tasks: [{ id: "h1", provider: "claude", cwd: "/" }],
    workspaces: [],
    conversations: {
      h1: {
        id: "h1",
        provider: "claude",
        cwd: "/",
        status: "idle",
        approvals: [],
        seq: 3,
        items,
      },
      h2: {
        id: "h2",
        provider: "claude",
        cwd: "/",
        status: "idle",
        approvals: [],
        seq: 1,
        items,
      },
    },
    earlier: { h1: 5 },
    newer: {},
  });
  const close = zero.openTask("h1");
  z.readOnce = undefined;
  z.keepWhatShows();
  expect(kept.size).toBe(0);
  z.readOnce = true;
  z.keepWhatShows();
  const shown = JSON.parse(kept.get("zero.shown") ?? "{}");
  expect(shown.rows.map((r: { session: string }) => r.session)).toEqual(["h1"]);
  expect(Object.keys(shown.conversations)).toEqual(["h1"]);
  expect(shown.conversations.h1.items[0].id).toBe("h-10");
  expect(shown.earlier.h1).toBe(15);
  close();
  Reflect.deleteProperty(globalThis, "localStorage");
});

// A reload draws the list kept from last time while the link comes up (69be2a91). Until zerod has answered, the page
// says it is connecting; a link that refuses this browser (forgotten, a pairing it can't see) takes the kept copy away,
// and forgotten shows the way in at once, never a list that looks in.
test("a kept list never looks in: refused, it goes; forgotten, the way in shows at once", async () => {
  const { FORGOTTEN } = await import("./remote-link");
  const kept = new Map<string, string>([["zero.shown", "{}"]]);
  globalThis.localStorage = {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => kept.set(k, v),
    removeItem: (k: string) => kept.delete(k),
  } as unknown as Storage;
  const z = zero as unknown as {
    readOnce?: boolean;
    relay?: boolean;
    key?: unknown;
    retry: ReturnType<typeof setTimeout> | null;
    refused: (error?: string) => void;
  };
  const drawn = {
    status: "connecting",
    rows: [{ session: "h1", task: "One", state: "idle", asks: [] }],
    tasks: [{ id: "h1", provider: "claude", cwd: "/" }],
    workspaces: [{ id: "zero", name: "Zero" }],
    conversations: { h1: { id: "h1" } },
    earlier: { h1: 2 },
  };
  z.readOnce = undefined;
  z.key = undefined;

  // A pairing the link can't see: tried again, but the kept copy goes.
  truth(drawn);
  z.relay = true;
  z.refused("This browser has no relay pairing");
  if (z.retry) {
    clearTimeout(z.retry);
  }
  expect(zero.state.rows).toEqual([]);
  expect(zero.state.tasks).toEqual([]);
  expect(zero.state.conversations).toEqual({});
  expect(kept.has("zero.shown")).toBe(false);

  // Forgotten: the way in, with why.
  kept.set("zero.shown", "{}");
  truth(drawn);
  z.relay = true;
  z.refused(FORGOTTEN);
  expect(zero.state.status).toBe("pairing");
  expect(zero.state.refused).toBe(FORGOTTEN);
  expect(zero.state.rows).toEqual([]);
  expect(kept.has("zero.shown")).toBe(false);

  // Once zerod has answered, a refusal of a later try leaves its list (the lost line says the rest).
  truth({ ...drawn, status: "offline" });
  z.readOnce = true;
  z.relay = true;
  z.refused("This browser has no relay pairing");
  if (z.retry) {
    clearTimeout(z.retry);
  }
  expect(zero.state.rows.length).toBe(1);
  z.readOnce = undefined;
  Reflect.deleteProperty(globalThis, "localStorage");
});

test("the lost line's tip says why the link last ended", () => {
  expect(
    lostTip({ closed: "It closed (1008: 10 phones at once at most)" })
  ).toBe(
    "Can't reach your machine. It closed (1008: 10 phones at once at most)"
  );
  expect(lostTip({})).toBe("Can't reach your machine");
  expect(lostTip({ damaged: "Zero's secrets don't parse", closed: "x" })).toBe(
    "Zero's secrets don't parse"
  );
});

// A late read fails alone; the link goes only if a `hello` sent then isn't answered either (WAIT.hello).
async function lateRead(helloAnswered: boolean) {
  truth({ conversations: {}, status: "ready" });
  const was = { request: zero.request, wait: { ...WAIT } };
  const sent = made();
  WAIT.answer = 5;
  WAIT.hello = 20;
  let dropped = 0;
  const store = zero as unknown as { unanswered: () => void; atOnce?: boolean };
  store.unanswered = () => {
    dropped += 1;
  };
  const close = zero.openTask("q-silent");
  try {
    await expect(zero.recent("q-silent")).rejects.toThrow("Zero didn't answer");
    // The read failed; the link is only asked about.
    expect(dropped).toBe(0);
    expect(sent.map((s) => s.op)).toEqual(["recent", "hello"]);
    if (helloAnswered) {
      sent[1].resolve({});
    }
    await sleep(40);
    return { dropped, atOnce: !!store.atOnce };
  } finally {
    close();
    Reflect.deleteProperty(store, "unanswered");
    store.atOnce = false;
    zero.request = was.request;
    Object.assign(WAIT, was.wait);
  }
}

test("a conversation's late read fails alone while the link answers a hello", async () => {
  expect(await lateRead(true)).toEqual({ dropped: 0, atOnce: false });
});

test("a conversation's late read gives the link up when a hello isn't answered either, and the next try is at once", async () => {
  expect(await lateRead(false)).toEqual({ dropped: 1, atOnce: true });
});

test("back after a while hidden, or online, a link that says it's in is asked with a hello; a short look away asks nothing", async () => {
  const was = zero.request;
  const sent = made();
  const z = zero as unknown as {
    woke: (stale: boolean) => void;
    checking: Promise<void> | null;
  };
  try {
    truth({ status: "ready" });
    z.woke(false);
    expect(sent).toEqual([]);
    z.woke(true);
    z.woke(true);
    // One check at a time.
    expect(sent.map((s) => s.op)).toEqual(["hello"]);
    sent[0].resolve({});
    await z.checking;
    // Not while it connects: its own limits hold there.
    truth({ status: "connecting" });
    z.woke(true);
    expect(sent.length).toBe(1);
  } finally {
    zero.request = was;
    truth({ status: "ready" });
  }
});

test("in a drop's first moments a try comes every half second, uncounted, and a request waits for the link", async () => {
  const was = { wait: WAIT.blip };
  WAIT.blip = 300;
  const z = zero as unknown as {
    closed: (socket: unknown) => void;
    socket: unknown;
    retry: ReturnType<typeof setTimeout> | null;
    retries: number;
    key: unknown;
    proved: boolean;
    connect: () => void;
  };
  const { connect } = z;
  const socket = {};
  truth({ status: "ready", tries: 0, limited: null, damaged: null });
  z.socket = socket;
  z.key = {};
  z.retries = 0;
  let tried = 0;
  z.connect = () => {
    tried += 1;
  };
  try {
    z.closed(socket);
    expect(z.retries).toBe(0);
    const asked = zero.request("list");
    // Back within the blip: the request goes out once, on the new link.
    const sent: string[] = [];
    z.socket = {
      readyState: WebSocket.OPEN,
      send: (line: string) => sent.push(line),
    };
    z.proved = true;
    truth({ status: "ready" });
    await sleep(150);
    expect(sent.length).toBe(1);
    expect(JSON.parse(sent[0]).op).toBe("list");
    await sleep(500);
    expect(tried).toBeGreaterThan(0);
    asked.catch(() => undefined);
  } finally {
    if (z.retry) {
      clearTimeout(z.retry);
    }
    z.connect = connect;
    z.socket = null;
    z.proved = false;
    z.key = undefined;
    z.retries = 0;
    WAIT.blip = was.wait;
    truth({ status: "ready", tries: 0, blip: false });
  }
});

test("a drop of a link that was in says nothing for its first moments, then the usual line", async () => {
  const was = { wait: WAIT.blip };
  WAIT.blip = 20;
  const z = zero as unknown as {
    closed: (socket: unknown) => void;
    socket: unknown;
    retry: ReturnType<typeof setTimeout> | null;
    retries: number;
    key: unknown;
  };
  const socket = {};
  truth({ status: "ready", tries: 0, limited: null, damaged: null });
  z.socket = socket;
  z.key = {};
  try {
    z.closed(socket);
    if (z.retry) {
      clearTimeout(z.retry);
    }
    expect(zero.state.status).toBe("offline");
    expect(linkWord(zero.state)).toBeNull();
    // Still nothing past a blip's few tries.
    expect(linkLost({ ...zero.state, tries: 4 })).toBe(false);
    await sleep(40);
    expect(linkWord(zero.state)).toBe("Reconnecting…");
    expect(linkLost({ ...zero.state, tries: 4 })).toBe(true);
  } finally {
    WAIT.blip = was.wait;
    z.retries = 0;
    z.key = undefined;
    truth({ status: "ready", tries: 0, blip: false });
  }
});

test("a first connect isn't a blip: Connecting… shows at once", () => {
  expect(linkWord({ status: "connecting" })).toBe("Connecting…");
  expect(linkWord({ status: "offline" })).toBe("Reconnecting…");
  expect(linkWord({ status: "ready" })).toBeNull();
});

test("only the page's own link failures are read again; zerod's refusals are said", () => {
  expect(linkFailed("Not connected to Zero")).toBe(true);
  expect(linkFailed("Zero closed the connection")).toBe(true);
  expect(linkFailed("Zero didn't answer")).toBe(true);
  expect(linkFailed("No such task q1")).toBe(false);
});

test("a task is archived while open only once it is gone from the list too, not when its kept copy is let go", () => {
  const open = { loaded: "a", id: "a", present: false, ready: true };
  // Its kept copy dropped from the page's memory as another task was left: still listed, read again.
  expect(archivedWhileOpen({ ...open, listed: true })).toBe(false);
  // Archived: zerod's change takes its row and its conversation.
  expect(archivedWhileOpen({ ...open, listed: false })).toBe(true);
  expect(archivedWhileOpen({ ...open, listed: false, loaded: "b" })).toBe(
    false
  );
  expect(archivedWhileOpen({ ...open, listed: false, present: true })).toBe(
    false
  );
});

test("the task opened as another is left keeps its copy, even when it is the oldest one kept", async () => {
  const ids = Array.from({ length: 10 }, (_, n) => `k${n}`);
  const conversation = (id: string) =>
    ({
      id,
      seq: 1,
      items: [{ id: `${id}-1`, kind: { type: "user", text: "hi" } }],
    }) as never;
  truth({
    conversations: Object.fromEntries(ids.map((id) => [id, conversation(id)])),
  });
  const was = zero.request;
  const z = zero as unknown as { summaries: boolean };
  made();
  z.summaries = true;
  try {
    // Nine left in turn: the page keeps eight, k1 the oldest of them.
    for (const id of ids.slice(0, 9)) {
      zero.openTask(id)();
    }
    // Back to k1 from k9: k9's close runs, then k1's open, as React runs them in one pass.
    const closeK9 = zero.openTask("k9");
    closeK9();
    const closeK1 = zero.openTask("k1");
    await tick();
    expect(zero.state.conversations.k1).toBeDefined();
    // Back among the open ones, it leaves eight kept: none other goes.
    expect(zero.state.conversations.k2).toBeDefined();
    closeK1();
  } finally {
    z.summaries = false;
    zero.request = was;
  }
});

test("after a new link, zerod's answer wins over a conversation held from before (its count may start lower after a restart)", async () => {
  const conversation = (seq: number, text: string) =>
    ({
      id: "q-restart",
      seq,
      items: [{ id: "q-restart-1", kind: { type: "user", text } }],
    }) as never;
  truth({ conversations: { "q-restart": conversation(50, "before") } });
  const was = zero.request;
  const sent = made();
  const close = zero.openTask("q-restart");
  try {
    (zero as unknown as { relinked: () => void }).relinked();
    const read = zero.recent("q-restart");
    await tick();
    sent[0].resolve({ conversation: conversation(3, "after"), earlier: 0 });
    await read;
    expect(zero.state.conversations["q-restart"].seq).toBe(3);
  } finally {
    close();
    zero.request = was;
  }
});

test("an earlier page asked again while it comes in is asked once, the next page once more", async () => {
  const item = (n: number) =>
    ({ id: `p-${n}`, kind: { type: "user", text: `${n}` } }) as never;
  truth({
    conversations: { "q-pages": { id: "q-pages", seq: 1, items: [item(80)] } },
    earlier: { "q-pages": 80 },
  });
  const was = zero.request;
  const sent = made();
  try {
    // Every part of the page that sees the top in reach asks at once (a render, an observer): one read goes.
    const reads = [1, 2, 3].map(() => zero.loadEarlier("q-pages"));
    await tick();
    expect(sent.map((s) => s.op)).toEqual(["items"]);
    sent[0].resolve(Array.from({ length: 40 }, (_, n) => item(40 + n)));
    await Promise.all(reads);
    expect(zero.state.conversations["q-pages"].items.length).toBe(41);
    // The page before that one: asked once more.
    const next = [zero.loadEarlier("q-pages"), zero.loadEarlier("q-pages")];
    await tick();
    expect(sent.map((s) => s.fields.before)).toEqual(["p-80", "p-40"]);
    sent[1].resolve([]);
    await Promise.all(next);
  } finally {
    zero.request = was;
  }
});

test("a later page asked again while it comes in is asked once", async () => {
  const item = (n: number) =>
    ({ id: `l-${n}`, kind: { type: "user", text: `${n}` } }) as never;
  truth({
    conversations: { "q-later": { id: "q-later", seq: 1, items: [item(0)] } },
    newer: { "q-later": 80 },
  });
  const was = zero.request;
  const sent = made();
  try {
    const reads = [1, 2].map(() => zero.loadLater("q-later"));
    await tick();
    expect(sent.map((s) => s.op)).toEqual(["window"]);
    sent[0].resolve({ items: [item(1)], later: 79 });
    await Promise.all(reads);
  } finally {
    zero.request = was;
  }
});

test("a message's box is free once zerod's item for it shows, before the send answers", async () => {
  truth({
    conversations: {
      s9: {
        id: "s9",
        provider: "claude",
        cwd: "/",
        items: [],
        approvals: [],
        status: "offline",
        seq: 1,
      },
    },
    newer: {},
    sending: [],
  });
  const { request } = zero;
  const pending = answers();
  let freed = false;
  const sent = zero.send("s9", "hi", [], [], "web-1", {}, () => {
    freed = true;
  });
  expect(freed).toBe(false);
  // zerod records the item at once, then starts the agent before it answers.
  (zero as unknown as { event: (m: unknown) => void }).event({
    event: "change",
    session: "s9",
    seq: 2,
    change: {
      type: "item",
      item: {
        id: "u1",
        status: "done",
        kind: { type: "user", text: "hi", sent: "web-1" },
      },
    },
  });
  expect(freed).toBe(true);
  pending[0].resolve(null);
  await sent;
  zero.request = request;
  truth({ conversations: {}, sending: [] });
});

test("a conversation's picture is asked for with its task and machine", async () => {
  const { request } = zero;
  const sent = made();
  const got = zero.image("/tmp/shot-there.png", 900, {
    session: "t1@72897a6a",
    device: "72897a6a",
  });
  expect(sent[0].op).toBe("image");
  expect(sent[0].fields).toEqual({
    path: "/tmp/shot-there.png",
    side: 900,
    session: "t1@72897a6a",
    device: "72897a6a",
  });
  sent[0].resolve("AAAA");
  expect(await got).toBe("data:image/jpeg;base64,AAAA");
  zero.request = request;
});

test("a conversation not read again after a new link reads itself again on its next change, once", async () => {
  // Relinked (zerod restarted), its read refused (another machine's link not up yet): it stays uncounted.
  truth({
    conversations: {
      "t1@far": {
        id: "t1@far",
        provider: "claude",
        cwd: "/",
        items: [],
        approvals: [],
        status: "idle",
        seq: -1,
      },
    },
    newer: {},
    sending: [],
  });
  const { request } = zero;
  const sent = made();
  let freed = false;
  const sending = zero.send("t1@far", "hi", [], [], "web-9", {}, () => {
    freed = true;
  });
  const event = (zero as unknown as { event: (m: unknown) => void }).event.bind(
    zero
  );
  const change = (seq: number) =>
    event({
      event: "change",
      session: "t1@far",
      seq,
      change: {
        type: "item",
        item: {
          id: "u1",
          status: "done",
          kind: { type: "user", text: "hi", sent: "web-9" },
        },
      },
    });
  change(8);
  change(9);
  await tick();
  const reads = sent.filter((s) => s.op === "recent");
  expect(reads.map((r) => r.fields.session)).toEqual(["t1@far"]);
  reads[0].resolve({
    conversation: {
      id: "t1@far",
      provider: "claude",
      cwd: "/",
      items: [
        {
          id: "u1",
          status: "done",
          kind: { type: "user", text: "hi", sent: "web-9" },
        },
      ],
      approvals: [],
      status: "working",
      seq: 9,
    },
  });
  await tick();
  expect(freed).toBe(true);
  expect(zero.state.conversations["t1@far"].seq).toBe(9);
  sent.find((s) => s.op === "send")?.resolve(null);
  await sending;
  zero.request = request;
  truth({ conversations: {}, sending: [] });
});

test("a message sent while the page holds a window of the chat: its end is read, the box is free", async () => {
  // Scrolled far up (or a jump): held as a window, 5 items below it.
  truth({
    conversations: {
      s7: {
        id: "s7",
        provider: "claude",
        cwd: "/",
        items: [
          { id: "old", status: "done", kind: { type: "user", text: "x" } },
        ],
        approvals: [],
        status: "idle",
        seq: 4,
      },
    },
    newer: { s7: 5 },
    sending: [],
  });
  const { request } = zero;
  const sent = made();
  let freed = false;
  const sending = zero.send("s7", "hi", [], [], "web-7", {}, () => {
    freed = true;
  });
  const echo = {
    id: "u7",
    status: "done",
    kind: { type: "user", text: "hi", sent: "web-7" },
  };
  (zero as unknown as { event: (m: unknown) => void }).event({
    event: "change",
    session: "s7",
    seq: 5,
    change: { type: "item", item: echo },
  });
  await tick();
  const read = sent.find((s) => s.op === "recent");
  expect(read?.fields.session).toBe("s7");
  read?.resolve({
    conversation: {
      id: "s7",
      provider: "claude",
      cwd: "/",
      items: [echo],
      approvals: [],
      status: "working",
      seq: 5,
    },
  });
  await tick();
  expect(freed).toBe(true);
  expect(zero.state.newer.s7).toBe(0);
  expect(zero.state.sending).toEqual([]);
  sent.find((s) => s.op === "send")?.resolve(null);
  await sending;
  zero.request = request;
  truth({ conversations: {}, newer: {}, sending: [] });
});

test("on another machine after its own went away, the page says which it is on, until that one is back", () => {
  const mac = (state: "online" | "offline") => ({
    addedAt: 0,
    key: "k",
    kind: "mac" as const,
    level: "",
    mac: "m4",
    name: "MacBook Pro",
    state,
    you: false,
  });
  const at = {
    status: "ready" as const,
    machine: "compute",
    awayFrom: { mac: "m4", name: "MacBook Pro" },
    devices: [mac("offline")],
  };
  expect(onAnotherLine(at)).toBe("On compute · MacBook Pro is away");
  expect(onAnotherLine({ ...at, devices: undefined })).toBe(
    "On compute · MacBook Pro is away"
  );
  expect(onAnotherLine({ ...at, devices: [mac("online")] })).toBeNull();
  expect(onAnotherLine({ ...at, awayFrom: undefined })).toBeNull();
  expect(onAnotherLine({ ...at, status: "offline" })).toBeNull();
});

test("a task of an away machine, archived: gone with its worker, held until it's back, unarchived from the list", async () => {
  const task = (id: string, parent?: string) => ({
    id,
    parent,
    provider: "claude",
    cwd: "/",
    device: "key",
    deviceName: "Box",
    status: "offline",
  });
  truth({
    conversations: {},
    rows: [],
    tasks: [task("l1@b1"), task("w1@b1", "l1@b1"), task("k1@b1")],
  });
  const sent = made();
  const archived = zero.archive("l1@b1");
  expect(zero.state.tasks.map((t) => t.id)).toEqual(["k1@b1"]);
  sent[0].resolve({ held: true, text: "Box is away: archived when it's back" });
  await archived;
  await tick();
  expect(zero.state.tasks.map((t) => t.id)).toEqual(["k1@b1"]);
  // zerod's word that they went (seq 0: a linked machine's, never opened here) changes nothing more.
  for (const session of ["l1@b1", "w1@b1"]) {
    (zero as unknown as { event: (m: unknown) => void }).event({
      event: "change",
      session,
      seq: 0,
      change: { type: "archived" },
    });
  }
  expect(zero.state.tasks.map((t) => t.id)).toEqual(["k1@b1"]);
  truth({
    archived: [{ id: "l1@b1", task: "Lead", at: 1, workers: 1, held: true }],
  });
  const back = zero.unarchive("l1@b1");
  expect(zero.state.archived).toEqual([]);
  await tick();
  sent[1].resolve(["l1@b1"]);
  await back;
  expect(sent[1]).toMatchObject({
    op: "unarchive",
    fields: { session: "l1@b1" },
  });
});
