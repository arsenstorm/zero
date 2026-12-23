import { expect, test } from "bun:test";
import {
  type Caller,
  type Later,
  laterAdded,
  laterKept,
  laterLinked,
  linkAll,
  linkLater,
  linkOne,
  linkPair,
  othersOf,
  type Row,
  runAdd,
  targets,
  toJoin,
} from "./add-machine";

// A machine's zerod as the steps see it: its ops' answers, and the calls it was asked.
function machine(
  name: string,
  check: string,
  { slow = 0, fail = {} as Record<string, string> } = {}
) {
  const asked: { op: string; args?: Record<string, unknown> }[] = [];
  let waiting: { id: string; check: string; name: string }[] = [];
  let polls = 0;
  const caller: Caller = {
    call: (op, fields = {}) => {
      const args = fields.args as Record<string, unknown> | undefined;
      asked.push({ op, args });
      if (fail[op]) {
        return Promise.reject(new Error(fail[op]));
      }
      if (op === "tunnel") {
        polls += 1;
        // The pairing a pairWith made shows here after `slow` polls, as zerod's does once the other side dialled.
        return Promise.resolve({
          pairings:
            polls > slow
              ? waiting
              : waiting.filter((p) => p.id !== `${name}-new`),
        });
      }
      if (op === "pairCode") {
        return Promise.resolve({
          link: `zero://pair?mac=${name}`,
          code: "1",
          until: 0,
        });
      }
      if (op === "pairWith") {
        return Promise.resolve({ pairing: `${name}-p`, check, name: "M" });
      }
      if (op === "pairConfirm") {
        return args?.ok
          ? Promise.resolve({ key: "k" })
          : Promise.reject(new Error("Cancelled: neither Mac keeps the other"));
      }
      return Promise.resolve(null);
    },
  };
  return {
    caller,
    asked,
    // The other side dialled: its pairing waits here with this check.
    dialled: (c: string) => {
      waiting = [...waiting, { id: `${name}-new`, check: c, name: "N" }];
    },
    old: () => {
      waiting = [{ id: `${name}-old`, check: "ZZZ-ZZZ", name: "Other" }];
    },
  };
}

const confirms = (asked: { op: string; args?: Record<string, unknown> }[]) =>
  asked
    .filter((a) => a.op === "pairConfirm")
    .map((a) => [a.args?.pairing, a.args?.ok]);

const noWait = () => Promise.resolve();

// N answers pairWith by dialling M: M's pairing appears with M's own check.
function linkedPair(nCheck: string, mCheck: string, slow = 0) {
  const n = machine("n", nCheck);
  const m = machine("m", mCheck, { slow });
  const pairWith = n.caller.call;
  n.caller.call = (op, fields) => {
    if (op === "pairWith") {
      m.dialled(mCheck);
    }
    return pairWith(op, fields);
  };
  return { n, m };
}

test("equal check codes: yes on both sides, linked", async () => {
  const { n, m } = linkedPair("ABC-234", "ABC-234", 2);
  m.old();
  const done = await linkPair(
    n.caller,
    m.caller,
    { n: "M1", m: "MacBook" },
    noWait
  );
  expect(done).toEqual({ state: "linked" });
  expect(confirms(n.asked)).toEqual([["n-p", true]]);
  // Only the pairing the pairWith made: one waiting from before is never answered.
  expect(confirms(m.asked)).toEqual([["m-new", true]]);
  expect(m.asked.find((a) => a.op === "pairCode")?.args).toEqual({
    kind: "mac",
  });
  expect(n.asked.find((a) => a.op === "pairWith")?.args).toEqual({
    link: "zero://pair?mac=m",
  });
});

test("different check codes: no on both sides, and the page says so", async () => {
  const { n, m } = linkedPair("ABC-234", "XYZ-789");
  const done = await linkPair(
    n.caller,
    m.caller,
    { n: "M1", m: "MacBook" },
    noWait
  );
  expect(done).toEqual({
    state: "refused",
    said: "M1 and MacBook couldn't link safely. Try again.",
  });
  expect(confirms(n.asked)).toEqual([["n-p", false]]);
  expect(confirms(m.asked)).toEqual([["m-new", false]]);
});

