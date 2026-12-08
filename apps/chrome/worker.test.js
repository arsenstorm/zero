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
  run: () => {},
  stopped: () => {},
}));
mock.module("./tabs.js", () => ({
  blocked: () => false,
  openCounts: () => Promise.resolve({}),
  sessionOf: () => {},
  setLight: () => Promise.resolve(),
  tabsOf: () => Promise.resolve([]),
}));
mock.module("./cdp.js", () => ({ event: () => {}, useZero: () => {} }));
mock.module("./floor.js", () => ({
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
  tabs: {},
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
