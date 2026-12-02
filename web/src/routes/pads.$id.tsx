import { ContextMenu } from "@base-ui/react/context-menu";
import { createFileRoute, useNavigate, useRouterState } from "@tanstack/react-router";
import { type KeyboardEvent, type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";

import { copy, readAhead, takeWriteNext } from "../components/Pads";
import { PhoneBar } from "../components/PhoneBar";
import { Prose } from "../components/Prose";

import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSub, DropdownMenuSubTrigger, DropdownMenuTrigger } from "../components/ui/dropdown-menu";
import { Icon, type IconName } from "../components/ui/icon";
import { Skeleton } from "../components/ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "../components/ui/tooltip";
import { block, codeBlock, type Edit, link, newline, prefix, type Selection, shortcut, wrap } from "../lib/format";
import { type Pad, type PadSection, tickAt } from "../lib/pads";
import { stamp } from "../lib/timeline";
import { useZero, zero } from "../lib/zero";
import { button, primary } from "../components/ui/look";

export const Route = createFileRoute("/pads/$id")({ component: PadPage });

// A page of its own per pad: nothing of the last one's (its text, a write late for it) carries over.
function PadPage() {
  const { id } = Route.useParams();
  return <PadView key={id} id={id} />;
}

const sampleText = "A line of a scratchpad, about as long as one is.\n\n## A section\n\nA longer line of a scratchpad's text, which runs on for a while before it ends.\n\n- An item\n- Another item\n";
const sample: Pad = { id: "", title: "A scratchpad's title", folder: "", link: "", updated: 0, workspace: "", content: sampleText, revision: "", sections: [] };
// The first line "# <title>" (and the blank line after it): folded away when read, so left out of the text being
// edited too (the header edits the title), and put back on each write.
const headOf = (text: string, title: string) => {
  const line = text.match(/^# (.*)(\n\n?|$)/);
  return line && line[1].trim() === title.trim() ? line[0] : "";
};

// One pad, read as Markdown, written as Markdown (Edit). A write passes the revision this page last had, one at a time,
// 600 ms after the last keystroke (the Mac's); refused because it changed elsewhere, the page says so and the user
// picks: Keep mine (written over theirs) or Take theirs. A `pads` event reads it again, never over unsaved text.
function PadView({ id }: { id: string }) {
  const status = useZero((s) => s.status);
  const seen = useZero((s) => s.padsSeen);
  const workspace = useZero((s) => s.workspace);
  const hash = useRouterState({ select: (s) => s.location.hash });
  const navigate = useNavigate();
  // Read already as the pointer came over its row: drawn at once, and read again below.
  const [pad, setPad] = useState<Pad | null>(() => readAhead.get(id) ?? null);
  const [missing, setMissing] = useState<string | null>(null);
  const [editing, setEditing] = useState(() => takeWriteNext(id));
  const [text, setText] = useState(() => pad?.content ?? "");
  const [theirs, setTheirs] = useState<Pad | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // What zerod has (its revision and text), what waits to be written, and whether a write is out: kept beside the
  // state, as a write's answer and a timer read them after renders.
  const revision = useRef(pad?.revision ?? "");
  const saved = useRef(pad?.content ?? "");
  const typed = useRef(pad?.content ?? "");
  const ahead = useRef(pad?.revision);
  const writing = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const held = useRef(false);
  held.current = !!theirs;
  // Edit and Done swap in place: the page stays where it was scrolled to.
  const scroller = useRef<HTMLDivElement>(null);
  const scrolled = useRef(0);
  const field = useRef<HTMLTextAreaElement>(null);
  const toggle = () => {
    scrolled.current = scroller.current?.scrollTop ?? 0;
    if (editing) write();
    setEditing(!editing);
  };
  useLayoutEffect(() => {
    if (scroller.current) scroller.current.scrollTop = scrolled.current;
  }, [editing]);
  // A new pad opens in Edit: the field takes the keys once it's there.
  const loaded = !!pad;
  useLayoutEffect(() => {
    if (editing && loaded) field.current?.focus({ preventScroll: true });
  }, [editing, loaded]);

  const took = (got: Pad) => {
    revision.current = got.revision;
    saved.current = got.content;
    typed.current = got.content;
    setText(got.content);
    setPad(got);
  };
  const read = () => zero.pad("read", { pad: id }) as Promise<Pad>;

  // Read ahead once: the next visit reads afresh.
  useEffect(() => () => void readAhead.delete(id), [id]);
  useEffect(() => {
    if (status !== "ready") return;
    readAhead.delete(id);
    read().then(
      // Not over a write since, nor over what's typed on the hover's copy.
      (got) => (revision.current && (revision.current !== ahead.current || typed.current !== saved.current) ? undefined : took(got)),
      (e: Error) => setMissing(e.message),
    );
  }, [status]);

  // Changed elsewhere (a `pads` event, or a file changed outside Zero, read every 30 s while the page is shown, as the
  // Mac's): taken when nothing here is unsaved; else said, and kept.
  const [polled, setPolled] = useState(0);
  useEffect(() => {
    const again = setInterval(() => document.visibilityState === "visible" && setPolled((n) => n + 1), 30_000);
    return () => clearInterval(again);
  }, []);
  useEffect(() => {
    if ((!seen && !polled) || !revision.current || writing.current) return;
    read().then(
      (got) => {
        if (got.revision === revision.current || got.content === typed.current) return void ((revision.current = got.revision), (saved.current = got.content), setPad(got));
        if (typed.current !== saved.current) return setTheirs(got);
        took(got);
      },
      (e: Error) => setMissing(e.message),
    );
  }, [seen, polled]);

  async function write(force = false) {
    clearTimeout(timer.current);
    if (writing.current || (held.current && !force) || typed.current === saved.current) return;
    writing.current = true;
    const content = typed.current;
    let failed = false;
    try {
      const got = (await zero.pad("write", { pad: id, content, ...(force ? {} : { revision: revision.current }) })) as Pad;
      revision.current = got.revision;
      saved.current = content;
      setPad(got);
      setTheirs(null);
      setProblem(null);
    } catch (e) {
      // Refused: a conflict when it is at another revision now; anything else is said, and the text kept.
      failed = true;
      const now = await read().catch(() => null);
      if (now && now.revision !== revision.current && now.content !== content) setTheirs(now);
      else setProblem((e as Error).message);
    } finally {
      writing.current = false;
    }
    // Typed while it was out: written next, with the revision it answered.
    if (!failed && typed.current !== saved.current) write();
  }

  const change = (value: string) => {
    typed.current = value;
    setText(value);
    setProblem(null);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => write(), 600);
  };
  // A task box ticked in the read view: written at once, not after the typing pause.
  const tickLine = (line: number) => {
    const next = tickAt(text, line);
    if (next) (change(next), write());
  };
  const keepMine = () => write(true);
  const takeTheirs = () => theirs && (took(theirs), setTheirs(null));

  // Leaving it (another pad, another page, the tab closed) writes what waits at once.
  useEffect(() => {
    const flush = () => {
      if (typed.current === saved.current || held.current || !revision.current) return;
      clearTimeout(timer.current);
      zero.pad("write", { pad: id, content: typed.current, revision: revision.current }).catch(() => {});
      saved.current = typed.current;
    };
    addEventListener("pagehide", flush);
    return () => (removeEventListener("pagehide", flush), flush());
  }, [id]);

  // Another workspace picked while a pad is open: its list, as the Mac goes back to its Scratchpads.
  const shownIn = useRef(workspace);
  useEffect(() => {
    if (shownIn.current !== workspace) navigate({ to: "/pads" });
  }, [workspace, navigate]);

  // A section's link: its heading at the top once the text is drawn, flashed, as the Mac's; in Edit, its line selected.
  // Once per link (not again on Done or a write).
  const jumped = useRef("");
  useEffect(() => {
    const el = field.current;
    if (!hash || !pad || jumped.current === hash || (editing && !el)) return;
    jumped.current = hash;
    const slug = decodeURIComponent(hash);
    if (!el) {
      const heading = document.getElementById(slug);
      heading?.scrollIntoView({ block: "start" });
      heading?.animate({ backgroundColor: ["var(--selected)", "transparent"] }, { duration: 1200, easing: "ease-out" });
      return;
    }
    const line = pad.sections.find((s) => s.slug === slug)?.line;
    const lines = text.split("\n");
    if (!line || line > lines.length) return;
    // In the field's own text, which leaves the folded title out.
    const from = lines.slice(0, line - 1).join("\n").length + (line > 1 ? 1 : 0) - (text.length - el.value.length);
    if (from < 0) return;
    el.focus({ preventScroll: true });
    el.setSelectionRange(from, from + lines[line - 1].length);
    const view = scroller.current;
    if (view) view.scrollTop += el.getBoundingClientRect().top + heightTo(el, from) - view.getBoundingClientRect().top - 24;
  }, [hash, pad?.revision, editing]);

  if (missing && !pad)
    return (
      <div className="flex h-full flex-col">
        <PhoneBar title="Scratchpad" back={{ to: "/pads", label: "Scratchpads" }} />
        <p className="flex flex-1 items-center justify-center text-[15px] text-muted">No such scratchpad</p>
      </div>
    );
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title={pad ? pad.title || "Untitled" : "Scratchpad"} back={{ to: "/pads", label: "Scratchpads" }} />
      <div ref={scroller} className="relative min-h-0 flex-1 overflow-y-auto">
        <Skeleton data={pad} sample={sample} label="Loading the scratchpad">
          {(p) => (
            <article className="mx-auto flex max-w-[760px] flex-col gap-4 px-4 pt-5 pb-40 md:px-6 md:pt-9">
              <header className="flex flex-col gap-1.5">
                <div className="flex items-start gap-3">
                  <Title pad={p} renamed={setPad} fail={setProblem} />
                  <div className="flex shrink-0 items-center gap-1 pt-0.5">
                    <button type="button" onClick={toggle} className={`min-w-16 ${editing ? primary : button}`}>
                      {editing ? "Done" : "Edit"}
                    </button>
                    <Links pad={p} />
                  </div>
                </div>
                {/* The folder gives way, never the time. */}
                <p className="flex h-[22px] min-w-0 text-[13px] whitespace-pre text-muted">
                  {p.folder && <span className="truncate">{p.folder}</span>}
                  <span className="shrink-0">{p.folder ? " · " : ""}Edited {stamp(p.updated * 1000)}</span>
                </p>
              </header>
              {problem && (
                <p role="alert" className="text-sm text-red">
                  {problem}
                </p>
              )}
              {/* In the skeleton, its room only: hidden, it'd still be drawn as bones. */}
              {pad ? <Toolbar field={field} shown={editing} /> : <div className="-my-2 h-11 md:h-9" />}
              {editing ? (
                <Editor text={text} title={p.title} field={field} change={change} write={() => write()} fail={setProblem} />
              ) : // Only its "# Title" line, folded away: the prompt, as for an empty one.
              (pad ? text : p.content).slice(headOf(pad ? text : p.content, p.title).length).trim() ? (
                <TextMenu pad={p}>
                  <Prose text={pad ? text : p.content} sections={p.sections} fold={p.title} tick={pad ? tickLine : undefined} />
                </TextMenu>
              ) : (
                <button type="button" onClick={toggle} className="h-24 rounded-xl text-left text-[15px] text-faint">
                  Write in Markdown…
                </button>
              )}
            </article>
          )}
        </Skeleton>
        {theirs && (
          <div role="alert" title={problem ?? undefined} className="sticky bottom-4 mx-auto flex w-[min(760px,calc(100%-2rem))] items-center gap-3 rounded-xl border border-stroke bg-raised px-4 py-3 shadow-float">
            <span className="min-w-0 flex-1 text-sm">Changed elsewhere while you were typing.</span>
            <button type="button" onClick={keepMine} className={button}>
              Keep mine
            </button>
            <button type="button" onClick={takeTheirs} className={primary}>
              Take theirs
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

// The Markdown, borderless where the rendered text was (its first line where the text's first line was); the caret
// says it's being written in.
function Editor({ text, title, field, change, write, fail }: { text: string; title: string; field: RefObject<HTMLTextAreaElement | null>; change: (value: string) => void; write: () => void; fail: (said: string) => void }) {
  const head = headOf(text, title);
  return (
    <textarea
      ref={field}
      aria-label="Markdown"
      value={text.slice(head.length)}
      onChange={(e) => change(head && !head.endsWith("\n") && e.target.value ? `${head}\n\n${e.target.value}` : head + e.target.value)}
      onBlur={write}
      onKeyDown={(e) => {
        const el = e.currentTarget;
        const at = { text: el.value, start: el.selectionStart, end: el.selectionEnd };
        const plainReturn = e.key === "Enter" && !e.nativeEvent.isComposing && !(e.metaKey || e.ctrlKey || e.altKey || e.shiftKey);
        const edit = plainReturn ? newline(at) : shortcut(e, mac)?.(at);
        if (!edit) return;
        e.preventDefault();
        // Not the sidebar's ⌘B.
        e.stopPropagation();
        apply(el, edit);
      }}
      // A pasted image (a screenshot; not one that came with words): kept on Zero's machine, linked at the caret.
      onPaste={(e) => {
        const image = [...e.clipboardData.files].find((f) => f.type.startsWith("image/"));
        if (!image || e.clipboardData.getData("text/plain")) return;
        e.preventDefault();
        const el = e.currentTarget;
        zero.upload(image).then(
          (path) => {
            if (!el.isConnected) return;
            const insert = `![](${/\s/.test(path) ? `<${path}>` : path})`;
            el.focus();
            const at = el.selectionStart + insert.length;
            apply(el, { from: el.selectionStart, to: el.selectionEnd, insert, select: [at, at] });
          },
          (e: Error) => fail(`Zero couldn't keep the image: ${e.message}`),
        );
      }}
      placeholder="Write in Markdown…"
      spellCheck
      className="field-sizing-content min-h-[50vh] w-full resize-none bg-transparent p-0 font-mono text-base leading-relaxed outline-none placeholder:text-faint md:text-[13px]"
    />
  );
}

// How far down a textarea its text reaches before `at`: the same text, styled the same, measured off the page.
function heightTo(field: HTMLTextAreaElement, at: number) {
  const style = getComputedStyle(field);
  const copy = document.createElement("div");
  for (const key of ["font", "letterSpacing", "lineHeight", "padding", "tabSize", "width", "boxSizing", "overflowWrap", "wordBreak"] as const) copy.style[key] = style[key];
  Object.assign(copy.style, { position: "absolute", visibility: "hidden", whiteSpace: "pre-wrap", top: "0", left: "-9999px" });
  // The line itself starts there: what's before it, not its own height.
  copy.textContent = field.value.slice(0, at).replace(/[^\n]*$/, "");
  document.body.append(copy);
  const height = copy.textContent ? copy.offsetHeight : 0;
  copy.remove();
  return height;
}

const mac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent);

// An edit made as typing is (insertText), so ⌘Z takes it back and the field's onChange sees it.
function apply(field: HTMLTextAreaElement, edit: Edit) {
  field.setSelectionRange(edit.from, edit.to);
  if (edit.insert || edit.from !== edit.to) document.execCommand(edit.insert ? "insertText" : "delete", false, edit.insert);
  field.setSelectionRange(...edit.select);
}

// The formatting bar (the Mac's PadToolbar): each button does what its shortcut does. Laid out in both views, shown
// while writing, so the text doesn't move as it comes and goes; a button keeps the field's focus and selection.
const tools: ({ icon: IconName; name: string; keys?: string; edit: (s: Selection) => Edit } | null)[] = [
  { icon: "text-bold", name: "Bold", keys: "⌘B", edit: (s) => wrap("**", s) },
  { icon: "text-italic", name: "Italic", keys: "⌘I", edit: (s) => wrap("_", s) },
  { icon: "text-strikethrough", name: "Strikethrough", keys: "⇧⌘X", edit: (s) => wrap("~~", s) },
  { icon: "code", name: "Code", keys: "⌘E", edit: (s) => wrap("`", s) },
  { icon: "link", name: "Link", keys: "⌘K", edit: link },
  null,
  { icon: "heading-1", name: "Heading 1", keys: "⌥⌘1", edit: (s) => prefix(() => "# ", s) },
  { icon: "heading-2", name: "Heading 2", keys: "⌥⌘2", edit: (s) => prefix(() => "## ", s) },
  { icon: "heading-3", name: "Heading 3", keys: "⌥⌘3", edit: (s) => prefix(() => "### ", s) },
  null,
  { icon: "unordered-list", name: "Bulleted list", keys: "⇧⌘8", edit: (s) => prefix(() => "- ", s) },
  { icon: "ordered-list", name: "Numbered list", keys: "⇧⌘7", edit: (s) => prefix((i) => `${i + 1}. `, s) },
  { icon: "checkbox-checked", name: "Checklist", keys: "⇧⌘9", edit: (s) => prefix(() => "- [ ] ", s) },
  { icon: "quote", name: "Quote", edit: (s) => prefix(() => "> ", s) },
  null,
  { icon: "square-code", name: "Code block", edit: codeBlock },
  { icon: "table", name: "Table", edit: (s) => block("| Column | Column |\n|---|---|\n|  |  |", s) },
  { icon: "minus", name: "Divider", edit: (s) => block("---", s) },
];
// ⌘ on a Mac, Ctrl elsewhere, as the shortcuts take them.
const keysFor = (keys: string) => (mac ? keys : `Ctrl+${keys.replace("⇧", "Shift+").replace("⌥", "Alt+").replace("⌘", "")}`);

function Toolbar({ field, shown }: { field: RefObject<HTMLTextAreaElement | null>; shown: boolean }) {
  const act = (edit: (s: Selection) => Edit) => {
    const el = field.current;
    if (!el) return;
    el.focus();
    apply(el, edit({ text: el.value, start: el.selectionStart, end: el.selectionEnd }));
  };
  return (
    // Held at the top while the text scrolls under it, as the Mac's sits over its own scroll view.
    <div role="toolbar" aria-label="Formatting" className={`sticky top-0 z-10 -my-2 -ml-[9px] flex items-center gap-0.5 overflow-x-auto bg-page py-1 transition-opacity duration-150 ease-out ${shown ? "" : "invisible opacity-0"}`}>
      {tools.map((tool, i) =>
        tool ? (
          <Tooltip key={tool.name}>
            <TooltipTrigger
              render={
                <button
                  type="button"
                  aria-label={tool.name}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => act(tool.edit)}
                  className="flex size-9 shrink-0 items-center justify-center rounded-[7px] text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-7"
                />
              }
            >
              <Icon name={tool.icon} className="size-[15px]" />
            </TooltipTrigger>
            <TooltipContent>
              {tool.name}
              {tool.keys && <span className="ml-1.5 text-faint">{keysFor(tool.keys)}</span>}
            </TooltipContent>
          </Tooltip>
        ) : (
          // biome-ignore lint/suspicious/noArrayIndexKey: the dividers never move
          <span key={i} aria-hidden className="mx-[5px] h-4 w-px shrink-0 bg-stroke" />
        ),
      )}
    </div>
  );
}

// The title, renamed in place: a click makes it a field, Return or leaving it renames; blank or unchanged, it stays.
function Title({ pad, renamed, fail }: { pad: Pad; renamed: (pad: Pad) => void; fail: (said: string) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const done = () => {
    const title = draft?.replace(/\s+/g, " ").trim();
    setDraft(null);
    if (!title || title === pad.title) return;
    // Shown at once, here and in the list (zero.guess); refused, the title it had, and why.
    renamed({ ...pad, title });
    (zero.pad("rename", { pad: pad.id, title }) as Promise<Pad>).then(
      (got) => renamed({ ...pad, title: got.title }),
      (e: Error) => (renamed(pad), fail(e.message)),
    );
  };
  const key = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter") (e.preventDefault(), done());
    if (e.key === "Escape") setDraft(null);
  };
  if (draft !== null)
    return (
      // As tall as the title it stands in for (up to two lines), so a click doesn't move the page; a newline is a space.
      <textarea
        data-1p-ignore
        aria-label="Title"
        value={draft}
        placeholder="Untitled"
        rows={1}
        onChange={(e) => setDraft(e.target.value.replace(/\n/g, " "))}
        onBlur={done}
        onKeyDown={key}
        autoFocus
        className="field-sizing-content max-h-[2lh] min-w-0 flex-1 resize-none bg-transparent text-[28px] leading-tight font-semibold outline-none placeholder:text-faint"
      />
    );
  return (
    <h1 className="line-clamp-2 min-w-0 flex-1 cursor-text text-[28px] leading-tight font-semibold" onClick={() => setDraft(pad.title)}>
      {pad.title || <span className="text-faint">Untitled</span>}
    </h1>
  );
}

// A right-click in the text (the Mac's, in its editor): a link to the section the click is in, and to the pad, as
// Markdown. With words selected or on a link, the page's own menu (its Copy, Copy link); on a phone, a long press selects.
// ponytail: the read view only; Edit has the page's field menu (Shift+right-click: the browser's, for spelling).
const coarse = typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;
function TextMenu({ pad, children }: { pad: Pad; children: ReactNode }) {
  const [section, setSection] = useState<PadSection>();
  const link = `zero://pad/${pad.id}`;
  if (coarse) return <div className="prose-zero pad-text text-[15px]">{children}</div>;
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger
        className="prose-zero pad-text text-[15px]"
        onContextMenu={(e) => {
          const target = e.target as Element;
          if (String(getSelection()).trim() || target.closest("a")) return e.preventBaseUIHandler();
          const heads = [...e.currentTarget.querySelectorAll("h1[id], h2[id], h3[id], h4[id], h5[id], h6[id]")];
          const above = heads.filter((h) => h.contains(target) || h.compareDocumentPosition(target) & Node.DOCUMENT_POSITION_FOLLOWING).at(-1);
          setSection(pad.sections.find((s) => s.slug === above?.id));
        }}
      >
        {children}
      </ContextMenu.Trigger>
      <DropdownMenuContent sideOffset={0}>
        {section && (
          <DropdownMenuItem onClick={() => copy(`[${section.title}](${link}#${section.slug})`)}>
            <Icon name="link" />
            Copy link to “{section.title}”
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onClick={() => copy(`[${pad.title}](${link})`)}>
          <Icon name="link" />
          Copy link to scratchpad
        </DropdownMenuItem>
      </DropdownMenuContent>
    </ContextMenu.Root>
  );
}

// Copy link, and beside it a Markdown link or a section's: the Mac's header.
function Links({ pad }: { pad: Pad }) {
  const link = `zero://pad/${pad.id}`;
  return (
    <>
      <button
        type="button"
        title="Copy this pad's link"
        onClick={() => copy(link)}
        className="flex h-9 items-center gap-1.5 rounded-lg px-2.5 text-sm font-medium text-muted transition-colors duration-150 hover:bg-hover hover:text-ink max-md:hidden md:h-8"
      >
        <Icon name="link" className="size-4" />
        Copy link
      </button>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="More links"
          title="A Markdown link, or a section's"
          className="flex size-9 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink data-popup-open:bg-hover md:size-[26px]"
        >
          <Icon name="chevron-down" className="size-3.5" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onClick={() => copy(link)} className="md:hidden">
            <Icon name="link" />
            Copy link
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copy(`[${pad.title}](${link})`)}>
            <Icon name="copy" />
            Copy Markdown link
          </DropdownMenuItem>
          {pad.sections.length > 0 && (
            <DropdownMenuSub>
              <DropdownMenuSubTrigger>
                <Icon name="link" />
                Link to a section
              </DropdownMenuSubTrigger>
              <DropdownMenuContent side="right" align="start" sideOffset={4}>
                {pad.sections.map((s) => (
                  <DropdownMenuItem key={s.slug} onClick={() => copy(`[${pad.title} › ${s.title}](${link}#${s.slug})`)}>
                    {" ".repeat(3 * Math.max(0, s.level - 1))}
                    {s.title}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenuSub>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
    </>
  );
}