test("no pairing shows on the machine that made the link: no on N's side, refused", async () => {
  const n = machine("n", "ABC-234");
  const m = machine("m", "ABC-234");
  const done = await linkPair(
    n.caller,
    m.caller,
    { n: "M1", m: "MacBook" },
    noWait
  );
  expect(done.state).toBe("refused");
  expect(confirms(n.asked)).toEqual([["n-p", false]]);
  expect(confirms(m.asked)).toEqual([]);
});

test("only machines this browser is paired with, never N, nor one N links already", () => {
  const paired = [{ mac: "n" }, { mac: "a" }, { mac: "b" }, { mac: "a" }];
  // A machine only the account lists ("c") isn't in the pairings at all, so it is never a target.
  expect(targets(paired, "n", ["b"])).toEqual(["a"]);
});

test("N's other browsers and phones, never this one, nor its Macs", () => {
  const rows = [
    { key: "1", kind: "browser", name: "Chrome", you: true },
    { key: "2", kind: "browser", name: "Agent's Chrome", you: false },
    { key: "3", kind: "phone", name: "iPhone", you: false },
    { key: "4", kind: "mac", name: "Studio", you: false },
    { key: "5", kind: "extension", name: "Zero for Chrome", you: false },
  ];
  expect(othersOf(rows).map((r) => r.key)).toEqual(["2", "3"]);
});

test("linkAll: rows in place, an offline machine kept for later, a link refused said", async () => {
  const { n, m } = linkedPair("ABC-234", "ABC-234");
  const bad = machine("bad", "XYZ-789");
  let later: Later[] = [];
  const shown: Row[][] = [];
  await linkAll(
    { mac: "n", name: "M1" },
    [
      { mac: "m", name: "MacBook" },
      { mac: "off", name: "Studio" },
      { mac: "bad", name: "Mini" },
    ],
    {
      n: n.caller,
      reach: (mac) =>
        Promise.resolve(
          ({ m: m.caller, bad: bad.caller } as Record<string, Caller>)[mac] ??
            null
        ),
      later: (change) => {
        later = change(later);
      },
      wait: noWait,
    },
    (rows) => shown.push(rows)
  );
  expect(shown[0].map((r) => r.state)).toEqual([
    "linking",
    "linking",
    "linking",
  ]);
  expect(shown.at(-1)).toEqual([
    { mac: "m", name: "MacBook", state: "linked" },
    { mac: "off", name: "Studio", state: "offline" },
    {
      mac: "bad",
      name: "Mini",
      state: "refused",
      said: "M1 and Mini couldn't link safely. Try again.",
    },
  ]);
  expect(later).toEqual([{ n: "n", nName: "M1", m: "off", mName: "Studio" }]);
});

test("the later list: added once, gone once linked, gone when either machine is no longer paired or N links it", () => {
  const one = { n: "n", nName: "M1", m: "off", mName: "Studio" };
  let list = laterAdded([], one);
  expect(laterAdded(list, one)).toEqual([one]);
  list = laterAdded(list, { ...one, m: "b", mName: "Mini" });
  expect(laterLinked(list, "n", "off").map((l) => l.m)).toEqual(["b"]);
  expect(laterKept(list, ["n", "off", "b"]).length).toBe(2);
  // M removed here, or N removed here: its rows go.
  expect(laterKept(list, ["n", "b"]).map((l) => l.m)).toEqual(["b"]);
  expect(laterKept(list, ["off", "b"])).toEqual([]);
});

test("linkLater: linked once both answer, dropped when N links it already, kept while one is off", async () => {
  const { n, m } = linkedPair("ABC-234", "ABC-234");
  const devicesOf = n.caller.call;
  const already: Caller = {
    call: (op, fields) =>
      op === "devices"
        ? Promise.resolve([{ kind: "mac", mac: "x" }])
        : devicesOf(op, fields),
  };
  let list: Later[] = [
    { n: "n", nName: "M1", m: "m", mName: "MacBook" },
    { n: "n2", nName: "M2", m: "x", mName: "Mini" },
    { n: "n", nName: "M1", m: "off", mName: "Studio" },
    { n: "n", nName: "M1", m: "gone", mName: "Old" },
  ];
  await linkLater(list, ["n", "n2", "m", "x", "off"], {
    reach: (mac) =>
      Promise.resolve(
        (
          { n: n.caller, m: m.caller, n2: already, x: m.caller } as Record<
            string,
            Caller
          >
        )[mac] ?? null
      ),
    later: (change) => {
      list = change(list);
    },
    wait: noWait,
  });
  expect(list).toEqual([{ n: "n", nName: "M1", m: "off", mName: "Studio" }]);
});

