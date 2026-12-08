import { expect, test } from "bun:test";
import { pressedLink } from "./press";

const link = { getAttribute: () => "/board" };
const over = (under: object | null) =>
  ({ closest: () => under }) as unknown as EventTarget;
const press = {
  pointerType: "mouse",
  button: 0,
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  target: over(link),
};

test("a mouse's plain press on a link opens it", () => {
  expect(pressedLink(press)).toBe(link as unknown as Element);
});

test("a finger, another button, a key held or no link opens nothing", () => {
  expect(pressedLink({ ...press, pointerType: "touch" })).toBeNull();
  expect(pressedLink({ ...press, button: 2 })).toBeNull();
  expect(pressedLink({ ...press, metaKey: true })).toBeNull();
  expect(pressedLink({ ...press, ctrlKey: true })).toBeNull();
  expect(pressedLink({ ...press, shiftKey: true })).toBeNull();
  expect(pressedLink({ ...press, altKey: true })).toBeNull();
  expect(pressedLink({ ...press, target: over(null) })).toBeNull();
});
