// The worker's reconnects (build-dev/web/brief-extension-reconnect.md): a port that ends is opened again, and a link
// still not up across two alarms is dropped and opened again, whatever it waits on. Run: bun test apps/chrome

import { expect, mock, test } from "bun:test";

const opened = [];
function fakePort() {
  const gone = [];
  const port = {
    up: false,
    error: null,
    sent: [],
    onMessage: { addListener: (listener) => (port.heard = listener) },
    onDisconnect: { addListener: (listener) => gone.push(listener) },
    postMessage: (message) => port.sent.push(message),
    disconnect: () => {
      port.cut = true;
    },
    end: (why) => {
      port.error = why;
      for (const listener of gone) listener(port);
    },
  };
  return port;
}
mock.module("./flavour.js", () => ({
  open: () => {
    const port = fakePort();
    opened.push(port);
    return port;
  },
}));
mock.module("./tools.js", () => ({
  letGo: () => {},
  run: (tool) => {
    if (tool === "browser_tabs") return "tab 7: Checkout";
    if (tool === "browser_js")
      throw new Error("This browser is Look only: the user lets agents read.");
  },
  stopped: () => {},
}));
mock.module("./badge.js", () => ({ drawBadge: () => Promise.resolve() }));
mock.module("./tabs.js", () => ({
  blocked: () => false,
  openCounts: () => Promise.resolve({}),
  sessionOf: () => {},
  setLight: () => Promise.resolve(),
  tabsOf: () => Promise.resolve([]),
}));
mock.module("./cdp.js", () => ({ event: () => {}, useZero: () => {} }));
mock.module("./floor.js", () => ({
  allowed: () => true,
  floor: () => ({}),
  guarded: (task) => task,
}));
mock.module("./control.js", () => ({
  heldTabs: () => ({}),
  holdOf: () => null,
  noted: () => {},
  setHeld: () => {},
  setStopped: () => {},
}));

const alarms = [];
const stored = []; // what the worker keeps in its local storage
const toTabs = []; // what it tells the pages' indicators
const event = () => ({ addListener: () => {} });
globalThis.chrome = {
  runtime: {
    lastError: null,
    getManifest: () => ({ version: "0" }),
    getURL: (path) => path,
    onMessage: event(),
    onStartup: event(),
    onInstalled: event(),
    reload: () => {},
  },
  storage: {
    local: {
      get: () => Promise.resolve({ device: "chrome-test", lookOnly: true }),
      set: (values) => (stored.push(values), Promise.resolve()),
    },
  },
  alarms: { create: () => {}, onAlarm: { addListener: (f) => alarms.push(f) } },
  tabs: {
    sendMessage: (tabId, message) => (
      toTabs.push([tabId, message]), Promise.resolve()
    ),
  },
};
globalThis.fetch = () => Promise.reject(new Error("offline"));

await import("./worker.js");
const settle = () => new Promise((done) => setTimeout(done, 10));
const alarm = async () => {
  for (const listener of alarms) listener();
  await settle();
};

test("a port that ends is opened again; one that never comes up is replaced on the second alarm", async () => {
  await settle();
  expect(opened.length).toBe(1);
  // Its kept Look only goes with its hello, so a browser paired again (a new key) comes back Look only.
  expect(opened[0].sent[0]).toMatchObject({
    type: "hello",
    id: "chrome-test",
    lookOnly: true,
  });

  opened[0].end("Zero isn't reachable on this machine: is it running?");
  await new Promise((done) => setTimeout(done, 1100));
  expect(opened.length).toBe(2);

  // Stuck short of up: the first alarm only notes it, the second drops it and opens another.
  await alarm();
  expect(opened.length).toBe(2);
  await alarm();
  expect(opened[1].cut).toBe(true);
  expect(opened.length).toBe(3);

  // An up port is left alone.
  opened[2].up = true;
  await alarm();
  await alarm();
  expect(opened.length).toBe(3);
});

test("zerod's Look only switch is kept, on and off, so it holds across the worker's restarts", async () => {
  const port = opened.at(-1);
  await port.heard({ type: "lookOnly", on: true });
  await settle();
  expect(stored).toContainEqual({ lookOnly: true });
  await port.heard({ type: "lookOnly", on: false });
  await settle();
  expect(stored.at(-1)).toEqual({ lookOnly: false });
});

test("zerod's grants are kept for the popup, the latest only, and cleared as a connection starts", async () => {
  // Each connection began with none: zerod tells its grants after the hello when it has any.
  const hello = stored.findIndex((s) => "granted" in s);
  expect(stored[hello]).toEqual({ granted: [] });
  const port = opened.at(-1);
  await port.heard({
    type: "granted",
    tasks: [
      { session: "s1", task: "Fix the login", extra: "dropped" },
      { session: 2, task: "not a session" },
    ],
  });
  await settle();
  expect(stored.at(-1)).toEqual({
    granted: [{ session: "s1", task: "Fix the login" }],
  });
  await port.heard({ type: "granted", tasks: [] });
  await settle();
  expect(stored.at(-1)).toEqual({ granted: [] });
});

test("a call's step, or its refusal, is kept for the popup and told to the tab's card; typing never shown", async () => {
  const port = opened.at(-1);
  const task = { session: "s1", group: "s1", name: "Fix checkout" };
  await port.heard({
    type: "call",
    call: 1,
    tool: "browser_computer",
    args: { tabId: 7, action: "type", text: "hunter2" },
    task,
  });
  await settle();
  expect(stored.at(-1)).toMatchObject({
    activity: { s1: { name: "Fix checkout", step: "Types", refused: null } },
  });
  expect(toTabs.at(-1)).toEqual([7, { type: "zero-step", step: "Types" }]);
  expect(JSON.stringify(stored)).not.toContain("hunter2");

  await port.heard({
    type: "call",
    call: 2,
    tool: "browser_js",
    args: { tabId: 7 },
    task,
  });
  await settle();
  expect(stored.at(-1).activity.s1.refused).toBe(
    "Refused: This browser is Look only"
  );
  expect(toTabs.at(-1)).toEqual([
    7,
    { type: "zero-step", refused: "Refused: This browser is Look only" },
  ]);
  expect(port.sent.at(-1)).toMatchObject({
    type: "answer",
    call: 2,
    error: expect.stringContaining("Look only"),
  });
});

test("a call whose step has no words answers its result, not an error", async () => {
  const port = opened.at(-1);
  await port.heard({
    type: "call",
    call: 3,
    tool: "browser_tabs",
    args: {},
    task: { session: "s1", group: "s1", name: "Fix checkout" },
  });
  await settle();
  expect(port.sent.at(-1)).toEqual({
    type: "answer",
    call: 3,
    result: "tab 7: Checkout",
  });
});
