import { expect, test } from "bun:test";
import { attachable, compact, namedIn, naming, removed, shifted, tokenOf } from "./tokens";

test("an attachment's token names it by number", () => {
  expect(tokenOf(2)).toBe("[Image #2]");
  expect(tokenOf(1, true)).toBe("[Video #1]");
  expect([...namedIn("see [Image #2] and [Video #3], not [Image #x]")]).toEqual([2, 3]);
});

test("sent, only the named attachments go, numbered from 1 in their order", () => {
  expect(compact("b [Image #3] a [Image #1]", 3)).toEqual({ text: "b [Image #2] a [Image #1]", kept: [0, 2] });
  expect(compact("no token", 2)).toEqual({ text: "no token", kept: [] });
  // A number no attachment has stays as the words it is.
  expect(compact("[Image #9] [Image #2]", 2)).toEqual({ text: "[Image #9] [Image #1]", kept: [1] });
});

test("words given back keep their images: tokens moved up, unnamed ones named", () => {
  expect(shifted("x [Image #1] [Video #2]", 2)).toBe("x [Image #3] [Video #4]");
  expect(naming("look", 2)).toBe("look [Image #1] [Image #2]");
  expect(naming("look [Image #2]", 2)).toBe("look [Image #2] [Image #1]");
  expect(naming("", 1)).toBe("[Image #1]");
  expect(naming("as is", 0)).toBe("as is");
});

test("an attachment removed takes its token and closes the numbers", () => {
  expect(removed("a [Image #1] b [Image #2] c [Image #3]", 2)).toBe("a [Image #1] b c [Image #2]");
});

test("only images and videos are attached", () => {
  expect(attachable("image/png")).toBe(true);
  expect(attachable("video/mp4")).toBe(true);
  expect(attachable("text/plain")).toBe(false);
  expect(attachable("")).toBe(false);
});
