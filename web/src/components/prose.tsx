import {
  type ComponentProps,
  createContext,
  type ElementType,
  Fragment,
  type HTMLAttributes,
  type MouseEvent,
  memo,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import Markdown, { type Components, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";
import { useTheme } from "../lib/appearance";
import { useCopied } from "../lib/copy";
import { MATH, withMath } from "../lib/math";
import {
  loopMentions,
  type PadSection,
  padAddresses,
  zeroHref,
} from "../lib/pads";
import { pictureSize } from "../lib/picture-size";
import { githubIn, type Known, type Piece, refs, withRepos } from "../lib/refs";
import { slashCommands, TOKEN } from "../lib/token-links";
import { withKeys } from "../lib/with-keys";
import { errorText, type PictureSource, useZero, zero } from "../lib/zero";
import { Anchor } from "./ui/anchor";
import { Icon } from "./ui/icon";
import { propertyLink, wordLink } from "./ui/look";

const HTTPS = /(?<link>\[[^\]\n]+\]\(https?:\/\/[^)\s]+\))/u;
const MARKDOWN_LINK = /^\[(?<text>.+)\]\((?<url>.+)\)$/u;

interface Hast {
  children?: Hast[];
  position?: { start: { line: number; offset?: number } };
  properties?: Record<string, unknown>;
  tagName?: string;
  type?: string;
  value?: string;
}
interface Node {
  node?: Hast;
}

// Where a link opens is Anchor's to say (lib/links): a pad or a page of Zero's here, another site in a new tab.
// An attachment's token in a sent message ("[Image #2]", linked by `tokened`): a pill, as the composer showed it.
// An attachment's token by the kind its link ends with: a video, a file, else an image.
function tokenIcon(href: string) {
  if (href.endsWith("v")) {
    return "media-play";
  }
  return href.endsWith("f") ? "file-content" : "image";
}

const PILL =
  "bg-ink/10 inline-flex items-center gap-1 rounded-md px-1.5 align-baseline text-[0.9em] leading-[1.45] font-medium whitespace-nowrap";
// What a sent message's image pill opens (Bubble's): its n-th attachment, n the button's value.
export const OpenImage = createContext<
  ((e: MouseEvent<HTMLButtonElement>) => void) | null
>(null);
function ProseLink({ node: _, ...rest }: ComponentProps<"a"> & Node) {
  const open = useContext(OpenImage);
  if ("data-ref" in rest) {
    return <Anchor {...rest} className={propertyLink} />;
  }
  if (!rest.href?.startsWith(TOKEN)) {
    return <Anchor {...rest} />;
  }
  const kind = tokenIcon(rest.href);
  const icon = <Icon className="size-[1em]" name={kind} />;
  // An image's pill opens it, where its message (Bubble) says how: by its number.
  if (kind === "image" && open) {
    return (
      <button
        className={`${PILL} hover:bg-ink/15 cursor-pointer`}
        onClick={open}
        type="button"
        value={Number.parseInt(rest.href.slice(TOKEN.length), 10)}
      >
        {icon}
        {rest.children}
      </button>
    );
  }
  return (
    <span className={PILL}>
      {icon}
      {rest.children}
    </span>
  );
}
// A pad's headings by their line, as zerod read them: a heading takes its section's anchor, so #section reaches it.
// Only the ones zerod counts get one (a setext heading or one in a quote has none), so none drifts.
// A pad's first line "# <its title>" is folded away, as the Mac does: the page's title says it already.
const Anchors = createContext<{
  slugs: Map<number, string>;
  fold?: string;
} | null>(null);
const heading = (Tag: ElementType) =>
  function Heading({ node, ...rest }: ComponentProps<"h1"> & Node) {
    const anchors = useContext(Anchors);
    const line = node?.position?.start.line;
    if (
      line === 1 &&
      Tag === "h1" &&
      anchors?.fold &&
      rest.children === anchors.fold
    ) {
      return null;
    }
    return (
      <Tag
        dir="auto"
        id={line ? anchors?.slugs.get(line) : undefined}
        {...rest}
      />
    );
  };
