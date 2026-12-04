import { expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { shapeOf } from "../../vite.config";

test("an icon's SVG as React's elements: nested, its attributes by React's names", () => {
  expect(
    shapeOf(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><g fill="none" stroke-width="1.5" class="a"><path d="M1 1" data-color="color-2"></path><line x1="1"/></g><rect x="2"></rect></svg>'
    )
  ).toEqual([
    "svg",
    { xmlns: "http://www.w3.org/2000/svg", viewBox: "0 0 18 18" },
    [
      "g",
      { fill: "none", strokeWidth: "1.5", className: "a" },
      ["path", { d: "M1 1", "data-color": "color-2" }],
      ["line", { x1: "1" }],
    ],
    ["rect", { x: "2" }],
  ]);
});

type Shape = [string, Record<string, string>, ...Shape[]];
const count = ([, , ...children]: Shape): number =>
  1 + children.reduce((n, c) => n + count(c), 0);

// Where zero-private is beside this repo: every icon read whole, an element for each of its tags.
const icons = process.env.ZERO_PRIVATE ?? "../../zero-private/icons/macos";
test.skipIf(!existsSync(icons))("every Nucleo icon reads whole", () => {
  for (const file of readdirSync(icons).filter((f) => f.endsWith(".svg"))) {
    const svg = readFileSync(`${icons}/${file}`, "utf8");
    const shape = shapeOf(svg);
    expect(shape?.[0]).toBe("svg");
    expect(shape ? count(shape) : 0).toBe(svg.match(/<[a-z]/gu)?.length ?? 0);
  }
});
