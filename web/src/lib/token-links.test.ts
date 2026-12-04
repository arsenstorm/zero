import { expect, test } from "bun:test";

test("a sent message's tokens become the links its bubble draws as pills", async () => {
  const { tokened } = await import("./token-links");
  expect(tokened("See [Image #1] and [Video #2], then [Image #1].")).toBe(
    "See [Image #1](#zero-attached-1) and [Video #2](#zero-attached-2v), then [Image #1](#zero-attached-1)."
  );
  expect(tokened("Read [File #3].")).toBe("Read [File #3](#zero-attached-3f).");
  expect(tokened("No tokens [here](x)")).toBe("No tokens [here](x)");
});
