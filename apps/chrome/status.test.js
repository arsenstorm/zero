// The popup's and the page's words for a task's steps, the toolbar's badge, a group's colour. Run: bun test apps/chrome

import { expect, test } from "bun:test";
import {
  badgeOf,
  groupColor,
  refusedWords,
  stepWords,
  zerodRefusedWords,
} from "./status.js";

test("a step in the extension's words; the agent's own summary only for browser_computer; typing never shown", () => {
  expect(
    stepWords("browser_computer", {
      action: "left_click",
      action_summary: "Clicks “Pay $48.00”",
    })
  ).toBe("Clicks “Pay $48.00”");
  expect(
    stepWords("browser_computer", { action: "type", text: "hunter2" })
  ).toBe("Types");
  expect(
    stepWords("browser_navigate", {
      url: "https://shop.example.com/checkout?card=4242",
    })
  ).toBe("Opens shop.example.com");
  expect(stepWords("browser_navigate", { url: "back" })).toBe("Goes back");
  expect(stepWords("browser_form", { fields: [{ value: "secret" }] })).toBe(
    "Fills in a form"
  );
  expect(stepWords("browser_js", { text: "document.cookie" })).toBe(
    "Runs a script on the page"
  );
  expect(stepWords("browser_tabs", {})).toBe("");
  expect(
    stepWords("browser_computer", {
      action: "hover",
      action_summary: "x".repeat(200),
    })
  ).toHaveLength(80);
});

test("a refusal is its reason's first sentence", () => {
  expect(
    refusedWords(
      new Error(
        "The user took over tab 4. Don't act in it until they hand it back."
      )
    )
  ).toBe("Refused: The user took over tab 4");
  expect(zerodRefusedWords({ why: "blocked", site: "bank.com" })).toBe(
    "Refused: bank.com is blocked here"
  );
  expect(zerodRefusedWords({ why: "lookOnly", tool: "browser_computer" })).toBe(
    "Refused an action: this Chrome is Look only"
  );
});

test("the badge: tasks here, in the most urgent one's colour; off; not connected; Look only's eye", () => {
  const counts = { a: 2, b: 1, c: 0 };
  expect(
    badgeOf({
      connected: true,
      agents: true,
      counts,
      lights: { a: "working", b: "needs" },
    })
  ).toEqual({ text: "2", color: "#0088ff", icon: "mark" });
  expect(
    badgeOf({ connected: true, agents: true, counts: {}, lights: {} })
  ).toEqual({ text: "", color: "#ff8d28", icon: "mark" });
  expect(
    badgeOf({ connected: true, agents: true, lookOnly: true, counts: { a: 1 } })
  ).toMatchObject({ text: "1", icon: "eye" });
  expect(badgeOf({ connected: true, agents: false, counts })).toMatchObject({
    text: "off",
    icon: "dim",
  });
  expect(badgeOf({ connected: false, agents: true, counts })).toMatchObject({
    text: "!",
    icon: "dim",
  });
});

test("a group's colour is its task's state, the user's hand first", () => {
  expect(groupColor("needs")).toBe("blue");
  expect(groupColor("blocked")).toBe("red");
  expect(groupColor("done")).toBe("purple");
  expect(groupColor("working")).toBe("grey");
  expect(groupColor("needs", true)).toBe("cyan");
  expect(groupColor(undefined, false, "blue")).toBe("blue");
});
