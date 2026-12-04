import { expect, test } from "bun:test";
import { plain } from "./plain";

test("Markdown's marks come out, the words stay", () => {
  expect(plain("Say **the plan** and `bun test`")).toBe(
    "Say the plan and bun test"
  );
  expect(plain("Say **the plan** and `bun")).toBe("Say the plan and bun");
  expect(plain("See [PR 151](https://github.com/x/y/pull/151) now")).toBe(
    "See PR 151 now"
  );
  expect(plain("_quietly_ and *softly*, ~~not~~ __bold__")).toBe(
    "quietly and softly, not bold"
  );
  expect(plain("## Heading")).toBe("Heading");
  expect(plain("- a list item")).toBe("a list item");
  expect(plain("- [ ] a task and 2) a step")).toBe("a task and 2) a step");
  expect(plain(">= 3 items")).toBe(">= 3 items");
  expect(plain("snake_case_name and 2 * 3 * 4")).toBe(
    "snake_case_name and 2 * 3 * 4"
  );
  expect(plain("Fix the flaky checkout spec")).toBe(
    "Fix the flaky checkout spec"
  );
  expect(
    plain(
      "Follow <!-- loop: sweep -->\n## Loop: sweep\n\nDo it\n<!-- /loop: sweep --> now"
    )
  ).toBe("Follow @sweep now");
  expect(plain("Reply to: Follow <!-- loop: sweep -->\n## Loop: sw")).toBe(
    "Reply to: Follow @sweep"
  );
  expect(plain("a <!-- note --> b <!-- cut")).toBe("a  b ");
});