test("both confirms go at once: each side answers only after the other said yes, as zerod's pairConfirm does", async () => {
  const { n, m } = linkedPair("ABC-234", "ABC-234");
  const both = Promise.withResolvers<void>();
  let said = 0;
  // Never answered until the other side's confirm is asked: a page that awaited one first would hang here.
  const held = (side: Caller) => {
    const { call } = side;
    side.call = async (op, fields) => {
      if (op === "pairConfirm") {
        said += 1;
        if (said === 2) {
          both.resolve();
        }
        await both.promise;
      }
      return call(op, fields);
    };
  };
  held(n.caller);
  held(m.caller);
  const done = await linkPair(
    n.caller,
    m.caller,
    { n: "M1", m: "MacBook" },
    noWait
  );
  expect(done).toEqual({ state: "linked" });
});

test("a row that doesn't answer in its time says so, and Retry links it", async () => {
  const silent: Caller = { call: () => new Promise(() => undefined) };
  const io = { later: () => undefined, wait: noWait, limit: 20 };
  const late = await linkOne(
    { mac: "n", name: "M1" },
    { mac: "m", name: "MacBook" },
    { ...io, n: silent, reach: () => Promise.resolve(silent) }
  );
  expect(late).toEqual({
    mac: "m",
    name: "MacBook",
    state: "silent",
    said: "MacBook didn't answer.",
  });
  const { n, m } = linkedPair("ABC-234", "ABC-234");
  expect(
    await linkOne(
      { mac: "n", name: "M1" },
      { mac: "m", name: "MacBook" },
      {
        ...io,
        limit: 1000,
        n: n.caller,
        reach: () => Promise.resolve(m.caller),
      }
    )
  ).toEqual({ mac: "m", name: "MacBook", state: "linked" });
});

test("a browser in no machine yet joins the account's others; one in any already joins none", () => {
  const listed = [{ mac: "n" }, { mac: "a" }, { mac: "b" }];
  expect(toJoin(["n"], "n", listed)).toEqual([{ mac: "a" }, { mac: "b" }]);
  expect(toJoin([], "n", listed)).toEqual([{ mac: "a" }, { mac: "b" }]);
  expect(toJoin(["n", "a"], "n", listed)).toEqual([]);
});

test("Add in order: others removed, attached, the machines joined, then linked to the machines joined", async () => {
  const done: string[] = [];
  let joined = false;
  await runAdd({
    remove: () => {
      done.push("remove");
      return Promise.resolve();
    },
    attach: () => {
      done.push("attach");
      return Promise.resolve();
    },
    join: () => {
      joined = true;
      done.push("join");
      return Promise.resolve();
    },
    targets: () => Promise.resolve(joined ? [{ mac: "a", name: "A" }] : []),
    link: (ms) => {
      done.push(`link ${ms.map((m) => m.mac).join()}`);
      return Promise.resolve();
    },
  });
  expect(done).toEqual(["remove", "attach", "join", "link a"]);
});

test("a machine not joined at Add stays on the later list until this browser is in it, then links", async () => {
  const { n, m } = linkedPair("ABC-234", "ABC-234");
  const one: Later = { n: "n", nName: "M1", m: "m", mName: "Mini", join: true };
  // Not in it yet: kept while N is paired here, dropped once N isn't.
  expect(laterKept([one], ["n"])).toEqual([one]);
  expect(laterKept([one], ["m"])).toEqual([]);
  let list = [one];
  const io = {
    reach: (mac: string) =>
      Promise.resolve(
        ({ n: n.caller, m: m.caller } as Record<string, Caller>)[mac] ?? null
      ),
    later: (change: (l: Later[]) => Later[]) => {
      list = change(list);
    },
    wait: noWait,
  };
  await linkLater(list, ["n"], io);
  expect(list).toEqual([one]);
  // Joined since (from the account page): linked on the next load, and gone from the list.
  await linkLater(list, ["n", "m"], io);
  expect(list).toEqual([]);
});
