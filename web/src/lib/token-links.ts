// A sent message's words with each attachment's token ("[Image #2]") a link its bubble draws as a pill (the Mac's
// ImageToken.linked; Prose's link draws it). The tokens are lib/tokens' own.
import { namedIn, tokenOf } from "./tokens";

export const TOKEN = "#zero-attached-";
export function tokened(text: string) {
  let out = text;
  for (const n of namedIn(text))
    for (const video of [false, true]) out = out.replaceAll(tokenOf(n, video), `[${tokenOf(n, video).slice(1, -1)}](${TOKEN}${n}${video ? "v" : ""})`);
  return out;
}
