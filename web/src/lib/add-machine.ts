// Add a machine (zero login's link, PLAN "add a new machine" 3.1): once the console has paired with a machine N in no
// account and N is attached, N is linked to every machine this browser is paired with, as a person would on two Add a
// Mac pages: `pairCode` on M, `pairWith` on N with that link, then both check codes read and compared here. Equal,
// Pair on both; different, Cancel on both. Never a machine the account only lists: a stolen session reaches none.
// The steps take their machines as callers, so the page's link, a second link (remote-link.ts sideLink) and the
// tests' fakes are alike.

export interface Caller {
  call: (op: string, fields?: Record<string, unknown>) => Promise<unknown>;
}

interface Waiting {
  check: string;
  id: string;
  name: string;
}

const waitingOn = async (machine: Caller) =>
  ((await machine.call("tunnel")) as { pairings?: Waiting[] } | null)
    ?.pairings ?? [];

const sleep = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

export type Linked = { state: "linked" } | { state: "refused"; said: string };

/** N linked to M. M's pairing is the one that appears there after N's pairWith (any waiting from before is never
 *  answered); none or several, the link isn't taken. `pairConfirm` answers once both sides said, so both go at once. */
export async function linkPair(
  n: Caller,
  m: Caller,
  names: { n: string; m: string },
  wait = sleep
): Promise<Linked> {
  const before = new Set((await waitingOn(m)).map((p) => p.id));
  const { link } = (await m.call("pairCode", { args: { kind: "mac" } })) as {
    link: string;
  };
  const theirs = (await n.call("pairWith", { args: { link } })) as {
    check: string;
    pairing: string;
  };
  // ponytail: 10 s for M to see N dial; a relay slower than that refuses the link (Try again).
  const poll = async (left: number): Promise<Waiting[]> => {
    const fresh = (await waitingOn(m)).filter((p) => !before.has(p.id));
    if (fresh.length || left <= 1) {
      return fresh;
    }
    await wait(500);
    return poll(left - 1);
  };
  const mine = await poll(20);
  const same = mine.length === 1 && mine[0].check === theirs.check;
  const confirm = (machine: Caller, pairing: string) =>
    machine.call("pairConfirm", { args: { pairing, ok: same } });
  const ends = await Promise.allSettled([
    confirm(n, theirs.pairing),
    ...mine.map((p) => confirm(m, p.id)),
  ]);
  if (!same) {
    return {
      state: "refused",
      said: `${names.n} and ${names.m} couldn't link safely. Try again.`,
    };
  }
  const refused = ends.find((e) => e.status === "rejected");
  return refused
    ? {
        state: "refused",
        said:
          refused.reason instanceof Error
            ? refused.reason.message
            : String(refused.reason),
      }
    : { state: "linked" };
}

/** The machines to link N to: this browser's pairings (one each), never N, nor one N links already. */
export const targets = (
  paired: { mac: string }[],
  n: string,
  linkedToN: string[]
) => [
  ...new Set(
    paired
      .map((p) => p.mac)
      .filter((mac) => mac !== n && !linkedToN.includes(mac))
  ),
];

/** N's other browsers and phones (the kinds a link gives every machine), never this one: removed at Add unless kept. */
export const othersOf = <R extends { kind: string; you: boolean }>(rows: R[]) =>
  rows.filter((r) => !r.you && (r.kind === "browser" || r.kind === "phone"));

/** A machine's line while it links: fixed words per state. */
export interface Row {
  mac: string;
  name: string;
  said?: string;
  state:
    | "linking"
    | "linked"
    | "refused"
    | "silent"
    | "offline"
    | "later"
    | "unjoined";
}

/** A row that failed: Retry links it again, or it is kept for a later load. */
export const failed = (row: Row) =>
  row.state === "refused" || row.state === "silent";

/** An M that wasn't connected at Add: linked to N on a later page load, once both are. */
export interface Later {
  /** Not joined at Add (it wasn't connected): kept until this browser is in it (joined from the account page). */
  join?: boolean;
  m: string;
  mName: string;
  n: string;
  nName: string;
}
const same = (a: Later, n: string, m: string) => a.n === n && a.m === m;
export const laterAdded = (list: Later[], one: Later) =>
  list.some((l) => same(l, one.n, one.m)) ? list : [...list, one];
export const laterLinked = (list: Later[], n: string, m: string) =>
  list.filter((l) => !same(l, n, m));
/** Only rows whose two machines this browser is still paired with; one not joined yet needs only N. */
export const laterKept = (list: Later[], paired: string[]) =>
  list.filter((l) => paired.includes(l.n) && (l.join || paired.includes(l.m)));

// One step after another, never two at once: a machine takes one pairing at a time.
const inTurn = <T>(items: T[], step: (item: T, at: number) => Promise<void>) =>
  items.reduce<Promise<void>>(
    (chain, item, at) => chain.then(() => step(item, at)),
    Promise.resolve()
  );

