import {
  type ComponentProps,
  createContext,
  type ElementType,
  type HTMLAttributes,
  memo,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";
import Markdown, { type Components, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  loopMentions,
  type PadSection,
  padAddresses,
  padHref,
} from "../lib/pads";
import { useZero, zero } from "../lib/zero";
import { Anchor } from "./ui/anchor";
import { Icon } from "./ui/icon";
import { TOKEN } from "../lib/token-links";

type Hast = {
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: Hast[];
  position?: { start: { line: number } };
};
type Node = { node?: Hast };

// Where a link opens is Anchor's to say (lib/links): a pad or a page of Zero's here, another site in a new tab.
// An attachment's token in a sent message ("[Image #2]", linked by `tokened`): a pill, as the composer showed it.
function ProseLink({ node: _, ...rest }: ComponentProps<"a"> & Node) {
  if (!rest.href?.startsWith(TOKEN)) {
    return <Anchor {...rest} />;
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-md bg-ink/10 px-1.5 align-baseline text-[0.9em] leading-[1.45] font-medium whitespace-nowrap">
      <Icon
        name={
          rest.href.endsWith("v")
            ? "media-play"
            : rest.href.endsWith("f")
              ? "file-content"
              : "image"
        }
        className="size-[1em]"
      />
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
        id={line ? anchors?.slugs.get(line) : undefined}
        dir="auto"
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
      dir="auto"
      className={
        pad && ticked(node) ? `${className ?? ""} text-faint` : className
      }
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
    return <input type={type} checked={checked} {...rest} />;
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
  const look = `task-box relative mr-2 inline-block rounded-[5px] inset-ring ${checked ? "bg-ink text-on-knob inset-ring-ink" : "inset-ring-stroke"}`;
  const mark = checked && (
    <Icon name="check" className="absolute inset-0 m-auto size-3" />
  );
  if (!tick) {
    return (
      <span
        role="checkbox"
        aria-checked={checked}
        aria-readonly
        className={look}
      >
        {mark}
      </span>
    );
  }
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      onClick={tick}
      className={`${look} cursor-pointer`}
    >
      {mark}
    </button>
  );
}
// A picture by its path on Zero's machine (an image pasted into a pad, kept in its .assets folder): drawn through zerod,
// as the browser can't read the path; one with an address as it is. Its room kept until it comes.
// ponytail: from this machine's zerod; another Mac's answer naming a path of its own shows the placeholder.
// A line of Zero's own (a notice, an ask's words), which may name a page as Markdown does: [its words](https://…).
// The words alone are drawn, as a link; the address, however long, is never on the page. Any other long word breaks.
export function Linked({ text }: { text: string }) {
  return text.split(/(\[[^\]\n]+\]\(https?:\/\/[^)\s]+\))/).map((piece, i) => {
    const [, words, href] = (i % 2 && piece.match(/^\[(.+)\]\((.+)\)$/)) || [];
    return href ? (
      // biome-ignore lint/suspicious/noArrayIndexKey: the pieces of one text, in its order.
      <Anchor
        key={i}
        href={href}
        className="font-medium text-ink underline decoration-muted decoration-dashed underline-offset-[3px] transition-colors duration-150 hover:decoration-ink"
      >
        {words}
      </Anchor>
    ) : (
      piece
    );
  });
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
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (path && !shown) {
      zero.image(path, PICTURE_SIDE).then(setShown, () => setFailed(true));
    }
  }, [path]);
  // Each on a line of its own, one after another set apart as paragraphs are.
  const place = "[[data-picture]+&]:mt-[0.75em]";
  if (shown) {
    return (
      <img
        data-picture
        src={shown}
        alt={alt ?? ""}
        {...rest}
        className={`${place} block h-auto max-w-full rounded-lg border border-stroke`}
      />
    );
  }
  return (
    <span
      data-picture
      role="img"
      aria-label={failed ? "Zero can't show this image" : alt || "Image"}
      className={`${place} flex aspect-video w-full max-w-[480px] flex-col items-center justify-center gap-2 rounded-lg border border-stroke bg-selected text-[13px] text-muted`}
    >
      {failed && (
        <>
          <Icon name="image" className="size-[18px]" />
          Zero can't show this image
        </>
      )}
    </span>
  );
}
// Each block runs the way its first strong letter does: a line in Arabic or Hebrew is set right to left, as the Mac's.
const auto = (Tag: ElementType) =>
  function Auto({ node: _, ...rest }: HTMLAttributes<HTMLElement> & Node) {
    return <Tag dir="auto" {...rest} />;
  };
// A pad's @name (loopMentions): a token when a loop has that name, as the Mac's (its ink, medium weight, no fill).
function Mention({
  node: _,
  ...rest
}: ComponentProps<"span"> & Node & { "data-loop"?: string }) {
  const name = rest["data-loop"];
  const known = useZero(
    (s) => !!name && !!s.loops?.some((l) => l.name === name)
  );
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (name && ready && !zero.state.loops) {
      zero.loopsList().catch(() => {});
    }
  }, [name, ready]);
  return (
    <span
      {...rest}
      className={known ? "font-medium text-token" : rest.className}
    />
  );
}
// A pad's code block: its language at the panel's top right, as the Mac's.
function Block({ node, children, ...rest }: ComponentProps<"pre"> & Node) {
  const pad = useContext(Anchors);
  const language = String(
    (node?.children?.[0]?.properties?.className as string[] | undefined)?.find(
      (c) => c.startsWith("language-")
    ) ?? ""
  ).slice(9);
  return (
    <pre {...rest} className={pad && language ? "relative" : undefined}>
      {pad && language && (
        <span className="absolute top-2 right-3 font-sans text-xs text-faint select-none">
          {language}
        </span>
      )}
      {children}
    </pre>
  );
}
const components: Components = {
  p: auto("p"),
  blockquote: auto("blockquote"),
  td: auto("td"),
  th: auto("th"),
  span: Mention,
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
const urlTransform = (url: string) =>
  url.startsWith("zero://pad/") ? padHref(url) : defaultUrlTransform(url);

// Markdown as the page shows it everywhere: GitHub's flavour. With a pad's `sections`, its headings carry their anchors.
// Memoized: a conversation draws many, and a reply streaming in parses only its own again.
export const Prose = memo(function Prose({
  text,
  sections,
  fold,
}: {
  text: string;
  sections?: PadSection[];
  fold?: string;
}) {
  const anchors = useMemo(
    () =>
      sections
        ? { slugs: new Map(sections.map((s) => [s.line, s.slug])), fold }
        : null,
    [sections, fold]
  );
  return (
    <Anchors.Provider value={anchors}>
      <Markdown
        remarkPlugins={sections ? padPlugins : plugins}
        urlTransform={urlTransform}
        components={components}
      >
        {text}
      </Markdown>
    </Anchors.Provider>
  );
});
