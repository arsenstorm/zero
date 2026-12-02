import { expect, test } from "bun:test";
import { defaultBrowser, extensions, firstOf } from "./browsers";
import type { Device } from "./settings";

const device = (key: string, kind: Device["kind"] = "extension"): Device => ({ key, name: key, kind, level: "work", addedAt: 0, state: "online", you: false });
const devices = [device("a"), device("phone", "phone"), device("b"), device("c")];

test("the extensions in the user's order, the rest after as paired", () => {
  expect(extensions(devices).map((d) => d.key)).toEqual(["a", "b", "c"]);
  expect(extensions(devices, ["c", "gone"]).map((d) => d.key)).toEqual(["c", "a", "b"]);
});

test("the default: the first in the order, connected or not; with no order, the first connected", () => {
  const ordered = extensions(devices, ["c"]);
  expect(defaultBrowser(ordered, ["c"], () => false)?.key).toBe("c");
  expect(defaultBrowser(extensions(devices), undefined, (k) => k === "b")?.key).toBe("b");
  expect(defaultBrowser(extensions(devices), [], () => false)).toBeUndefined();
  // One removed from Devices is skipped.
  expect(defaultBrowser(extensions(devices, ["gone", "c"]), ["gone", "c"], () => false)?.key).toBe("c");
});

test("made the default, it goes first and the rest keep their order", () => {
  expect(firstOf(extensions(devices), "b")).toEqual(["b", "a", "c"]);
});
