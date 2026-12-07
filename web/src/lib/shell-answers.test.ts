import { expect, test } from "bun:test";
import { answerCall, pageId } from "./shell-answers";

test("a notification's answer is made as the card makes it", () => {
  expect(answerCall(1, undefined)).toEqual({ op: "choose", option: 1 });
  expect(answerCall(0, "  ")).toEqual({ op: "choose", option: 0 });
  expect(answerCall(2, " Ship it ")).toEqual({
    op: "answer",
    option: 2,
    text: "Ship it",
  });
  expect(answerCall(undefined, "Later")).toEqual({
    op: "reply",
    text: "Later",
  });
  expect(answerCall(-1, "")).toBeNull();
  expect(answerCall(1.5, undefined)).toBeNull();
  expect(answerCall(undefined, undefined)).toBeNull();
});

test("an id from its own Mac finds its mirror here", () => {
  expect(pageId("a1", ["a1", "a1@m2"])).toBe("a1");
  expect(pageId("a1", ["a10@m2", "a1@m2"])).toBe("a1@m2");
  expect(pageId("a9", ["a1"])).toBe("a9");
});
