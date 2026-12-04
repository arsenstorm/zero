import { expect, test } from "bun:test";
import { imageName, pageMenu } from "./page-menu";

const nothing = {
  field: null,
  readOnly: false,
  selected: "",
  href: null,
  image: null,
} as const;
const image = { src: "/i.png", name: "i.png" };

test("a field alone, else what's under the pointer together, else no menu", () => {
  expect(
    pageMenu({ ...nothing, field: "text", selected: "hi", href: "/x" })
  ).toEqual({ kind: "field", cut: true, copy: true, paste: true });
  expect(pageMenu({ ...nothing, selected: "hi", href: "/x" })).toEqual({
    kind: "content",
    text: "hi",
    href: "/x",
    image: null,
  });
  // An image in a link: both.
  expect(pageMenu({ ...nothing, href: "/x", image })).toEqual({
    kind: "content",
    text: null,
    href: "/x",
    image,
  });
  expect(pageMenu(nothing)).toBeNull();
  expect(pageMenu({ ...nothing, selected: "  \n" })).toBeNull();
});

test("a field's commands: nothing selected, read-only, a password", () => {
  expect(pageMenu({ ...nothing, field: "text" })).toEqual({
    kind: "field",
    cut: false,
    copy: false,
    paste: true,
  });
  expect(
    pageMenu({ ...nothing, field: "text", readOnly: true, selected: "hi" })
  ).toEqual({ kind: "field", cut: false, copy: true, paste: false });
  // A password's words never leave it by the menu.
  expect(
    pageMenu({ ...nothing, field: "password", selected: "secret" })
  ).toEqual({ kind: "field", cut: false, copy: false, paste: true });
});

test("an image's file name", () => {
  expect(imageName("shot.png", "data:image/jpeg;base64,AAA")).toBe("shot.png");
  expect(imageName("A diagram", "https://e.com/a/b/c.jpg?w=2")).toBe("c.jpg");
  expect(imageName("", "data:image/png;base64,AAA")).toBe("image");
});