// A pad's ticked item's words dimmed, as the Mac's (its box stays at full ink); its box is its first child, or its
// paragraph's in a loose list.
const ticked = (li?: Hast) =>
  [li?.children?.[0], li?.children?.[0]?.children?.[0]].some(
    (c) => c?.tagName === "input" && !!c.properties?.checked
  );
function Item({ node, className, ...rest }: ComponentProps<"li"> & Node) {
  const pad = useContext(Anchors);
  return (
    <li
      className={
        pad && ticked(node) ? `${className ?? ""} text-faint` : className
      }
      dir="auto"
      {...rest}
    />
  );
}
// A task list's box: Zero's own, at full contrast (not the browser's greyed disabled one). Read-only here; a pad's
// editor ticks its own.
function TaskBox({
  node: _,
  type,
  checked,
  ...rest
}: ComponentProps<"input"> & Node) {
  if (type !== "checkbox") {
    return <input checked={checked} type={type} {...rest} />;
  }
  return <TickBox checked={!!checked} />;
}
// Sized and placed by `task-box` (styles.css). Its edge a ring inside it, not a border: a button's baseline is its
// content's foot, so a border put the box its width lower than the sums say. The tick out of the flow: in it, its foot
// was the box's baseline, and a ticked box sat lower than an empty one.
export function TickBox({
  checked,
  tick,
}: {
  checked: boolean;
  tick?: () => void;
}) {
  // Read-only, it's disabled: drawn as it is (no browser box, so not greyed), and not in the tab order.
  return (
    <span className="task-box relative mr-2 inline-block">
      <input
        checked={checked}
        className={`absolute inset-0 size-full appearance-none rounded-[5px] inset-ring ${checked ? "bg-ink inset-ring-ink" : "inset-ring-stroke"} ${tick ? "cursor-pointer" : ""}`}
        disabled={!tick}
        onChange={tick}
        type="checkbox"
      />
      {checked ? (
        <Icon
          className="text-on-knob pointer-events-none absolute inset-0 m-auto size-3"
          name="check"
        />
      ) : null}
    </span>
  );
}
// Where a conversation's pictures come from: its task (zerod serves a picture its words name, wherever it is) and the
// machine it runs on. A pad's pictures have neither: this machine's zerod, from the pad's folder.
export const PictureFrom = createContext<PictureSource>({});
// A picture by its path on Zero's machine (an image pasted into a pad, kept in its .assets folder): drawn through zerod,
// as the browser can't read the path; one with an address as it is. Its room kept until it comes.
// A line of Zero's own (a notice, an ask's words), which may name a page as Markdown does: [its words](https://…).
// The words alone are drawn, as a link; the address, however long, is never on the page. Any other long word breaks.
// An issue's or pull request's id in its other words ("ENG-12", "web#20") is a link too, where Zero can place it
// (lib/refs).
export function Linked({ text }: { text: string }) {
  const known = useKnown();
  return withKeys(text.split(HTTPS)).map(({ key, item: piece }, i) => {
    const [, words, href] = (i % 2 && piece.match(MARKDOWN_LINK)) || [];
    if (href) {
      return (
        <Anchor className={wordLink} href={href} key={key}>
          {words}
        </Anchor>
      );
    }
    return (
      <Fragment key={key}>
        {withKeys(refs(piece, known), (p) =>
          typeof p === "string" ? p : p.text
        ).map(({ key: k, item: p }) =>
          typeof p === "string" ? (
            p
          ) : (
            <Anchor className={propertyLink} href={p.url} key={k}>
              {p.text}
            </Anchor>
          )
        )}
      </Fragment>
    );
  });
}

