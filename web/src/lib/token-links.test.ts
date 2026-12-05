import { expect, test } from "bun:test";

test("a sent message's tokens become the links its bubble draws as pills", async () => {
  const { tokened } = await import("./token-links");
  expect(tokened("See [Image #1] and [Video #2], then [Image #1].")).toBe(
    "See [Image #1](#zero-attached-1) and [Video #2](#zero-attached-2v), then [Image #1](#zero-attached-1)."
  );
  expect(tokened("Read [File #3].")).toBe("Read [File #3](#zero-attached-3f).");
  expect(tokened("No tokens [here](x)")).toBe("No tokens [here](x)");
});

test("a Mac's video line is hidden, its stills folded into one tile", async () => {
  const { shownText, tilesOf } = await import("./token-links");
  const text =
    'Look at [Video #1] and [Image #1].\n\n[Video #1: /v/clip.mov, 0:12 long, 1920×1080. Stills from it: [Image #2] at 0:00, [Image #3] at 0:06. It\'s a video: cut the frames you need with `zero video "/v/clip.mov"`.]';
  expect(shownText(text)).toBe("Look at [Video #1] and [Image #1].");
  expect(tilesOf(text, ["/a.png", "/s1.jpg", "/s2.jpg"])).toEqual([
    { path: "/s1.jpg", video: "/v/clip.mov" },
    { path: "/a.png" },
  ]);
  expect(tilesOf("plain", ["/a.png"])).toEqual([{ path: "/a.png" }]);
});

test("a slash command starting a line is marked; a path or one mid-line isn't", async () => {
  const { slashCommands } = await import("./token-links");
  const marked = (value: string, before?: string) => {
    const tree = {
      type: "root",
      children: [
        {
          type: "paragraph",
          children: [
            ...(before ? [{ type: "strong", children: [] }] : []),
            { type: "text", value },
          ],
        },
      ],
    };
    slashCommands()(tree as never);
    return (tree.children[0].children as { value?: string; data?: unknown }[])
      .filter((c) => c.data)
      .map((c) => c.value);
  };
  expect(marked("/review the diff")).toEqual(["/review"]);
  expect(marked("first\n/compact now")).toEqual(["/compact"]);
  expect(marked("/usr/bin is a path")).toEqual([]);
  expect(marked("run /review")).toEqual([]);
  expect(marked("/review", "after bold")).toEqual([]);
});

test("a text already marked keeps its mark", async () => {
  const { slashCommands } = await import("./token-links");
  const loop = { type: "text", value: "@review", data: { hName: "span" } };
  const tree = {
    type: "paragraph",
    children: [{ type: "text", value: "Run " }, loop],
  };
  slashCommands()(tree as never);
  expect(tree.children[1]).toBe(loop);
});
