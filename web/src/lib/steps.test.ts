import { expect, test } from "bun:test";
import { createMemoryHistory } from "@tanstack/react-router";
import { canBack, canForward, follow, step } from "./steps";

test("back and forward follow history: forward until a new page is opened", () => {
  const history = createMemoryHistory({ initialEntries: ["/"] });
  follow(history);
  expect([canBack(history), canForward(history)]).toEqual([false, false]);
  history.push("/t/a");
  history.push("/t/b");
  step(history, -1);
  expect(history.location.pathname).toBe("/t/a");
  expect([canBack(history), canForward(history)]).toEqual([true, true]);
  step(history, 1);
  expect(history.location.pathname).toBe("/t/b");
  expect(canForward(history)).toBe(false);
  step(history, 1);
  expect(history.location.pathname).toBe("/t/b");
  step(history, -1);
  history.replace("/t/c");
  expect(canForward(history)).toBe(true);
  history.push("/later");
  expect(canForward(history)).toBe(false);
  step(history, -1);
  step(history, -1);
  step(history, -1);
  expect([history.location.pathname, canBack(history)]).toEqual(["/", false]);
});
