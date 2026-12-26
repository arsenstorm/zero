import { useEffect, useSyncExternalStore } from "react";
import { useZero, zero } from "./zero";

// Tasks' dev servers, as zerod runs them (`zero server`, servers.rs): read with `servers` every few seconds while
// something on screen shows them and the page is in sight, as zerod sends no event for them yet.

export type ServerState =
  | "asleep"
  | "starting"
  | "running"
  | "failed"
  | "stopping"
  | "exposed";

// One server as zerod lists it: `task` the session it's for, `since` in ms, `link` where the user opens it.
export interface Server {
  // Stopped for going unused (Settings › Machines): zerod's state says starting meanwhile (asShown).
  asleep?: boolean;
  command: string;
  cwd: string;
  hosts: string[];
  id: string;
  link: string;
  name: string;
  port: number;
  restarts: number;
  since: number;
  state: ServerState;
  task: string;
}

export const EVERY_MS = 3000;

// The servers these tasks run (a task alone, or a lead and its workers).
export const serversOf = (all: Server[], tasks: string[]) =>
  all.filter((s) => tasks.includes(s.task));

// Its state in words and colour (classes whole for Tailwind): the mark's, and the pill's words, darker on the wash.
const looks: Record<ServerState, { word: string; tint: string; text: string }> =
  {
    starting: {
      word: "Starting",
      tint: "text-state-orange",
      text: "text-state-orange-text",
    },
    running: { word: "Running", tint: "text-green", text: "text-green" },
    failed: {
      word: "Failed",
      tint: "text-state-red",
      text: "text-state-red-text",
    },
    stopping: { word: "Stopping", tint: "text-muted", text: "text-muted" },
    exposed: { word: "Exposed", tint: "text-muted", text: "text-muted" },
    asleep: { word: "Asleep", tint: "text-muted", text: "text-muted" },
  };
export const stateLook = (state: ServerState) => looks[state] ?? looks.starting;

/** The servers as the page shows them: one asleep says so, not zerod's starting. */
export const asShown = (all: Server[]) =>
  all.map((s): Server => (s.asleep ? { ...s, state: "asleep" } : s));

const LOCALHOST = /^https?:\/\/localhost[:/]/u;
/** Whether its link has something to answer: asleep, only its name wakes it (daemon/servers.rs), never its port. */
export const linkOpens = ({ state, link }: Server) =>
  state === "asleep" ? !LOCALHOST.test(link) : state !== "stopping";

const SCHEME = /^https?:\/\//u;
const TRAILING_SLASHES = /\/+$/u;
export const linkShown = (link: string) =>
  link.replace(SCHEME, "").replace(TRAILING_SLASHES, "");

// A link by localhost says nothing of the machine it's on; one by name does (`web.compute.zero.test`).
const elsewhere = (link: string, machine?: string) =>
  machine && LOCALHOST.test(link) ? `on ${machine}` : "";

/** What its row says after its name, if anything: its state unless it runs, or the machine its link leaves out. */
export const serverNote = ({ state, link }: Server, machine?: string) =>
  state === "running" ? elsewhere(link, machine) : stateLook(state).word;

/** Its row's tip: its name, state and link in full. */
export const serverTip = ({ name, state, link }: Server, machine?: string) =>
  `${name} · ${stateLook(state).word} · ${linkShown(link)} ${elsewhere(link, machine)}`.trim();

type Doc = EventTarget & { visibilityState: DocumentVisibilityState };

// One poll for every viewer: `read` at once and every `every` ms while at least one views and the page is visible.
export function poller({
  read,
  doc,
  every = EVERY_MS,
  timers = {
    set: (f: () => void, ms: number) => setInterval(f, ms),
    clear: (id: never) => clearInterval(id),
  },
}: {
  read: () => void;
  doc: Doc;
  every?: number;
  timers?: {
    set: (f: () => void, ms: number) => unknown;
    clear: (id: never) => void;
  };
}) {
  let viewers = 0;
  let timer: unknown;
  const sync = () => {
    const on = viewers > 0 && doc.visibilityState === "visible";
    if (on && timer === undefined) {
      read();
      timer = timers.set(read, every);
    } else if (!on && timer !== undefined) {
      timers.clear(timer as never);
      timer = undefined;
    }
  };
  return {
    view() {
      viewers += 1;
      if (viewers === 1) {
        doc.addEventListener("visibilitychange", sync);
      }
      sync();
      return () => {
        viewers -= 1;
        if (!viewers) {
          doc.removeEventListener("visibilitychange", sync);
        }
        sync();
      };
    },
  };
}

// The last list read, and how many reads so far (a pane showing logs reads them again on each).
let list: Server[] = [];
let reads = 0;
const listeners = new Set<() => void>();
const changed = () => {
  for (const l of listeners) {
    l();
  }
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export async function readServers() {
  const listed = ((await zero.call("servers").catch(() => null)) ?? null) as
    | Server[]
    | null;
  if (!listed) {
    return;
  }
  const got = asShown(listed);
  reads += 1;
  // Kept as it was when nothing changed: the rows drawing it don't draw again every few seconds.
  if (JSON.stringify(got) !== JSON.stringify(list)) {
    list = got;
  }
  changed();
}

let poll: ReturnType<typeof poller> | undefined;

// The servers, polled while this is mounted (and the link is up).
export function useServers() {
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (!ready) {
      return;
    }
    poll ??= poller({ read: readServers, doc: document });
    return poll.view();
  }, [ready]);
  return useSyncExternalStore(subscribe, () => list);
}

export const useServerReads = () =>
  useSyncExternalStore(subscribe, () => reads);

// Restart or Stop, as the user: `session` is the task the server shows on (zerod asks for one; the user may act on
// any). The list is read again at once.
export async function serverDo(
  op: "serverRestart" | "serverStop",
  server: Server
) {
  try {
    const fields = { session: server.task, server: { name: server.name } };
    // Each op named as a literal, so the mock's check finds both (mock.test.ts).
    await (op === "serverStop"
      ? zero.call("serverStop", fields)
      : zero.call("serverRestart", fields));
  } finally {
    readServers();
  }
}

export async function serverLog(server: Server, lines: number) {
  const got = (await zero.call("serverLogs", {
    session: server.task,
    server: { name: server.name, lines },
  })) as { log?: string } | null;
  return got?.log ?? "";
}
