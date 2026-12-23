import { expect, test } from "bun:test";
import { cameOn, moveId, relabel, shortOf } from "./relabel";

test("a machine's short is its key's first 4 bytes in hex, as federation's", () => {
  const key = btoa(String.fromCharCode(0x72, 0x89, 0x7a, 0x6a, 1, 2, 3));
  expect(shortOf(key)).toBe("72897a6a");
});

test("on a machine change, the old machine's plain ids gain its short and the new one's lose theirs", () => {
  expect(moveId("t1", "aaaa", "bbbb")).toBe("t1@aaaa");
  expect(moveId("t2@bbbb", "aaaa", "bbbb")).toBe("t2");
  expect(moveId("t3@cccc", "aaaa", "bbbb")).toBe("t3@cccc");
});

const store = (entries: Record<string, string>) => {
  const kept = new Map(Object.entries(entries));
  return {
    kept,
    get length() {
      return kept.size;
    },
    key: (i: number) => [...kept.keys()][i] ?? null,
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => {
      kept.set(k, v);
    },
    removeItem: (k: string) => {
      kept.delete(k);
    },
  };
};

test("the open route, kept places, opened rows, drafts and scroll places follow the ids to the new machine", () => {
  const s = store({
    "zero.places": JSON.stringify({ zero: "t1", billing: "t2@bbbb" }),
    "zero.opened": JSON.stringify(["t1", "t3@cccc"]),
    "zero.draft.t1": "hello",
    "zero.draft.t1.images": '["/a.png"]',
    "zero.draft.t2@bbbb": "there",
    "zero.scrollPlaces": JSON.stringify([
      ["t1", "i1", 4],
      ["t2@bbbb", "i2", 0],
    ]),
    "zero.sort": "state",
  });
  expect(relabel(s, "aaaa", "bbbb", "/t/t1")).toBe("/t/t1@aaaa");
  expect(JSON.parse(s.kept.get("zero.places") ?? "")).toEqual({
    zero: "t1@aaaa",
    billing: "t2",
  });
  expect(JSON.parse(s.kept.get("zero.opened") ?? "")).toEqual([
    "t1@aaaa",
    "t3@cccc",
  ]);
  expect(s.kept.get("zero.draft.t1@aaaa")).toBe("hello");
  expect(s.kept.get("zero.draft.t1@aaaa.images")).toBe('["/a.png"]');
  expect(s.kept.get("zero.draft.t2")).toBe("there");
  expect(s.kept.has("zero.draft.t1")).toBe(false);
  expect(s.kept.has("zero.draft.t2@bbbb")).toBe(false);
  expect(JSON.parse(s.kept.get("zero.scrollPlaces") ?? "")).toEqual([
    ["t1@aaaa", "i1", 4],
    ["t2", "i2", 0],
  ]);
  expect(s.kept.get("zero.sort")).toBe("state");
  // A page that isn't a task's: as it was; a task's sub-page keeps its tail.
  expect(relabel(store({}), "aaaa", "bbbb", "/later")).toBe("/later");
  expect(relabel(store({}), "aaaa", "bbbb", "/t/t2%40bbbb/files")).toBe(
    "/t/t2/files"
  );
});

const at = (...args: Parameters<typeof cameOn>) => cameOn(...args).path;

test("a reload after a machine change still moves the tab's address and the kept ids to the machine it's on", () => {
  const kept = store({ "zero.opened": JSON.stringify(["t1"]) });
  const tab = store({});
  // On aaaa, then moved to bbbb: the store's ids and this tab's address follow.
  expect(at(kept, tab, "aaaa", "/t/t1")).toBe("/t/t1");
  expect(at(kept, tab, "bbbb", "/t/t1")).toBe("/t/t1@aaaa");
  expect(JSON.parse(kept.kept.get("zero.opened") ?? "")).toEqual(["t1@aaaa"]);
  // Reloaded (the page's memory gone, the tab's kept), and back on aaaa: the ids lose the short again.
  expect(at(kept, tab, "aaaa", "/t/t1@aaaa")).toBe("/t/t1");
  expect(JSON.parse(kept.kept.get("zero.opened") ?? "")).toEqual(["t1"]);
  // Another tab sharing the store, still at bbbb's ids: its address moves, the store isn't moved twice.
  expect(at(kept, store({ "zero.tabOn": "bbbb" }), "aaaa", "/t/t2")).toBe(
    "/t/t2@bbbb"
  );
  expect(JSON.parse(kept.kept.get("zero.opened") ?? "")).toEqual(["t1"]);
  // Nothing known of before (an address kept from the bug): the machine's own short is never a suffix.
  expect(at(store({}), store({}), "aaaa", "/t/t3%40aaaa")).toBe("/t/t3");
  const stale = store({ "zero.opened": JSON.stringify(["t4@aaaa", "t5"]) });
  cameOn(stale, store({}), "aaaa", "/later");
  expect(JSON.parse(stale.kept.get("zero.opened") ?? "")).toEqual(["t4", "t5"]);
});