// Zero's own line with a command in backticks ("Ran by your rule `bench`"): the command as the conversation's inline
// code (.prose-zero code), on a tint of the text so it shows on any fill.
export function Ticked({ text }: { text: string }) {
  return withKeys(text.split("`")).map(({ key, item: piece }, i) =>
    i % 2 ? (
      <code
        className="bg-ink/[0.07] rounded-[4px] box-decoration-clone px-[0.3em] py-[0.1em] font-mono text-[0.88em]"
        key={key}
      >
        {piece}
      </code>
    ) : (
      <Fragment key={key}>{piece}</Fragment>
    )
  );
}

// The GitHub addresses of the task whose words are drawn (its RefsFor), where repo#N finds its owner.
const RefsFrom = createContext<string[]>([]);
const SAID = new Set(["user", "agent", "notice"]);
let teamsAsked = false;
// The connected Linear workspace's teams, read once the page is ready (no read of its own while Settings has one).
export function useLinearTeams() {
  const teams = useZero(
    (s) => s.integrations?.linearTeams ?? s.linkHints?.linearTeams
  );
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (ready && !zero.state.integrations && !teamsAsked) {
      teamsAsked = true;
      zero.loadIntegrations().catch(() => {
        teamsAsked = false;
      });
    }
  }, [ready]);
  return (teams ?? {}) as Record<string, string>;
}
function useKnown(): Known {
  const teams = useLinearTeams();
  const own = useContext(RefsFrom);
  const repos = useZero(
    (s) => s.integrations?.githubRepos ?? s.linkHints?.githubRepos
  );
  const github = useMemo(() => withRepos(own, repos), [own, repos]);
  return useMemo(() => ({ teams, github }), [teams, github]);
}
// What a task's words may name: its attributes, its issues' PRs, its follows and its conversation's words, and `words`
// of the card drawn (an ask's own). The list kept while its addresses stay the same, so a reply streaming in parses
// nothing again.
export function RefsFor({
  task,
  words = [],
  children,
}: {
  task?: string | null;
  words?: (string | null | undefined)[];
  children: ReactNode;
}) {
  const summary = useZero((s) => s.tasks.find((t) => t.id === task));
  const conversation = useZero((s) =>
    task ? s.conversations[task] : undefined
  );
  const follows = useZero((s) => (task ? s.follows?.[task] : undefined));
  const all = [
    ...words,
    ...Object.values(summary?.attributes ?? {}),
    ...Object.values(conversation?.attributes ?? {}),
    ...(conversation?.issues ?? []).map((i) => i.pr),
    ...(follows ?? []).flatMap((f) => [f.topic, f.summary]),
    ...(conversation?.items ?? []).map((i) =>
      SAID.has(i.kind.type) && "text" in i.kind ? i.kind.text : null
    ),
  ];
  const key = githubIn(all).join("\n");
  const github = useMemo(() => (key ? key.split("\n") : []), [key]);
  return <RefsFrom.Provider value={github}>{children}</RefsFrom.Provider>;
}

