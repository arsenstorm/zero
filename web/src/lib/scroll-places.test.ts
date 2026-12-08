import { expect, test } from "bun:test";
import { KEPT, scrollPlaces } from "./scroll-places";

const storage = () => {
  const data = new Map<string, string>();
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => {
      data.set(k, v);
    },
  };
};

test("a task's place is read back after a reload, per task", () => {
  const store = storage();
  const before = scrollPlaces(() => store);
  before.keep("a", { id: "item-1", at: 12.4 });
  before.keep("b", { id: "item-9", at: 0 });
  before.save();
  const after = scrollPlaces(() => store);
  expect(after.get("a")).toEqual({ id: "item-1", at: 12 });
  expect(after.get("b")).toEqual({ id: "item-9", at: 0 });
  expect(after.get("c")).toBeUndefined();
});

test("a task left at its end keeps no place", () => {
  const store = storage();
  const places = scrollPlaces(() => store);
  places.keep("a", { id: "item-1", at: 3 });
  places.save();
  places.keep("a", null);
  places.save();
  expect(scrollPlaces(() => store).get("a")).toBeUndefined();
});

test("only the last KEPT tasks left are kept, the oldest go first", () => {
  const store = storage();
  const places = scrollPlaces(() => store);
  for (let i = 0; i <= KEPT; i += 1) {
    places.keep(`t${i}`, { id: "x", at: i });
  }
  // Moved again: the newest now, so not the one let go.
  places.keep("t0", { id: "x", at: 0 });
  places.save();
  const after = scrollPlaces(() => store);
  expect(after.get("t0")).toBeDefined();
  expect(after.get("t1")).toBeUndefined();
  expect(after.get(`t${KEPT}`)).toBeDefined();
  expect(JSON.parse(store.getItem("zero.scrollPlaces") ?? "[]")).toHaveLength(
    KEPT
  );
});

test("another tab's places stay; only the tasks moved here change", () => {
  const store = storage();
  const one = scrollPlaces(() => store);
  const two = scrollPlaces(() => store);
  one.get("a");
  two.keep("b", { id: "y", at: 5 });
  two.save();
  one.keep("a", { id: "x", at: 1 });
  one.save();
  const after = scrollPlaces(() => store);
  expect(after.get("a")).toEqual({ id: "x", at: 1 });
  expect(after.get("b")).toEqual({ id: "y", at: 5 });
});

test("no storage or a broken one keeps places for the page only", () => {
  const places = scrollPlaces(() => {
    throw new Error("blocked");
  });
  places.keep("a", { id: "x", at: 1 });
  places.save();
  expect(places.get("a")).toEqual({ id: "x", at: 1 });
  const bad = storage();
  bad.setItem("zero.scrollPlaces", "{not json");
  expect(scrollPlaces(() => bad).get("a")).toBeUndefined();
});
