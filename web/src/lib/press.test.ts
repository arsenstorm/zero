import { expect, test } from "bun:test";
import { pressOpens } from "./press";

const inLink = (href: string | null) =>
  ({
    closest: () => (href === null ? null : { getAttribute: () => href }),
  }) as unknown as EventTarget;
const press = {
  pointerType: "mouse",
  button: 0,
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  target: inLink("/board"),
};

test("a mouse's plain press on a link opens it", () => {
  expect(pressOpens(press)).toBe("/board");
});

test("a finger, another button, a key held or no link opens nothing", () => {
  expect(pressOpens({ ...press, pointerType: "touch" })).toBeNull();
  expect(pressOpens({ ...press, button: 2 })).toBeNull();
  expect(pressOpens({ ...press, metaKey: true })).toBeNull();
  expect(pressOpens({ ...press, ctrlKey: true })).toBeNull();
  expect(pressOpens({ ...press, shiftKey: true })).toBeNull();
  expect(pressOpens({ ...press, altKey: true })).toBeNull();
  expect(pressOpens({ ...press, target: inLink(null) })).toBeNull();
});
