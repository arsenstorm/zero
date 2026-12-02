import { expect, test } from "bun:test";
import { needsOf, placeLine, sections, shownState } from "./board";
import { firstLine } from "./plain";
import type { BoardRow } from "./zero";

const row = (over: Partial<BoardRow>): BoardRow => ({ session: "s", task: "A task", state: "idle", asks: [], ...over });

test("a task not running shows Offline where it would work or wait", () => {
  expect(shownState(row({ state: "needsYou", own: "working", online: false }))).toBe("offline");
  expect(shownState(row({ state: "done", online: false }))).toBe("done");
  expect(shownState(row({ state: "needsYou", own: "working", online: true }))).toBe("working");
});

test("a title's first line, marked when more follow", () => {
  expect(firstLine("Fix it\n\nThe details")).toBe("Fix it…");
  expect(firstLine("Fix it")).toBe("Fix it");
});

test("what it waits on: an ask first, then what it handed over", () => {
  expect(needsOf(row({ asks: [{ id: "a", title: "Allow rm?" }, { id: "b", title: "x" }], needs: "A review" }))).toBe("Allow rm? (+1 more)");
  expect(needsOf(row({ needs: "A review" }))).toBe("A review");
});

test("its place and workers, and the page's sections", () => {
  expect(placeLine(row({ place: "acme-docs", workers: 3 }))).toBe("acme-docs · 3 workers");
  const all = [row({ session: "a", place: "x" }), row({ session: "b", online: false, place: "y" }), row({ session: "c", device: "mac" }), row({ session: "d", workspace: "site" })];
  const s = sections(all, "zero");
  expect([s.running.map((r) => r.session), s.offline.map((r) => r.session), s.places]).toEqual([["a"], ["b"], true]);
});