const PICTURE_SIDE = 1600;
export function Picture({
  node: _,
  src,
  alt,
  ...rest
}: ComponentProps<"img"> & Node) {
  const path = typeof src === "string" && src.startsWith("/") ? src : null;
  const [shown, setShown] = useState(() =>
    path ? (zero.seen.get(`${PICTURE_SIDE} ${path}`) ?? null) : (src ?? null)
  );
  // Why it can't be shown: zerod's words (an image it can't read, a video's picture without ffmpeg there).
  const [failed, setFailed] = useState<string | null>(null);
  const from = useContext(PictureFrom);
  useEffect(() => {
    if (!path || zero.seen.get(`${PICTURE_SIDE} ${path}`)) {
      return;
    }
    // Asked once more a moment later: words just come in may name it before zerod reads them as naming it.
    let live = true;
    let again: ReturnType<typeof setTimeout> | undefined;
    const ask = (last: boolean) =>
      zero.image(path, PICTURE_SIDE, from).then(
        (url) => live && setShown(url),
        (e) => {
          if (!live) {
            return;
          }
          if (last) {
            setFailed(errorText(e));
          } else {
            again = setTimeout(() => ask(true), 1500);
          }
        }
      );
    ask(false);
    return () => {
      live = false;
      clearTimeout(again);
    };
  }, [path, from]);
  // Each on a line of its own, one after another set apart as paragraphs are.
  const place = "[[data-picture]+&]:mt-[0.75em]";
  const size = useMemo(() => (shown ? pictureSize(shown) : undefined), [shown]);
  if (shown) {
    return (
      <img
        alt={alt ?? ""}
        data-picture
        height={size?.height}
        src={shown}
        width={size?.width}
        {...rest}
        className={`${place} border-stroke block h-auto max-w-full rounded-lg border`}
      />
    );
  }
  return (
    <span
      aria-label={failed ? "Zero can't show this image" : alt || "Image"}
      className={`${place} border-stroke bg-selected text-muted flex aspect-video w-full max-w-[480px] flex-col items-center justify-center gap-2 rounded-lg border text-[13px]`}
      data-picture
      role="img"
    >
      {failed === null ? null : <CantShow why={failed} />}
    </span>
  );
}

// In a picture's box that can't be shown (an image, a video's first frame): that it can't, and zerod's reason under it,
// small and muted.
export function CantShow({ why, video }: { why: string; video?: boolean }) {
  return (
    <>
      <Icon className="size-[18px]" name="image" />
      {video ? "Zero can't show this video" : "Zero can't show this image"}
      {why ? (
        <span className="text-faint line-clamp-3 text-[12px]">{why}</span>
      ) : null}
    </>
  );
}
// Each block runs the way its first strong letter does: a line in Arabic or Hebrew is set right to left, as the Mac's.
const auto = (Tag: ElementType) =>
  function Auto({ node: _, ...rest }: HTMLAttributes<HTMLElement> & Node) {
    return <Tag dir="auto" {...rest} />;
  };
// A pad's @name (loopMentions): a token when a loop has that name, as the Mac's (its ink, medium weight, no fill),
// opening the loop. A slash command in the user's message (slashCommands) is one too. `data-token` marks both, for a
// message's bubble to fill them as the Mac does.
function Mention({
  node: _,
  ...rest
}: ComponentProps<"span"> &
  Node & { "data-loop"?: string; "data-skill"?: string }) {
  const name = rest["data-loop"];
  const known = useZero(
    (s) => !!name && !!s.loops?.some((l) => l.name === name)
  );
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (name && ready && !zero.state.loops) {
      zero.loopsList().catch(() => undefined);
    }
  }, [name, ready]);
  if (rest["data-skill"] !== undefined) {
    return <span {...rest} className="text-token font-medium" data-token />;
  }
  if (known && name) {
    return (
      <Anchor
        className="text-token font-medium"
        data-token
        href={`/loops/${encodeURIComponent(name)}`}
      >
        {rest.children}
      </Anchor>
    );
  }
  return <span {...rest} />;
}
// Math, drawn by KaTeX once its code is in (files/math.ts, loaded with the first math shown); its TeX until then.
type MathModule = typeof import("../files/math");
let math: MathModule | null = null;
const loadMath = () =>
  import("../files/math").then((m) => {
    math = m;
    return m;
  });
