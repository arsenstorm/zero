import { expect, test } from "bun:test";
import { buildOf, due, filesOf, liveOf, newer, offered } from "./version";

test("the update is offered only when the live build is known and differs from the one loaded", () => {
  expect(newer("index-a.js", "index-b.js")).toBe(true);
  expect(newer("index-a.js", "index-a.js")).toBe(false);
  // Unknown on either side is no offer: a page with no /version.json, a dev page, a failed read.
  expect(newer("index-a.js", null)).toBe(false);
  expect(newer(null, "index-b.js")).toBe(false);
});

test("only /version.json's own shape is an answer: never a page's HTML, an error's body or another shape", () => {
  expect(liveOf({ build: "index-W_Ws6SuJ.js" })).toBe("index-W_Ws6SuJ.js");
  expect(liveOf({ build: "" })).toBeNull();
  expect(liveOf({ build: "<!doctype html>" })).toBeNull();
  expect(liveOf({ error: "No such file" })).toBeNull();
  expect(liveOf("index-a.js")).toBeNull();
  expect(liveOf(null)).toBeNull();
  expect(liveOf({ build: 7 })).toBeNull();
});

test("the loaded build is its entry script's file name", () => {
  expect(buildOf("/assets/index-W_Ws6SuJ.js")).toBe("index-W_Ws6SuJ.js");
  expect(buildOf("https://console.withzero.dev/assets/index-a.js?x=1")).toBe(
    "index-a.js"
  );
  expect(buildOf(null)).toBeNull();
});

test("asked every five minutes, and on coming back in front once a minute has passed: never more", () => {
  const at = 1_000_000;
  expect(due(at + 4 * 60_000, at, "clock")).toBe(false);
  expect(due(at + 5 * 60_000, at, "clock")).toBe(true);
  expect(due(at + 30_000, at, "front")).toBe(false);
  expect(due(at + 60_000, at, "front")).toBe(true);
});

test("a build put away isn't offered again; a newer one is", () => {
  expect(offered("index-a.js", "index-b.js", null)).toBe(true);
  expect(offered("index-a.js", "index-b.js", "index-b.js")).toBe(false);
  expect(offered("index-a.js", "index-c.js", "index-b.js")).toBe(true);
  expect(offered("index-a.js", "index-a.js", null)).toBe(false);
});

test("the new build's files are read from its page: scripts, preloads and stylesheets, once each", () => {
  const html =
    '<link rel="stylesheet" href="/assets/styles-a.css"><link rel="modulepreload" href="/assets/rail-b.js">' +
    '<script type="module" src="/assets/index-c.js"></script><script src="/guard.js"></script>' +
    '<link rel="modulepreload" href="/assets/rail-b.js"><img src="/assets/logo.png">';
  expect(filesOf(html)).toEqual([
    "/assets/styles-a.css",
    "/assets/rail-b.js",
    "/assets/index-c.js",
  ]);
});