export interface Io {
  later: (change: (list: Later[]) => Later[]) => void;
  /** How long one machine's link may take, in ms (LIMIT). */
  limit?: number;
  n: Caller;
  /** A caller on that machine, or null when it isn't connected. */
  reach: (mac: string) => Promise<Caller | null>;
  wait?: (ms: number) => Promise<void>;
}

/** A row's time: pairCode, pairWith, M's 10 s to see N dial, and both confirms. Past it: "<M> didn't answer". */
export const LIMIT = 30_000;

const SILENT = Symbol("silent");
const within = <T>(work: Promise<T>, ms: number) =>
  new Promise<T | typeof SILENT>((done, fail) => {
    const timer = setTimeout(() => done(SILENT), ms);
    work.then(
      (v) => {
        clearTimeout(timer);
        done(v);
      },
      (e) => {
        clearTimeout(timer);
        fail(e);
      }
    );
  });

/** One machine linked to N, as its row ends: linked, refused, silent past the limit, or offline (kept for later).
 *  Retry calls it again. ponytail: a silent link's pairings stay waiting on both machines until zerod's 5 minutes end;
 *  a Retry meanwhile may be refused by them. */
export async function linkOne(
  n: { mac: string; name: string },
  m: { mac: string; name: string },
  io: Io,
  reached?: Caller | null
): Promise<Row> {
  const there = reached === undefined ? await io.reach(m.mac) : reached;
  if (!there) {
    io.later((list) =>
      laterAdded(list, { n: n.mac, nName: n.name, m: m.mac, mName: m.name })
    );
    return { ...m, state: "offline" };
  }
  const done = await within(
    linkPair(io.n, there, { n: n.name, m: m.name }, io.wait),
    io.limit ?? LIMIT
  ).catch((e: Error): Linked => ({ state: "refused", said: e.message }));
  if (done === SILENT) {
    return { ...m, state: "silent", said: `${m.name} didn't answer.` };
  }
  if (done.state === "linked") {
    io.later((list) => laterLinked(list, n.mac, m.mac));
  }
  return { ...m, ...done };
}

/** Every M in turn (one pairing on N at a time), each row shown as it changes. */
export async function linkAll(
  n: { mac: string; name: string },
  ms: { mac: string; name: string }[],
  io: Io,
  show: (rows: Row[]) => void
) {
  let rows: Row[] = ms.map((m) => ({ ...m, state: "linking" }));
  const set = (mac: string, row: Partial<Row>) => {
    rows = rows.map((r) => (r.mac === mac ? { ...r, ...row } : r));
    show(rows);
  };
  show(rows);
  const reached = await Promise.all(ms.map((m) => io.reach(m.mac)));
  await inTurn(ms, async (m, at) => {
    set(m.mac, await linkOne(n, m, io, reached[at]));
  });
}

/** A browser in no machine yet (none paired but N): the account's other machines, joined with the Secret Key before
 *  Add links N to them (PLAN 7.4). A browser in any already links to the ones it is in, and joins none. */
export const toJoin = <M extends { mac: string }>(
  paired: string[],
  n: string,
  listed: M[]
) => (paired.some((p) => p !== n) ? [] : listed.filter((m) => m.mac !== n));

/** Add's steps, in this order: N's other browsers removed, N attached, the account's machines joined (a browser in
 *  none yet), then N linked to the machines this browser is in by then. */
export async function runAdd(io: {
  attach: () => Promise<void>;
  join: () => Promise<void>;
  link: (ms: { mac: string; name: string }[]) => Promise<void>;
  remove: () => Promise<void>;
  targets: () => Promise<{ mac: string; name: string }[]>;
}) {
  await io.remove();
  await io.attach();
  await io.join();
  await io.link(await io.targets());
}

/** On a page load: each machine kept for later linked to its N once both answer; gone once linked, or once N links it
 *  already. Never fails: one not reached stays for the next load. */
export async function linkLater(
  list: Later[],
  paired: string[],
  io: Omit<Io, "n">
) {
  const kept = laterKept(list, paired);
  if (kept.length !== list.length) {
    io.later(() => kept);
  }
  await inTurn(kept, async (one) => {
    if (!paired.includes(one.m)) {
      return;
    }
    const [n, m] = await Promise.all([io.reach(one.n), io.reach(one.m)]);
    if (!(n && m)) {
      return;
    }
    const rows = ((await n.call("devices").catch(() => null)) ?? []) as {
      mac?: string | null;
    }[];
    const done = rows.some((r) => r.mac === one.m)
      ? { state: "linked" }
      : await linkPair(n, m, { n: one.nName, m: one.mName }, io.wait).catch(
          () => null
        );
    if (done?.state === "linked") {
      io.later((now) => laterLinked(now, one.n, one.m));
    }
  });
}
