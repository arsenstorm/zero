import { expect, test } from "bun:test";
import { pageMenu } from "./page-menu";

const nothing = { field: null, readOnly: false, selected: "", href: null } as const;

test("a field first, then selected words, then a link, else no menu", () => {
  expect(pageMenu({ ...nothing, field: "text", selected: "hi", href: "/x" })).toEqual({ kind: "field", cut: true, copy: true, paste: true });
  expect(pageMenu({ ...nothing, selected: "hi", href: "/x" })).toEqual({ kind: "selection", text: "hi" });
  expect(pageMenu({ ...nothing, href: "/x" })).toEqual({ kind: "link", href: "/x" });
  expect(pageMenu(nothing)).toBeNull();
  expect(pageMenu({ ...nothing, selected: "  \n" })).toBeNull();
});

test("a field's commands: nothing selected, read-only, a password", () => {
  expect(pageMenu({ ...nothing, field: "text" })).toEqual({ kind: "field", cut: false, copy: false, paste: true });
  expect(pageMenu({ ...nothing, field: "text", readOnly: true, selected: "hi" })).toEqual({ kind: "field", cut: false, copy: true, paste: false });
  // A password's words never leave it by the menu.
  expect(pageMenu({ ...nothing, field: "password", selected: "secret" })).toEqual({ kind: "field", cut: false, copy: false, paste: true });
});
