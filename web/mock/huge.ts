import type { Item } from "../src/lib/zero";

const AFTER_SPACE = /(?<= )/u;

// A task the size of a lead's after a day (a transcript over 100 MB, thousands of turns), for the memory checks:
// `mockHuge` (server.ts) seeds it and streams more into it, fast.

export const SHOTS = "/Users/you/Zero/shots/";
const asked = [
  "Find why the page holds so much memory",
  "Make the build faster on the M1",
  "Check the relay's limits in production",
  "Tidy the conversation store",
  "Add a test for the window's arithmetic",
  "Look at the rail in dark mode at 390 px",
];
const line = (n: number, t: number) =>
  `ok ${n + 1} - src/lib/case-${(n * 7 + t) % 97}.test.ts > keeps what it should and drops the rest (${(n * 37 + t) % 900} ms)`;
// A line kept, else added or removed by turns.
const diffMark = (n: number) => {
  if (n % 3) {
    return " ";
  }
  return n % 2 ? "+" : "-";
};
const diff = (t: number) =>
  [
    "@@ -10,7 +10,9 @@",
    ...Array.from(
      { length: 24 },
      (_, n) =>
        `${diffMark(n)} const value${n} = compute(${t}, ${n}); // the line as it reads`
    ),
  ].join("\n");
const code = (t: number) =>
  [
    "```ts",
    ...Array.from(
      { length: 14 },
      (_, n) =>
        `export const step${t}_${n} = (items: Item[]) => items.filter((i) => i.at > ${n * t}).map((i) => i.id);`
    ),
    "```",
  ].join("\n");

// Turn `t`'s items, `at` its start (ms). Every 25th answer shows a screenshot, every 50th message carries one.
export function hugeTurn(t: number, at: number): Item[] {
  const id = (s: string) => `h${t}${s}`;
  const text = `${asked[t % asked.length]}, round ${t + 1}. Keep the page under 300 MB, and say what you measured, with the numbers before and after.`;
  const shot = `${SHOTS}shot-${t}.png`;
  return [
    {
      id: id("u"),
      kind: {
        type: "user",
        text,
        ...(t % 50 === 7 && { images: [`${SHOTS}sent-${t}.png`] }),
      },
      status: "done",
      at,
    },
    {
      id: id("t"),
      kind: {
        type: "tool",
        name: "Read",
        detail: JSON.stringify({
          file_path: `/Users/you/Zero/web/src/lib/file-${t % 40}.ts`,
        }),
      },
      status: "done",
      at: at + 1000,
    },
    {
      id: id("c"),
      kind: {
        type: "command",
        command: "cd web && bun test src",
        cwd: "/Users/you/Zero",
        description: "Run the unit tests",
        output: `${Array.from({ length: 200 }, (_, n) => line(n, t)).join("\n")}\n`,
        exitCode: 0,
        durationMs: 4200,
      },
      status: "done",
      at: at + 2000,
    },
    {
      id: id("f"),
      kind: {
        type: "fileChange",
        changes: [
          {
            path: `/Users/you/Zero/web/src/lib/file-${t % 40}.ts`,
            kind: "update",
            diff: diff(t),
          },
        ],
      },
      status: "done",
      at: at + 3000,
    },
    {
      id: id("m"),
      kind: {
        type: "agent",
        text: `The tests pass for round ${t + 1}; now the store.`,
        finalAnswer: false,
      },
      status: "done",
      at: at + 4000,
    },
    {
      id: id("a"),
      kind: { type: "agent", text: answer(t, shot), finalAnswer: true },
      status: "done",
      at: at + 5000,
    },
  ];
}

export const answer = (t: number, shot: string) =>
  [
    `## Round ${t + 1}`,
    `Done: **${asked[t % asked.length].toLowerCase()}**. The store now holds a window of the conversation, and the rest is read again when the page scrolls up. Three files changed:`,
    "- `web/src/lib/zero.ts`: the window and its cap.\n- `web/src/lib/timeline.ts`: blocks from the window.\n- `web/src/components/conversation.tsx`: the anchor row kept in place.",
    code(t),
    ...(t % 25 === 3 ? [`![Screenshot of round ${t + 1}](${shot})`] : []),
    "| Before | After |\n| --- | --- |\n| 8.4 GB | 240 MB |",
    "The checks pass: `bunx tsc --noEmit`, `bun test src` and `bun run build`.",
  ].join("\n\n");

// What the streamed turn says, a delta at a time: the command's output by line, the answer by word.
export const outputLines = (t: number) =>
  Array.from({ length: 200 }, (_, n) => `${line(n, t)}\n`);
export const answerWords = (t: number) =>
  answer(t, `${SHOTS}shot-${t}.png`).split(AFTER_SPACE);
