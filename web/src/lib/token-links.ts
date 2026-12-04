// A sent message's words with each attachment's token ("[Image #2]") a link its bubble draws as a pill (the Mac's
// ImageToken.linked; Prose's link draws it). The tokens are lib/tokens' own.
import { type Kind, namedIn, tokenOf } from "./tokens";

export const TOKEN = "#zero-attached-";
// Each kind's link ends with its letter, so the pill draws its icon.
const KINDS: [Kind, string][] = [
  ["Image", ""],
  ["Video", "v"],
  ["File", "f"],
];
export function tokened(text: string) {
  let out = text;
  for (const n of namedIn(text)) {
    for (const [kind, end] of KINDS) {
      out = out.replaceAll(
        tokenOf(n, kind),
        `[${tokenOf(n, kind).slice(1, -1)}](${TOKEN}${n}${end})`
      );
    }
  }
  return out;
}
