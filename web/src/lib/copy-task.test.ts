import { expect, test } from "bun:test";
import { whole } from "./copy-task";
import { zero } from "./zero";

test("a whole conversation reads its older pages one after another, each before the first item it has", async () => {
  const asked: string[] = [];
  const pages: Record<string, { id: string }[]> = {
    i5: [{ id: "i3" }, { id: "i4" }],
    i3: [{ id: "i1" }, { id: "i2" }],
  };
  (zero as { call?: unknown }).call = (
    op: string,
    fields: { before?: string }
  ) => {
    if (op === "recent") {
      return Promise.resolve({
        conversation: { id: "s9", items: [{ id: "i5" }] },
        earlier: 4,
      });
    }
    asked.push(String(fields.before));
    return Promise.resolve(pages[String(fields.before)] ?? []);
  };
  const got = await whole("s9");
  expect(asked).toEqual(["i5", "i3"]);
  expect(got.items.map((i) => i.id)).toEqual(["i1", "i2", "i3", "i4", "i5"]);
  (zero as { call?: unknown }).call = Object.getPrototypeOf(zero).call;
});
