// A message's math drawn by KaTeX, loaded with the first message that has some (prose.tsx Tex). copy-tex: a selection
// across drawn math copies its TeX.
import katex from "katex";
import "katex/contrib/copy-tex";
// Not in the package's exports, so by its path.
import "../../node_modules/katex/dist/katex.min.css";

// ponytail: TeX KaTeX can't read is drawn as its source in red (throwOnError off), not as an error of the page's.
export const render = (tex: string, into: HTMLElement, display: boolean) =>
  katex.render(tex, into, { displayMode: display, throwOnError: false });