function Tex({ tex, display }: { tex: string; display: boolean }) {
  const into = useRef<HTMLSpanElement | null>(null);
  const [drawn, setDrawn] = useState<MathModule | null>(math);
  useLayoutEffect(() => {
    const el = into.current;
    if (!el) {
      return;
    }
    if (!drawn) {
      el.textContent = tex;
      loadMath().then(setDrawn, () => undefined);
      return;
    }
    drawn.render(tex, el, display);
  }, [tex, display, drawn]);
  return display ? (
    <span className="block overflow-x-auto py-1" ref={into} />
  ) : (
    <span ref={into} />
  );
}
// Inline code that holds math (lib/math.ts marks it), else code as it is.
function Code({ node: _, children, ...rest }: ComponentProps<"code"> & Node) {
  const text = typeof children === "string" ? children : null;
  if (text?.startsWith(MATH)) {
    return <Tex display={false} tex={text.slice(MATH.length)} />;
  }
  return <code {...rest}>{children}</code>;
}

// A reply's code block in colour, by its language: its words as they are until the highlighter is read (with the
// diffs' code, at idle or here), then coloured at once on every change, so a block streaming in never flickers.
type Highlight = typeof import("../files/highlight");
let highlight: Highlight | null = null;
const loadHighlight = () =>
  import("../files/highlight").then((m) => {
    highlight = m;
    return m;
  });
