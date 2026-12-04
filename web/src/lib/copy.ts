import { errorText, zero } from "./zero";

type Clipboard = { writeText: (text: string) => Promise<void> } | undefined;

// Text to the clipboard; where the browser has none (a page not served securely) or refuses it, `fail` says so: a
// Copy that copied nothing never passes for one that did.
export const copyWith = (
  clipboard: Clipboard,
  text: string,
  fail: (said: string) => void
) =>
  (clipboard ? clipboard.writeText(text) : Promise.reject()).catch(() =>
    fail(
      "Zero couldn't copy that: this browser didn't let it use the clipboard."
    )
  );

// Said by the Rail's dialog, as a menu's row is gone by then.
export const copy = (text: string) =>
  copyWith(navigator.clipboard, text, zero.fail);

// What a task's Copy menu puts on the clipboard beyond its id, link and title (the Mac's TaskCopy): Markdown to paste
// elsewhere. The ones that read the conversation are in lib/copy-task.ts, loaded on the click.

/** [title](link), its brackets escaped so the link holds. */
export const titleLink = (title: string, link: string) =>
  `[${title.replaceAll("[", "\\[").replaceAll("]", "\\]")}](${link})`;

/** Text that has to be read first, then copied; nothing to copy (`null`) or a failed read is said, never passed over. */
export const copyLater = (text: Promise<string | null>, none: string) =>
  text.then(
    (words) => (words ? copy(words) : zero.fail(none)),
    (e) => zero.fail(`Zero couldn't copy that: ${errorText(e)}`)
  );
