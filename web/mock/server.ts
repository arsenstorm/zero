// A stand-in for zero-beta while it's built: the ops the web UI uses, answered as zerod answers a device, and an agent
// that streams a reply to every message. `bun mock` (port 5198); the dev server proxies /ws here.
type Json = Record<string, any>;

const CODE = "483920";
const secrets = new Set<string>();
const sockets = new Set<any>();
let tries = 0;

const now = () => Date.now();
const minutes = (n: number) => now() - n * 60_000;

type Session = Json & { id: string; items: Json[]; seq: number; status: string };
const sessions = new Map<string, Session>();
const asks: Json[] = [];

function session(id: string, label: string, status: string, items: Json[]): Session {
  const s = { id, provider: "claude", cwd: "/Users/you/Zero", permissions: "auto", label, status, items, approvals: [], questions: [], seq: 1, workspace: "zero" };
  sessions.set(id, s);
  return s;
}

const user = (id: string, text: string, at: number) => ({ id, kind: { type: "user", text }, status: "done", at });
const agent = (id: string, text: string, at: number, finalAnswer = true) => ({ id, kind: { type: "agent", text, finalAnswer }, status: "done", at });
const command = (id: string, cmd: string, at: number, status = "done") => ({ id, kind: { type: "command", command: cmd, cwd: "/Users/you/Zero", output: "", exitCode: status === "done" ? 0 : null }, status, at });

session("s-dark", "Add dark mode to Settings", "idle", [
  user("d1", "Add a dark mode switch to Settings.", minutes(12)),
  { id: "d2", kind: { type: "reasoning", text: "Looking at how Settings stores its preferences." }, status: "done", at: minutes(11) },
  command("d3", "rg -n theme src/settings", minutes(10)),
  agent("d4", "The switch is in. One thing first: should the old toggle in the header stay as well?", minutes(4)),
]);
asks.push({
  id: "ask-1", kind: "choice", title: "Keep the old toggle in the header?", body: "Settings has the new switch. The header's toggle does the same thing.",
  options: ["Keep it", "Remove it", "Something else…"], consequences: ["Both stay; Settings' switch comes first", "One switch, in Settings"],
  why: "People have it in muscle memory", state: "waiting", output: "", agent: { name: "zerod-s-dark", host: "mac" },
});
session("s-spec", "Fix the flaky checkout spec", "working", [
  user("f1", "The checkout spec fails one run in five. Find out why and fix it.", minutes(17)),
  command("f2", "bin/rspec spec/checkout_spec.rb --seed 4821", minutes(15)),
  agent("f3", "It's a race on the cart's total: the spec reads it before the recalculation lands. The fix is on the branch.", minutes(3)),
  user("f4", "Nice. Run the whole suite.", minutes(2)),
  agent("f5", "Running the whole suite now; it takes about four minutes.", minutes(1), false),
  command("f6", "bin/rspec", minutes(1), "running"),
]);
session("s-readme", "Tidy the README", "idle", [
  user("r1", "Tidy the README: shorter install steps, and a section on the CLI.", minutes(90)),
  command("r2", "wc -l README.md", minutes(89)),
  agent("r3", "Done. The install steps are three lines now, and **The CLI** lists every command with one example each:\n\n| Command | What it does |\n|---|---|\n| `zero ask` | Asks the user |\n| `zero note` | Says where the task stands |\n\nNothing else changed.\n\n[zero: done]", minutes(80)),
]);

function row(s: Session) {
  const waiting = asks.filter((a) => a.agent.name === `zerod-${s.id}` && a.state === "waiting");
  const state = waiting.length ? "needsYou" : s.status === "working" ? "working" : s.label === "Tidy the README" ? "done" : "answered";
  return { session: s.id, task: s.label, workspace: "zero", provider: s.provider, at: s.items.at(-1)?.at ?? now(), place: "", online: true, state, own: state, asks: waiting.map((a) => ({ id: a.id, title: a.title, kind: a.kind })), workers: 0 };
}

const send = (ws: any, message: Json) => ws.send(JSON.stringify(message));
const everyone = (message: Json) => sockets.forEach((ws) => ws.data.subscribed && send(ws, message));
const board = () => everyone({ event: "board", rows: [...sessions.values()].map(row) });

