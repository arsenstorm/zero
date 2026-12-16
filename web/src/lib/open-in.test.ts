import { expect, test } from "bun:test";
import { type OpenTarget, openOrder, openTargets, targetsNow } from "./open-in";
import { zero } from "./zero";

const finder: OpenTarget = { id: "finder", name: "Finder", kind: "finder" };
const zed: OpenTarget = { id: "dev.zed.Zed", name: "Zed", kind: "editor" };
const xcode: OpenTarget = {
  id: "com.apple.dt.Xcode",
  name: "Xcode",
  kind: "xcode",
};
const terminal: OpenTarget = {
  id: "terminal",
  name: "Terminal",
  kind: "terminal",
};
const names = (list: OpenTarget[]) => list.map((t) => t.name).join();

test("the one used last is first, else the first editor; the rest keep zerod's order", () => {
  const all = [finder, zed, xcode, terminal];
  expect(names(openOrder(all, null))).toBe("Zed,Finder,Xcode,Terminal");
  expect(names(openOrder(all, "terminal"))).toBe("Terminal,Finder,Zed,Xcode");
  expect(names(openOrder(all, "finder"))).toBe("Finder,Zed,Xcode,Terminal");
  // One used last that is gone from the machine: as with none.
  expect(names(openOrder(all, "com.gone"))).toBe("Zed,Finder,Xcode,Terminal");
  // No editor: Finder stays first.
  expect(names(openOrder([finder, terminal], null))).toBe("Finder,Terminal");
  expect(openOrder([], "finder")).toEqual([]);
});

test("a task's targets are read once; a zerod without the op, or with no answer in time, gives none and says nothing", async () => {
  let calls = 0;
  zero.call = (_op, fields = {}) => {
    calls += 1;
    if (fields.session === "old") {
      return Promise.reject(new Error("Unknown op openTargets"));
    }
    if (fields.session === "silent") {
      return new Promise(() => undefined);
    }
    return Promise.resolve([finder, zed]);
  };
  expect(names(await openTargets("s1", 5))).toBe("Finder,Zed");
  // Kept past the wait for an answer.
  await new Promise((done) => setTimeout(done, 20));
  expect(openTargets("s1")).toBe(openTargets("s1"));
  expect(calls).toBe(1);
  expect(await openTargets("old")).toEqual([]);
  // No answer in time: none now, and asked again the next time.
  expect(await openTargets("silent", 5)).toEqual([]);
  await openTargets("silent", 5);
  expect(calls).toBe(4);
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});

test("a menu draws at once: a task's own targets once read, else the last list any task had", async () => {
  const was = zero.call;
  zero.call = (() => Promise.resolve([finder, zed])) as typeof zero.call;
  try {
    await openTargets("read-one");
    expect(names(targetsNow("read-one"))).toBe("Finder,Zed");
    // Another task, not read yet: the last list stands in, so its menu has Open in from the start.
    expect(names(targetsNow("not-yet"))).toBe("Finder,Zed");
  } finally {
    zero.call = was;
  }
});

const ssh: OpenTarget = {
  id: "copy",
  name: "Copy SSH command",
  kind: "copy",
  command: "ssh -t -- me@box 'cd /p && exec \"$SHELL\" -l'",
};

test("Copy SSH command is always last, never first as the one used last", () => {
  expect(names(openOrder([ssh, finder, zed], null))).toBe(
    "Zed,Finder,Copy SSH command"
  );
  expect(names(openOrder([finder, ssh, zed], "copy"))).toBe(
    "Zed,Finder,Copy SSH command"
  );
});

test("another machine's tasks fall back on that machine's last list, not this one's", async () => {
  const was = zero.call;
  zero.call = ((_op: string, f: { session?: string } = {}) =>
    Promise.resolve(
      f.session?.endsWith("@b") ? [ssh] : [finder]
    )) as typeof zero.call;
  try {
    await openTargets("here-one");
    await openTargets("t@b", 300, "b");
    expect(names(targetsNow("here-two"))).toBe("Finder");
    expect(names(targetsNow("u@b", "b"))).toBe("Copy SSH command");
    expect(targetsNow("v@c", "c")).toEqual([]);
  } finally {
    zero.call = was;
  }
});
