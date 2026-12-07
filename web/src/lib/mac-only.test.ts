import { expect, test } from "bun:test";
import { whereTo } from "./mac-only";

const menu = (item: string, path: string) =>
  whereTo({ type: "menu", item }, path);

test("the Mac's menu items: New Task, Settings, Back up the hierarchy, Go To", () => {
  expect(menu("new", "/t/s1")).toEqual({ to: "/new", replace: false });
  expect(menu("settings", "/")).toEqual({ to: "/settings", replace: false });
  expect(menu("back", "/settings/general")).toEqual({
    to: "/settings",
    replace: true,
  });
  expect(menu("back", "/t/s1")).toEqual({ to: "/", replace: true });
  expect(menu("back", "/")).toBeNull();
  expect(menu("find", "/")).toBe("find");
  expect(menu("print", "/")).toBeNull();
});

test("a zero:// link opens a path of this page, never another site", () => {
  expect(whereTo({ type: "go", to: "/pads/p1#plan" }, "/")).toEqual({
    href: "/pads/p1#plan",
  });
  expect(whereTo({ type: "go", to: "//evil.example/x" }, "/")).toBeNull();
  expect(whereTo({ type: "go", to: "https://x.example" }, "/")).toBeNull();
  expect(whereTo({ type: "go", to: 7 }, "/")).toBeNull();
});
