import { expect, test } from "bun:test";
import { pairQuery } from "./paste-link";

test("a pair link is taken as zerod prints it or as Add device copies it for the console", () => {
  expect(pairQuery(" zero://pair?relay=wss%3A%2F%2Fr&mac=a&code=1 ")).toBe(
    "relay=wss%3A%2F%2Fr&mac=a&code=1"
  );
  expect(
    pairQuery("https://console.withzero.dev/#relay=wss%3A%2F%2Fr&mac=a&code=1")
  ).toBe("relay=wss%3A%2F%2Fr&mac=a&code=1");
  expect(pairQuery("https://console.withzero.dev/")).toBeNull();
  expect(pairQuery("https://console.withzero.dev/#in")).toBeNull();
  expect(pairQuery("hello")).toBeNull();
});
