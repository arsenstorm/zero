import { expect, test } from "bun:test";
import { closes, keepClose } from "./closes";

test("the link's last 20 closes are kept, newest first, with their times", () => {
  const kept = new Map<string, string>();
  Object.assign(globalThis, {
    localStorage: {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => kept.set(k, v),
    },
  });
  try {
    expect(closes()).toEqual([]);
    for (let n = 0; n < 25; n += 1) {
      keepClose(
        `It closed (1000: close ${n})`,
        new Date(Date.UTC(2026, 11, 6, 0, n))
      );
    }
    const all = closes();
    expect(all.length).toBe(20);
    expect(all[0]).toEqual({
      at: "2026-12-06T00:24:00.000Z",
      why: "It closed (1000: close 24)",
    });
    expect(all.at(-1)?.why).toBe("It closed (1000: close 5)");
    kept.set("zero.closes", "not json");
    expect(closes()).toEqual([]);
  } finally {
    Reflect.deleteProperty(globalThis, "localStorage");
  }
});
