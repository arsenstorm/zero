import { expect, test } from "bun:test";
import { haptic, inApp, isApp, isMac, openTarget } from "./app-shell";

const ua =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 ZeroApp/1";

test("the app needs both its user agent and its bridge", () => {
  expect(isApp(ua, {})).toBe(true);
  expect(isApp(ua, undefined)).toBe(false);
  expect(isApp(ua.replace(" ZeroApp/1", ""), {})).toBe(false);
});

test("outside the app nothing is posted", () => {
  expect(inApp).toBe(false);
  expect(() => haptic("success")).not.toThrow();
});

test("an ask's id opens the Inbox on it, any other a task", () => {
  expect(openTarget("ask-42")).toEqual({
    to: "/inbox",
    search: { ask: "42" },
  });
  expect(openTarget("s-1")).toEqual({ to: "/t/$id", params: { id: "s-1" } });
  expect(openTarget("")).toBeNull();
  expect(openTarget(7)).toBeNull();
});

test("Zero for Mac is its own app, never the iPhone's", () => {
  const mac =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) ZeroMac/1";
  expect(isMac(mac, {})).toBe(true);
  expect(isMac(mac, undefined)).toBe(false);
  expect(isApp(mac, {})).toBe(false);
  expect(isMac(ua, {})).toBe(false);
});
