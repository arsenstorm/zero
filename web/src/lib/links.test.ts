import { expect, test } from "bun:test";
import { linkOf } from "./links";

const origin = "https://console.withzero.dev";
const at = (href: string) => linkOf(href, origin);

test("another site and mailto leave, in a tab", () => {
  expect(at("https://github.com/a/b/pull/1")).toEqual({
    place: "tab",
    href: "https://github.com/a/b/pull/1",
  });
  expect(at("http://localhost:3000/x")).toEqual({
    place: "tab",
    href: "http://localhost:3000/x",
  });
  expect(at("mailto:a@b.co")).toEqual({ place: "tab", href: "mailto:a@b.co" });
  // No scheme, another host all the same.
  expect(at("//evil.example/t/1")).toEqual({
    place: "tab",
    href: "https://evil.example/t/1",
  });
  // A look-alike host is another site.
  expect(at("https://console.withzero.dev.evil.example/t/1")?.place).toBe(
    "tab"
  );
});

test("Zero's own pages stay, through the router", () => {
  expect(at("/t/abc")).toEqual({ place: "page", to: "/t/abc" });
  expect(at("/")).toEqual({ place: "page", to: "/" });
  expect(at("/settings/agents?x=1#y")).toEqual({
    place: "page",
    to: "/settings/agents?x=1#y",
  });
  expect(at("https://console.withzero.dev/pads/p1#part")).toEqual({
    place: "page",
    to: "/pads/p1#part",
  });
  expect(at("zero://pad/p1")).toEqual({ place: "page", to: "/pads/p1" });
  expect(at("zero://settings/theme")).toEqual({
    place: "page",
    to: "/settings?row=theme",
  });
  expect(at("https://console.withzero.dev/settings?row=theme")).toEqual({
    place: "page",
    to: "/settings?row=theme",
  });
  expect(at("zero://pad/p1#a-part")).toEqual({
    place: "page",
    to: "/pads/p1#a-part",
  });
});

test("a heading of the page open stays", () => {
  expect(at("#usage")).toEqual({ place: "anchor", href: "#usage" });
});

test("a file's path and any other scheme are words, not links", () => {
  for (const href of [
    "src/a.ts",
    "./a.ts",
    "../a.ts",
    "/Users/me/zero/a.ts",
    "/tmp/x.png",
    "a.ts:12",
    "",
    "#",
    "javascript:alert(1)",
    "data:text/html,x",
    "file:///etc/hosts",
    "irc://x/y",
    "xmpp:a@b",
    "zero://task/1",
    "vscode://file/x",
  ]) {
    expect(at(href)).toBeNull();
  }
  expect(linkOf(undefined, origin)).toBeNull();
});

test("this origin's address of no page opens in a tab", () => {
  expect(at("https://console.withzero.dev/theme.js")).toEqual({
    place: "tab",
    href: "https://console.withzero.dev/theme.js",
  });
});
