import type { Page } from "@playwright/test";

const MARKDOWN_MARKS = /\*|`|\[|\]\(|!\[/u;
const ANGLE_TAIL = / <.*/u;

// Every frame of a reply as it streams in, from the first frame it shows until it ends with `end`: its words, then
// each link's and image's address in <>. `skip` replies starting the same way came before it.
export function streamed(page: Page, start: string, end: string, skip = 0) {
  return page.evaluate(
    ([first, last, skipped]) =>
      new Promise<string[]>((done) => {
        const frames: string[] = [];
        const look = () => {
          const reply = [...document.querySelectorAll(".prose-zero")].filter(
            (el) => el.textContent?.startsWith(first)
          )[skipped];
          const text = reply?.textContent;
          const links = [...(reply?.querySelectorAll("a, img") ?? [])].map(
            (el) => ` <${el.getAttribute("href") ?? el.getAttribute("src")}>`
          );
          if (text) {
            frames.push(text + links.join(""));
          }
          if (text?.endsWith(last)) {
            done(frames);
          } else {
            requestAnimationFrame(look);
          }
        };
        look();
      }),
    [start, end, skip] as const
  );
}

// Frames that show Markdown's own marks (**, `, [, ](, ![) as text.
export const marks = (frames: string[]) =>
  frames.filter((frame) => MARKDOWN_MARKS.test(frame.replace(ANGLE_TAIL, "")));
