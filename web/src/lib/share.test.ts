import { expect, test } from "bun:test";
import { takeHanded } from "./handed";
import { drop, handTo, type Item, itemsOf, offered, shareUrl } from "./share";

test("itemsOf keeps named items only", () => {
  expect(
    itemsOf([
      { name: "a.jpg", type: "image/jpeg", size: 3 },
      { type: "x" },
      null,
    ])
  ).toEqual([{ name: "a.jpg", type: "image/jpeg", size: 3 }]);
  expect(itemsOf("no")).toEqual([]);
});

test("a file's address escapes its name", () => {
  expect(shareUrl("s1", "IMG 1.jpg")).toBe("zero-share://s1/IMG%201.jpg");
});

test("a share told again is read once; its read files go to the composer picked", async () => {
  const reads: string[] = [];
  const read = (_id: string, item: Item) => {
    reads.push(item.name);
    return item.name === "bad.jpg"
      ? Promise.reject(new Error("the app answered 404"))
      : Promise.resolve(new File(["x"], item.name, { type: "video/mp4" }));
  };
  const detail = {
    id: "share-1",
    items: [
      { name: "a.mp4", type: "video/mp4", size: 1 },
      { name: "bad.jpg", type: "image/jpeg", size: 1 },
    ],
  };
  offered(detail, read);
  offered(detail, read);
  await new Promise((r) => setTimeout(r, 0));
  expect(reads).toEqual(["a.mp4", "bad.jpg"]);
  handTo("share-1", "t1");
  expect(takeHanded("t1")?.map((f) => f.name)).toEqual(["a.mp4"]);
  expect(takeHanded("t1")).toBeNull();
});

test("a dropped share hands nothing", () => {
  offered({ id: "share-2", items: [{ name: "a.jpg" }] }, () =>
    Promise.resolve(new File([], "a.jpg"))
  );
  drop("share-2");
  handTo("share-2", "new");
  expect(takeHanded("new")).toBeNull();
});
