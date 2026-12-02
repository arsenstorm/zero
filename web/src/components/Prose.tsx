import { useNavigate } from "@tanstack/react-router";
import { type ComponentProps, createContext, type ElementType, useContext, useEffect, useMemo, useState } from "react";
import Markdown, { type Components, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";
import { type PadSection, padHref } from "../lib/pads";
import { zero } from "../lib/zero";
import { Icon } from "./ui/icon";

type Node = { node?: { position?: { start: { line: number } } } };

// A zero://pad link opens the pad here, in the page; any other as a link does.
function PadLink({ node: _, href, ...rest }: ComponentProps<"a"> & Node) {
  const navigate = useNavigate();
  if (!href?.startsWith("/pads/")) return <a href={href} {...rest} />;
  return (
    <a
      href={href}
      {...rest}
      onClick={(e) => {
        if (e.metaKey || e.ctrlKey || e.shiftKey) return;
        e.preventDefault();
        navigate({ href });
      }}
    />
  );
}

// A pad's headings by their line, as zerod read them: a heading takes its section's anchor, so #section reaches it.
// Only the ones zerod counts get one (a setext heading or one in a quote has none), so none drifts.
// A pad's first line "# <its title>" is folded away, as the Mac does: the page's title says it already.
const Anchors = createContext<{ slugs: Map<number, string>; fold?: string } | null>(null);
const heading = (Tag: ElementType) =>
  function Heading({ node, ...rest }: ComponentProps<"h1"> & Node) {
    const anchors = useContext(Anchors);
    const line = node?.position?.start.line;
    if (line === 1 && Tag === "h1" && anchors?.fold && rest.children === anchors.fold) return null;
    return <Tag id={line ? anchors?.slugs.get(line) : undefined} {...rest} />;
  };
// A task list's box: Zero's own, read-only for now, at full contrast (not the browser's greyed disabled one).
function TaskBox({ node: _, type, checked, ...rest }: ComponentProps<"input"> & Node) {
  if (type !== "checkbox") return <input type={type} checked={checked} {...rest} />;
  return (
    <span
      role="checkbox"
      aria-checked={!!checked}
      aria-readonly
      className={`mr-2 inline-flex size-4 items-center justify-center rounded-[5px] border align-[-3px] ${checked ? "border-ink bg-ink text-on-knob" : "border-stroke"}`}
    >
      {checked && <Icon name="check" className="size-3" />}
    </span>
  );
}
// A picture by its path on Zero's machine (an image pasted into a pad, kept in its .assets folder): drawn through zerod,
// as the browser can't read the path; one with an address as it is. Its room kept until it comes.
// ponytail: from this machine's zerod; another Mac's answer naming a path of its own shows the placeholder.
const PICTURE_SIDE = 1600;
function Picture({ node: _, src, alt, ...rest }: ComponentProps<"img"> & Node) {
  const path = typeof src === "string" && src.startsWith("/") ? src : null;
  const [shown, setShown] = useState(() => (path ? (zero.seen.get(`${PICTURE_SIDE} ${path}`) ?? null) : (src ?? null)));
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (path && !shown) zero.image(path, PICTURE_SIDE).then(setShown, () => setFailed(true));
  }, [path]);
  if (shown) return <img src={shown} alt={alt ?? ""} {...rest} className="h-auto max-w-full rounded-lg border border-stroke" />;
  return (
    <span
      role="img"
      aria-label={alt || "Image"}
      title={failed ? "Zero can't show this image" : undefined}
      className="block aspect-video w-full max-w-[480px] rounded-lg border border-stroke bg-selected"
    />
  );
}
const components: Components = {
  a: PadLink,
  img: Picture,
  input: TaskBox,
  h1: heading("h1"),
  h2: heading("h2"),
  h3: heading("h3"),
  h4: heading("h4"),
  h5: heading("h5"),
  h6: heading("h6"),
};
const urlTransform = (url: string) => (url.startsWith("zero://pad/") ? padHref(url) : defaultUrlTransform(url));

// Markdown as the page shows it everywhere: GitHub's flavour. With a pad's `sections`, its headings carry their anchors.
export function Prose({ text, sections, fold }: { text: string; sections?: PadSection[]; fold?: string }) {
  const anchors = useMemo(() => (sections ? { slugs: new Map(sections.map((s) => [s.line, s.slug])), fold } : null), [sections, fold]);
  return (
    <Anchors.Provider value={anchors}>
      <Markdown remarkPlugins={[remarkGfm]} urlTransform={urlTransform} components={components}>
        {text}
      </Markdown>
    </Anchors.Provider>
  );
}
