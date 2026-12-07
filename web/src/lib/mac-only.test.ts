import { expect, test } from "bun:test";
import { whereTo } from "./mac-only";

const menu = (item: string) => whereTo({ type: "menu", item });

test("the Mac's menu items: New Task, Settings, Back and Forward in history, Go To", () => {
  expect(menu("new")).toEqual({ to: "/new" });
  expect(menu("settings")).toEqual({ to: "/settings" });
  expect(menu("back")).toBe("back");
  expect(menu("forward")).toBe("forward");
  expect(menu("find")).toBe("find");
  expect(menu("print")).toBeNull();
});

test("a zero:// link opens a path of this page, never another site", () => {
  expect(whereTo({ type: "go", to: "/pads/p1#plan" })).toEqual({
    href: "/pads/p1#plan",
  });
  expect(whereTo({ type: "go", to: "//evil.example/x" })).toBeNull();
  expect(whereTo({ type: "go", to: "https://x.example" })).toBeNull();
  expect(whereTo({ type: "go", to: 7 })).toBeNull();
});