const LANGUAGE = /^[\w#+.-]+$/u;
function Highlighted({ code, language }: { code: string; language: string }) {
  const theme = useTheme();
  // Drawn again once its language is in, to read the highlighter then.
  const [, setLoaded] = useState(0);
  let lines: ReturnType<Highlight["tokens"]> = null;
  try {
    lines = highlight?.tokens(code, language, theme) ?? null;
  } catch {
    // A grammar that fails to load or read: its words as they are.
  }
  const waiting = lines === null;
  useEffect(() => {
    if (!waiting) {
      return;
    }
    let live = true;
    loadHighlight()
      .then((m) => m.prepare(language, theme))
      .then(
        () => live && setLoaded((n) => n + 1),
        () => undefined
      );
    return () => {
      live = false;
    };
  }, [waiting, language, theme]);
  if (!lines) {
    return <code className={`language-${language}`}>{code}</code>;
  }
  return (
    <code className={`language-${language}`}>
      {withKeys(lines, (line) => line.map((t) => t.content).join("")).map(
        ({ key, item: line }, i) => (
          <Fragment key={key}>
            {i ? "\n" : null}
            {withKeys(line, (t) => t.content).map(({ key: k, item: t }) => (
              <span
                key={k}
                style={{
                  color: t.color,
                  // Shiki's flags: 1 italic (its odd values), 2 bold, 4 underline; only italic is drawn.
                  fontStyle: (t.fontStyle ?? 0) % 2 ? "italic" : undefined,
                }}
              >
                {t.content}
              </span>
            ))}
          </Fragment>
        )
      )}
    </code>
  );
}
const textOf = (node?: Hast): string =>
  node?.value ?? node?.children?.map(textOf).join("") ?? "";
// A code block: in a pad, its language at the panel's top right, as the Mac's; in a reply, coloured by it.
function Block({ node, children, ...rest }: ComponentProps<"pre"> & Node) {
  const pad = useContext(Anchors);
  const code = node?.children?.[0];
  const language = String(
    (code?.properties?.className as string[] | undefined)?.find((c) =>
      c.startsWith("language-")
    ) ?? ""
  )
    .slice(9)
    .toLowerCase();
  if (language === "math") {
    return <Tex display tex={textOf(code).trim()} />;
  }
  if (!pad) {
    return (
      <CodeCard code={textOf(code)} language={language}>
        <pre {...rest} className={codeText}>
          {LANGUAGE.test(language) ? (
            <Highlighted code={textOf(code)} language={language} />
          ) : (
            children
          )}
        </pre>
      </CodeCard>
    );
  }
  return (
    <pre {...rest} className={pad && language ? "relative" : undefined}>
      {pad && language ? (
        <span className="text-faint absolute top-2 right-3 font-sans text-xs select-none">
          {language}
        </span>
      ) : null}
      {children}
    </pre>
  );
}
// A reply's code block as Paper's CodeCard: a card in the code fill, its language and Copy in a head line over the code.
function CodeCard({
  code,
  language,
  children,
}: {
  code: string;
  language: string;
  children: ReactNode;
}) {
  const [copied, copy] = useCopied();
  const copyIt = useCallback(() => copy(code), [copy, code]);
  return (
    <div className="bg-code border-border-subtle flex flex-col gap-2 rounded-3xl border pt-3 pb-0.5">
      <div className="flex h-7 items-center gap-2 pr-3 pl-5 text-sm font-medium">
        <Icon className="size-4" name="code" />
        <span className="min-w-0 flex-1 truncate capitalize">
          {languageNames[language] ?? (language || "Code")}
        </span>
        <button
          aria-label={copied ? "Copied" : "Copy the code"}
          className="text-muted hover:bg-hover hover:text-ink flex size-8 items-center justify-center rounded-lg"
          onClick={copyIt}
          title="Copy the code"
          type="button"
        >
          <Icon className="size-[18px]" name={copied ? "check" : "copy"} />
        </button>
      </div>
      {children}
    </div>
  );
}
// The usual languages' names in a card's head; any other is its fence's word, capitalized.
const languageNames: Record<string, string> = {
  bash: "Bash",
  css: "CSS",
  html: "HTML",
  js: "JavaScript",
  json: "JSON",
  jsx: "JSX",
  py: "Python",
  rb: "Ruby",
  sh: "Bash",
  shell: "Bash",
  sql: "SQL",
  ts: "TypeScript",
  tsx: "TSX",
  yaml: "YAML",
  yml: "YAML",
};
// The block inside its card: the card gives the fill and the corners (.prose-zero pre would give its own). WebKit sizes
// a scroller in a flex column without its sideways scrollbar (13 px where one always shows), which then covers the last
// line and brings a vertical one: the room under the code is the block's own, for the bar to take, and it never
// scrolls down. In from the card's sides, clear of its round corners.
const codeText =
  "mx-2! my-0! overflow-y-hidden! rounded-none! bg-transparent! px-3! pt-0! pb-3.5! text-[12px]! leading-5!";

// A span is a loop's @name (a pad's) or a run of words fading in (an answer read out): only the first reads the store.
function Span(props: ComponentProps<"span"> & Node & { "data-loop"?: string }) {
  if (props["data-loop"]) {
    return <Mention {...props} />;
  }
  const { node: _, ...rest } = props;
  return <span {...rest} />;
}
const components: Components = {
  p: auto("p"),
  blockquote: auto("blockquote"),
  td: auto("td"),
  th: auto("th"),
  span: Span,
  code: Code,
  pre: Block,
  a: ProseLink,
  // Its own state per address: a pad written again under it shows the new picture, not the last one.
  img: (props: ComponentProps<"img"> & Node) => (
    <Picture key={String(props.src)} {...props} />
  ),
  input: TaskBox,
  li: Item,
  h1: heading("h1"),
  h2: heading("h2"),
  h3: heading("h3"),
  h4: heading("h4"),
  h5: heading("h5"),
  h6: heading("h6"),
};
const plugins = [remarkGfm, padAddresses];
const padPlugins = [...plugins, loopMentions];
const yourPlugins = [...padPlugins, slashCommands];
const pluginsFor = (yours?: boolean, sections?: PadSection[]) => {
  if (yours) {
    return yourPlugins;
  }
  return sections ? padPlugins : plugins;
};
const urlTransform = (url: string) =>
  url.startsWith("zero://") ? zeroHref(url) : defaultUrlTransform(url);

// Runs of an answer's words fading in as it's read out (Readout's runs): where each starts in the text this draws
// (`from` its first character's place in the whole answer) and how far it has faded in. Before the first, all shown.
export interface Fade {
  from: number;
  runs: { at: number; alpha: number }[];
}
const BLANK = /^\s*$/u;
// Each word's run as a span at that run's opacity: by where its text node starts in the source (a code's words, which
// carry no place of their own, found after their element's).
// ponytail: a word with an escape or an entity in it is placed a character or two early.
const fading = (fade: Fade, source: string) => () => (tree: Hast) => {
  const opacity = (i: number) =>
    fade.runs.findLast((r) => r.at <= i)?.alpha ?? 1;
  const split = (node: Hast, start: number): Hast[] => {
    const value = node.value ?? "";
    const out: Hast[] = [];
    let cut = 0;
    const put = (end: number) => {
      if (end <= cut) {
        return;
      }
      const alpha = opacity(fade.from + start + cut);
      const text = { type: "text", value: value.slice(cut, end) };
      out.push(
        alpha < 1
          ? {
              type: "element",
              tagName: "span",
              properties: { style: `opacity:${alpha.toFixed(3)}` },
              children: [text],
            }
          : text
      );
      cut = end;
    };
    for (const run of fade.runs) {
      put(Math.min(value.length, run.at - fade.from - start));
    }
    put(value.length);
    return out;
  };
  const walk = (node: Hast, inherited: number) => {
    const at = node.position?.start.offset ?? inherited;
    node.children = node.children?.flatMap((child) => {
      if (child.type !== "text") {
        walk(child, at);
        return [child];
      }
      if (BLANK.test(child.value ?? "")) {
        return [child];
      }
      const found = source.indexOf(child.value ?? "", at);
      return split(child, child.position?.start.offset ?? Math.max(at, found));
    });
  };
  walk(tree, 0);
};

// The ids in its words linked as Linked links them (lib/refs): never in code or in a link.
const NOT_IN = new Set(["a", "code", "pre"]);
const refNode = (p: Piece): Hast =>
  typeof p === "string"
    ? { type: "text", value: p }
    : {
        type: "element",
        tagName: "a",
        properties: { href: p.url, dataRef: true },
        children: [{ type: "text", value: p.text }],
      };
const refLinks = (known: Known) => () => {
  const walk = (node: Hast) => {
    node.children = node.children?.flatMap((child) => {
      if (child.type === "element" && !NOT_IN.has(child.tagName ?? "")) {
        walk(child);
      }
      if (child.type !== "text" || !child.value) {
        return [child];
      }
      return refs(child.value, known).map(refNode);
    });
  };
  return walk;
};

// Markdown as the page shows it everywhere: GitHub's flavour. With a pad's `sections`, its headings carry their anchors.
// Memoized: a conversation draws many, and a reply streaming in parses only its own again.
// `fade`: its words fading in as they're read out.
// `yours`: the user's own message, its loops and slash commands as tokens.
export const Prose = memo(function ProseText({
  text,
  sections,
  fold,
  fade,
  yours,
}: {
  text: string;
  sections?: PadSection[];
  fold?: string;
  fade?: Fade;
  yours?: boolean;
}) {
  const anchors = useMemo(
    () =>
      sections
        ? { slugs: new Map(sections.map((s) => [s.line, s.slug])), fold }
        : null,
    [sections, fold]
  );
  // A message's math in forms markdown keeps (lib/math.ts); a pad's lines stay where its sections count them.
  // ponytail: a reply read out with math fades a few characters off where TeX was rewritten.
  const source = useMemo(
    () => (sections ? text : withMath(text)),
    [text, sections]
  );
  const known = useKnown();
  // After the fade, which places its runs by the text nodes as Markdown made them.
  const rehype = useMemo(
    () => [...(fade ? [fading(fade, source)] : []), refLinks(known)],
    [fade, source, known]
  );
  return (
    <Anchors.Provider value={anchors}>
      <Markdown
        components={components}
        rehypePlugins={rehype}
        remarkPlugins={pluginsFor(yours, sections)}
        urlTransform={urlTransform}
      >
        {source}
      </Markdown>
    </Anchors.Provider>
  );
});
