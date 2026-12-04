import { expect, test } from "bun:test";
import { cameBack } from "./came-back";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

function page() {
  const doc = Object.assign(new EventTarget(), {
    visibilityState: "visible" as DocumentVisibilityState,
  });
  const win = new EventTarget();
  const show = (state: DocumentVisibilityState) => {
    doc.visibilityState = state;
    doc.dispatchEvent(new Event("visibilitychange"));
  };
  return { doc, win, show };
}

// Back on the tab, and still there a while later: once.
test("coming back and staying calls it once, after the wait", async () => {
  const { doc, win, show } = page();
  let calls = 0;
  const stop = cameBack(doc, win, 20, () => {
    calls += 1;
  });
  expect(calls).toBe(0);
  show("hidden");
  show("visible");
  await wait(10);
  expect(calls).toBe(0);
  await wait(30);
  expect(calls).toBe(1);
  stop();
});

// Left again before the wait ends (back to the sign-in's tab), or never left: not called.
test("leaving before the wait ends, or never leaving, doesn't call it", async () => {
  const { doc, win, show } = page();
  let calls = 0;
  const stop = cameBack(doc, win, 20, () => {
    calls += 1;
  });
  show("visible");
  show("hidden");
  win.dispatchEvent(new Event("focus"));
  win.dispatchEvent(new Event("blur"));
  await wait(40);
  expect(calls).toBe(0);
  stop();
  show("visible");
  await wait(40);
  expect(calls).toBe(0);
});

// A window beside it (no hiding): its focus counts as coming back.
test("the window's focus counts as coming back", async () => {
  const { doc, win } = page();
  let calls = 0;
  const stop = cameBack(doc, win, 10, () => {
    calls += 1;
  });
  win.dispatchEvent(new Event("focus"));
  await wait(30);
  expect(calls).toBe(1);
  stop();
});
