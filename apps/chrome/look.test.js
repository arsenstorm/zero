// Look only's list, as zerod's (crates/zerod/tests/integration/browser.rs, look_only_lets_through_what_only_looks).
// Run: bun test apps/chrome

import { expect, test } from "bun:test";
import { acts } from "./look.js";

const resolve = (n) =>
  ({ navigate: "browser_navigate", computer: "browser_computer" })[n] ||
  (n.startsWith("browser_") ? n : "browser_" + n);

test("what only looks passes", () => {
  const looks = [
    ["browser_tabs", {}],
    ["browser_tabs", { createIfEmpty: false }],
    ["browser_read", { tabId: 1 }],
    ["browser_find", {}],
    ["browser_text", {}],
    ["browser_console", {}],
    ["browser_network", {}],
    ["browser_record", { action: "start" }],
    ["browser_tab_close", { tabId: 1 }],
    ...["screenshot", "zoom", "scroll", "scroll_to", "wait"].map((action) => [
      "browser_computer",
      { action },
    ]),
    [
      "browser_batch",
      {
        actions: [
          { name: "browser_read", input: {} },
          { name: "computer", input: { action: "screenshot" } },
        ],
      },
    ],
  ];
  for (const [name, args] of looks)
    expect([name, args, acts(name, args, resolve)]).toEqual([
      name,
      args,
      false,
    ]);
});

test("what acts, or opens a tab of the task's own, doesn't", () => {
  const act = [
    ["browser_tabs", { createIfEmpty: true }],
    ["browser_tabs", { createIfEmpty: 1 }],
    ["browser_tab_new", {}],
    ["browser_navigate", { url: "back" }],
    ["browser_form", {}],
    ["browser_js", {}],
    ["browser_upload", {}],
    ["browser_dialog", { accept: false }],
    ["browser_resize", {}],
    ["browser_something_new", {}],
    ...[
      "left_click",
      "right_click",
      "double_click",
      "triple_click",
      "hover",
      "left_click_drag",
      "type",
      "key",
      undefined,
    ].map((action) => ["browser_computer", { action }]),
    [
      "browser_batch",
      {
        actions: [
          { name: "browser_read" },
          { name: "navigate", input: { url: "x" } },
        ],
      },
    ],
  ];
  for (const [name, args] of act)
    expect([name, args, acts(name, args, resolve)]).toEqual([name, args, true]);
});
