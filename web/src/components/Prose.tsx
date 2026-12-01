import { useNavigate } from "@tanstack/react-router";
import { type ComponentProps, createContext, type ElementType, useContext, useMemo } from "react";
import Markdown, { type Components, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";
import { type PadSection, padHref } from "../lib/pads";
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
const components: Components = {
  a: PadLink,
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
