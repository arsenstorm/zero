// Run by load-order.test.ts in a bun of its own, so its module registry starts empty: loads the page's modules with
// `first` before the others, then renders Join and Settings' parts to a string. A cycle that reads an import while
// its module is still loading (Settings > ZeroAccount > Join > Settings) throws here, as it does in the page.
import { plugin } from "bun";
import { inTurn } from "../lib/in-turn";

const NUCLEO = /^nucleo\//u;
const LUCIDE = /^lucide$/u;
const URL_RAW_CSS = /\?(?<kind>url|raw)$|\.css$/u;
const ANYTHING = /.*/u;

// What Vite gives the page and bun doesn't: Nucleo's icons (none: Lucide's are drawn), asset URLs and raw files, CSS.
plugin({
  name: "vite-only",
  setup(build) {
    // bun reads `virtual:` as a namespace of its own.
    build.onLoad({ filter: NUCLEO, namespace: "virtual" }, () => ({
      contents: "export default null;",
      loader: "js",
    }));
    build.onLoad({ filter: LUCIDE, namespace: "virtual" }, () => ({
      contents: 'export * from "lucide-react";',
      loader: "js",
    }));
    build.onResolve({ filter: URL_RAW_CSS }, (args) => ({
      path: args.path,
      namespace: "stub",
    }));
    build.onLoad({ filter: ANYTHING, namespace: "stub" }, () => ({
      contents: 'export default "";',
      loader: "js",
    }));
  },
});

const modules: Record<string, string> = {
  root: "../routes/__root",
  Settings: "./settings",
  ZeroAccount: "./zero-account",
  Join: "./join",
};
const [, , first] = process.argv;
// One by one, the asked one first: the order is what's checked.
await inTurn(
  [first, ...Object.keys(modules).filter((m) => m !== first)],
  (name) => import(modules[name])
);

const { createElement: h } = await import("react");
const { renderToString } = await import("react-dom/server");
const { Join } = await import("./join");
const { Section, Row } = await import("./settings");
const machine = {
  signing: "c2lnbmluZw==",
  noise: "bm9pc2U=",
  relay: "https://relay.example",
  mac: "a1b2c3d4e5f60718",
};
const join = renderToString(
  h(Join, { machine, statement: null, back: () => undefined })
);
const settings = renderToString(
  h(Section, { title: "A section", children: h(Row, { title: "A row" }) })
);
if (!(join.includes("Join a machine") && settings.includes("A row"))) {
  throw new Error("rendered without its text");
}
console.log("rendered");