function change(s: Session, change: Json) {
  s.seq += 1;
  if (change.type === "item") {
    const at = s.items.findIndex((i) => i.id === change.item.id);
    if (at < 0) s.items.push(change.item);
    else s.items[at] = change.item;
  } else if (change.type === "delta") {
    const item = s.items.find((i) => i.id === change.item);
    if (item) item.kind.text += change.text;
  } else if (change.type === "status") s.status = change.status;
  everyone({ event: "change", session: s.id, seq: s.seq, change });
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// The fake agent: a step, then its answer read out a few words at a time.
async function turn(s: Session, reply: string) {
  change(s, { type: "status", status: "working" });
  board();
  await sleep(300);
  const step = command(`c-${now()}`, "rg -n TODO", now(), "running");
  change(s, { type: "item", item: step });
  await sleep(500);
  change(s, { type: "item", item: { ...step, status: "done", kind: { ...step.kind, exitCode: 0 } } });
  const id = `a-${now()}`;
  change(s, { type: "item", item: agent(id, "", now()) });
  for (const word of reply.split(/(?<= )/)) {
    await sleep(40);
    change(s, { type: "delta", item: id, text: word });
  }
  change(s, { type: "status", status: "idle" });
  board();
}

// As zero-beta's fake agent: "ask me" asks Yes or No first; anything else is answered "Fake reply to: <words>".
function respond(s: Session, text: string) {
  if (!/ask me/i.test(text)) return void turn(s, `Fake reply to: ${text}`);
  const ask = { id: `ask-${now()}`, kind: "choice", title: "Which one?", body: "", options: ["Yes", "No"], state: "waiting", output: "", agent: { name: `zerod-${s.id}`, host: "mac" } };
  asks.push(ask);
  everyone({ event: "ask", ask });
  change(s, { type: "status", status: "waiting" });
  board();
}

const ops: Record<string, (ws: any, r: Json) => unknown> = {
  hello: () => ({ version: 1 }),
  board: () => [...sessions.values()].map(row),
  workspaces: () => [{ id: "zero", name: "Zero" }, { id: "acme", name: "Acme Web" }],
  subscribe: (ws) => ((ws.data.subscribed = true), null),
  inbox: (ws) => (send(ws, { event: "asks", asks, offline: [], reachable: [] }), null),
  recent: (_ws, r) => {
    const s = sessions.get(r.session);
    if (!s) throw new Error("No such task");
    return { conversation: s, earlier: 0 };
  },
  send: (_ws, r) => {
    const s = sessions.get(r.session);
    if (!s) throw new Error("No such task");
    change(s, { type: "item", item: { id: `u-${now()}`, kind: { type: "user", text: r.text, sent: r.item }, status: "done", at: now() } });
    respond(s, r.text);
    return null;
  },
  start: (_ws, r) => {
    const id = `s-${now()}`;
    const s = session(id, r.prompt.split(" ").slice(0, 5).join(" "), "starting", []);
    s.provider = r.provider;
    board();
    setTimeout(() => {
      change(s, { type: "item", item: user(`u-${now()}`, r.prompt, now()) });
      respond(s, r.prompt);
    }, 200);
    return { session: id };
  },
  choose: (_ws, r) => answer(r.ask, r.ask && asks.find((a) => a.id === r.ask)?.options[r.option]),
  answerAsk: (_ws, r) => answer(r.ask, r.text),
  reply: (_ws, r) => answer(r.ask, r.text),
};

function answer(id: string, said: string) {
  const ask = asks.find((a) => a.id === id);
  if (!ask || ask.state !== "waiting") throw new Error("That ask isn't waiting");
  ask.state = "answered";
  ask.answer = said;
  everyone({ event: "ask", ask });
  const s = sessions.get(ask.agent.name.replace("zerod-", ""))!;
  change(s, { type: "item", item: user(`g-${now()}`, `<!-- from: zero -->\nThe user answered your ask ${id} ("${ask.title}"): ${said}`, now()) });
  turn(s, `You chose ${said}.`);
  return null;
}

type Socket = { proved: boolean; subscribed: boolean };

Bun.serve<Socket>({
  port: 5198,
  hostname: "127.0.0.1",
  async fetch(req, server) {
    const path = new URL(req.url).pathname;
    if (path === "/pair" && req.method === "POST") {
      const { code } = (await req.json()) as { code: string };
      if (tries >= 5) return Response.json({ error: "That code was used or has expired. Start zero-beta serve again for a new one." }, { status: 410 });
      if (String(code).replace(/[\s-]/g, "") !== CODE) {
        tries++;
        return Response.json({ error: "That code isn't right." }, { status: 403 });
      }
      const secret = crypto.randomUUID();
      secrets.add(secret);
      return Response.json({ secret });
    }
    if (path === "/ws" && server.upgrade(req, { data: { proved: false, subscribed: false } })) return;
    // The built UI, as zero-beta serves it: a file if there is one, else index.html for the app's own routes.
    const file = Bun.file(`${import.meta.dir}/../dist${path}`);
    return new Response(path !== "/" && (await file.exists()) ? file : Bun.file(`${import.meta.dir}/../dist/index.html`));
  },
  websocket: {
    open(ws) {
      sockets.add(ws);
    },
    close(ws) {
      sockets.delete(ws);
    },
    message(ws, raw) {
      const r = JSON.parse(String(raw));
      if (!ws.data.proved) {
        if (r.op === "auth" && secrets.has(r.secret)) return (ws.data.proved = true), send(ws, { event: "authed" });
        send(ws, { event: "refused", error: "This browser isn't paired." });
        return ws.close();
      }
      const reply = (result: unknown) => send(ws, { id: r.id, ok: true, result });
      const refuse = (error: string) => send(ws, { id: r.id, ok: false, error });
      const op = ops[r.op];
      if (!op) return refuse(`${r.op} isn't open to this device`);
      try {
        reply(op(ws, r));
      } catch (e) {
        refuse(e instanceof Error ? e.message : String(e));
      }
    },
  },
});
console.log(`Zero's mock on http://127.0.0.1:5198. Pairing code: ${CODE}`);
