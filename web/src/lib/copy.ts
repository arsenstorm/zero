import { zero } from "./zero";

type Clipboard = { writeText: (text: string) => Promise<void> } | undefined;

// Text to the clipboard; where the browser has none (a page not served securely) or refuses it, `fail` says so: a
// Copy that copied nothing never passes for one that did.
export const copyWith = (clipboard: Clipboard, text: string, fail: (said: string) => void) =>
  (clipboard ? clipboard.writeText(text) : Promise.reject()).catch(() => fail("Zero couldn't copy that: this browser didn't let it use the clipboard."));

// Said by the Rail's dialog, as a menu's row is gone by then.
export const copy = (text: string) => copyWith(navigator.clipboard, text, zero.fail);
