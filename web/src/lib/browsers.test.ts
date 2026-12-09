import { expect, test } from "bun:test";
import {
  defaultBrowser,
  dropped,
  extensions,
  firstOf,
  landing,
  moved,
  shift,
  siteOf,
  takesPicks,
} from "./browsers";
import type { Device } from "./settings";

const device = (key: string, kind: Device["kind"] = "extension"): Device => ({
  key,
  name: key,
  kind,
  level: "work",
  addedAt: 0,
  state: "online",
  you: false,
});
const devices = [
  device("a"),
  device("phone", "phone"),
  device("b"),
  device("c"),
];

test("the extensions in the user's order, the rest after as paired", () => {
  expect(extensions(devices).map((d) => d.key)).toEqual(["a", "b", "c"]);
  expect(extensions(devices, ["c", "gone"]).map((d) => d.key)).toEqual([
    "c",
    "a",
    "b",
  ]);
});

test("the default: the first in the order, connected or not; with no order, the first connected", () => {
  const ordered = extensions(devices, ["c"]);
  expect(defaultBrowser(ordered, ["c"], [])?.key).toBe("c");
  // As zerod lists the connected, not as paired.
  expect(
    defaultBrowser(extensions(devices), undefined, ["phone", "c", "b"])?.key
  ).toBe("c");
  expect(defaultBrowser(extensions(devices), [], [])).toBeUndefined();
  // One removed from Devices is skipped.
  expect(
    defaultBrowser(extensions(devices, ["gone", "c"]), ["gone", "c"], [])?.key
  ).toBe("c");
});

test("made the default, it goes first and the rest keep their order", () => {
  expect(firstOf(extensions(devices), "b")).toEqual(["b", "a", "c"]);
});

test("a browser moved one place, kept at the ends", () => {
  const list = extensions(devices);
  expect(moved(list, "b", -1)).toEqual(["b", "a", "c"]);
  expect(moved(list, "b", 1)).toEqual(["a", "c", "b"]);
  expect(moved(list, "a", -1)).toEqual(["a", "b", "c"]);
  expect(moved(list, "c", 1)).toEqual(["a", "b", "c"]);
});

test("picks are offered only by a zerod whose rows say connected", () => {
  expect(takesPicks([{}, {}])).toBe(false);
  expect(takesPicks([])).toBe(false);
  expect(takesPicks([{ connected: true }])).toBe(true);
  expect(takesPicks([{ connected: false }])).toBe(true);
});

test("a blocked site as typed becomes its host, as zerod matches it; what is no host is none", () => {
  expect(siteOf(" https://Evil.example/path?q=1 ")).toBe("evil.example");
  expect(siteOf("*.bank.com")).toBe("bank.com");
  expect(siteOf("intranet:8443/admin")).toBe("intranet:8443");
  expect(siteOf("not a site")).toBeNull();
  expect(siteOf("")).toBeNull();
});

test("a row dragged lands past the rows whose middle its edge passed; the rows between make room", () => {
  const h = [50, 60, 40];
  expect(landing(h, 0, 0)).toBe(0);
  expect(landing(h, 0, 29)).toBe(0);
  expect(landing(h, 0, 31)).toBe(1);
  expect(landing(h, 0, 100)).toBe(2);
  expect(landing(h, 2, -29)).toBe(2);
  expect(landing(h, 2, -31)).toBe(1);
  expect(landing(h, 2, -110)).toBe(0);
  // From the top to the bottom: the taken row down by the others' heights, they up by its.
  expect([0, 1, 2].map((at) => shift(h, 0, 2, at))).toEqual([100, -50, -50]);
  expect([0, 1, 2].map((at) => shift(h, 2, 0, at))).toEqual([40, 40, -110]);
  expect([0, 1, 2].map((at) => shift(h, 1, 1, at))).toEqual([0, 0, 0]);
  const three = [device("a"), device("b"), device("c")];
  expect(dropped(three, 0, 2)).toEqual(["b", "c", "a"]);
  expect(dropped(three, 2, 0)).toEqual(["c", "a", "b"]);
});
