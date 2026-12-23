import { createFileRoute, Link, useRouterState } from "@tanstack/react-router";
import type { Editor } from "@tiptap/react";
import {
  type ChangeEvent,
  type KeyboardEvent,
  lazy,
  type MouseEvent,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { fades } from "../components/fades";
import { PadMenu, readAhead, takeWriteNext } from "../components/pads";
import { PhoneBar } from "../components/phone-bar";
import { Prose } from "../components/prose";
import { type Crumb, CrumbLink, TopBar } from "../components/top-bar";
import { RowMenu } from "../components/ui/context-menu";
import { DropdownMenuItem } from "../components/ui/dropdown-menu";
import { Icon, type IconName } from "../components/ui/icon";
import { button, primary } from "../components/ui/look";
import { Skeleton } from "../components/ui/skeleton";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../components/ui/tooltip";
import { ListEmpty } from "../components/view";
import { copy } from "../lib/copy";
import type { Pad, PadSection } from "../lib/pads";
import { withKeys } from "../lib/with-keys";
import { stamp } from "../lib/words";
import { errorText, useZero, zero } from "../lib/zero";

const NEWLINES = /\n/gu;
const TITLE_LINE = /^# (?<title>.*)(?<end>\n\n?|$)/u;

// The editor, asked for as this page is: there by the time the pad is read.
const editorFile = () => import("../components/pad-editor");
const PadEditor = lazy(editorFile);
if (typeof window !== "undefined") {
  editorFile();
}

export const Route = createFileRoute("/pads/$id")({ component: PadPage });

// A page of its own per pad: nothing of the last one's (its text, a write late for it) carries over.
function PadPage() {
  const { id } = Route.useParams();
  return <PadView id={id} key={id} />;
}

const sampleText =
  "A line of a scratchpad, about as long as one is.\n\n## A section\n\nA longer line of a scratchpad's text, which runs on for a while before it ends.\n\n- An item\n- Another item\n";
const sample: Pad = {
  id: "",
  title: "A scratchpad's title",
  folder: "",
  link: "",
  updated: 0,
  workspace: "",
  content: sampleText,
  revision: "",
  sections: [],
};
// The first line "# <title>" (and the blank line after it): folded away when read, so left out of the text being
// edited too (the header edits the title), and put back on each write.
const headOf = (text: string, title: string) => {
  const line = text.match(TITLE_LINE);
  return line && line[1].trim() === title.trim() ? line[0] : "";
};

// One pad, written in as it reads (PadEditor), kept as Markdown. A write passes the revision this page last had, one at a time,
// 600 ms after the last keystroke (the Mac's); refused because it changed elsewhere, the page says so and the user
// picks: Keep mine (written over theirs) or Take theirs. A `pads` event reads it again, never over unsaved text.
function PadView({ id }: { id: string }) {
  const status = useZero((s) => s.status);
  const seen = useZero((s) => s.padsSeen);
  const hash = useRouterState({ select: (s) => s.location.hash });
  // Read already as the pointer came over its row: drawn at once, and read again below.
  const [pad, setPad] = useState<Pad | null>(() => readAhead.get(id) ?? null);
  const direct = useRef(!!pad);
  const [missing, setMissing] = useState<string | null>(null);
  // The editor once it is there, whether the caret is in it, and whether the bar asks for a link's address.
  const [editor, setEditor] = useState<Editor | null>(null);
  const [focused, setFocused] = useState(false);
  const [linking, setLinking] = useState(false);
  const [text, setText] = useState(() => pad?.content ?? "");
  const [theirs, setTheirs] = useState<Pad | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // What zerod has (its revision and text), what waits to be written, and whether a write is out: kept beside the
  // state, as a write's answer and a timer read them after renders.
  const revision = useRef(pad?.revision ?? "");
  const saved = useRef(pad?.content ?? "");
  const typed = useRef(pad?.content ?? "");
  const ahead = useRef(pad?.revision);
  const writing = useRef<boolean>(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const held = useRef<boolean>(false);
  held.current = !!theirs;
  const took = useCallback(
    (got: Pad) => {
      revision.current = got.revision;
      saved.current = got.content;
      typed.current = got.content;
      setText(got.content);
      setPad(got);
      // Kept for the next visit: drawn at once then, and read again.
      readAhead.set(id, got);
    },
    [id]
  );
  const read = useCallback(
    () => zero.pad("read", { pad: id }) as Promise<Pad>,
    [id]
  );
  // Moved to the Trash while open (from another device, or by an agent): said on the page with Put back, its text
  // read only. zerod reads no pad in the trash, so nothing typed there could be saved.
  const inTrash = useZero((s) => !!s.padTrash?.some((p) => p.id === id));
  const putBack = useCallback(
    () =>
      (zero.pad("restore", { pad: id }) as Promise<unknown>).then(read).then(
        (got) => {
          took(got);
          setMissing(null);
          return setProblem(null);
        },
        (e: Error) => setProblem(`Zero couldn't put it back: ${e.message}`)
      ),
    [id, read, took]
  );

  // Connected: read, and what waits written. Run as the link comes back, with what this page holds then.
  const connected = useEffectEvent(() => {
    read().then(
      // Not over a write since, nor over what's typed on the hover's copy.
      (got) =>
        revision.current &&
        (revision.current !== ahead.current || typed.current !== saved.current)
          ? undefined
          : took(got),
      // Not there: the trash is read, in case that is where it is (said below, with Put back).
      async (e: Error) => {
        setMissing(e.message);
        try {
          await zero.padsList();
        } catch {
          // The trash unread: the page says the pad is missing all the same.
        }
      }
    );
    // Typed while the link was down: written now it's back, and the line that said it couldn't goes.
    if (revision.current && typed.current !== saved.current) {
      write();
    }
  });
  useEffect(() => {
    if (status === "ready") {
      connected();
    }
  }, [status]);

  // Changed elsewhere (a `pads` event, or a file changed outside Zero, read every 30 s while the page is shown, as the
  // Mac's): taken when nothing here is unsaved; else said, and kept.
  const [polled, setPolled] = useState(0);
  useEffect(() => {
    const again = setInterval(
      () => document.visibilityState === "visible" && setPolled((n) => n + 1),
      30_000
    );
    return () => clearInterval(again);
  }, []);
  const changed = useEffectEvent(() =>
    read().then(
      (got) => {
        if (
          got.revision === revision.current ||
          got.content === typed.current
        ) {
          revision.current = got.revision;
          saved.current = got.content;
          setPad(got);
          return;
        }
        if (typed.current !== saved.current) {
          return setTheirs(got);
        }
        took(got);
      },
      // Gone from where it was while open: the trash is read, in case it went there (said on the page, below).
      async (e: Error) => {
        setMissing(e.message);
        try {
          await zero.padsList();
        } catch {
          // The trash unread: the page says the pad is missing all the same.
        }
      }
    )
  );
  useEffect(() => {
    if ((seen || polled) && revision.current && !writing.current) {
      changed();
    }
  }, [seen, polled]);

  const write = useCallback(
    async function save(force = false) {
      clearTimeout(timer.current);
      if (
        writing.current ||
        (held.current && !force) ||
        typed.current === saved.current
      ) {
        return;
      }
      writing.current = true;
      const content = typed.current;
      let failed = false;
      try {
        const got = (await zero.pad("write", {
          pad: id,
          content,
          ...(force ? {} : { revision: revision.current }),
        })) as Pad;
        revision.current = got.revision;
        saved.current = content;
        setPad(got);
        readAhead.set(id, { ...got, content });
        setTheirs(null);
        setProblem(null);
      } catch (e) {
        // Refused: a conflict when it is at another revision now; anything else is said, and the text kept.
        failed = true;
        const now = await read().catch(() => null);
        if (
          now &&
          now.revision !== revision.current &&
          now.content !== content
        ) {
          setTheirs(now);
        } else {
          setProblem((e as Error).message);
        }
      } finally {
        writing.current = false;
      }
      // Typed while it was out: written next, with the revision it answered.
      if (!failed && typed.current !== saved.current) {
        save();
      }
    },
    [id, read]
  );

  const change = useCallback(
    (value: string) => {
      typed.current = value;
      setText(value);
      setProblem(null);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => write(), 600);
    },
    [write]
  );
  const keepMine = useCallback(() => write(true), [write]);
  const takeTheirs = useCallback(() => {
    if (theirs) {
      took(theirs);
      setTheirs(null);
    }
  }, [theirs, took]);

  // Leaving it (another pad, another page, the tab closed) writes what waits at once.
  useEffect(() => {
    const flush = () => {
      if (
        typed.current === saved.current ||
        held.current ||
        !revision.current
      ) {
        return;
      }
      clearTimeout(timer.current);
      // Refused (changed elsewhere, the link down): the page is gone, so the Rail says the text wasn't saved.
      zero
        .pad("write", {
          pad: id,
          content: typed.current,
          revision: revision.current,
        })
        .catch((e) =>
          zero.fail(
            `Zero couldn't save the scratchpad you left: ${errorText(e)}`
          )
        );
      saved.current = typed.current;
      // The next visit draws what was just written, not the text before it.
      const kept = readAhead.get(id);
      if (kept) {
        readAhead.set(id, { ...kept, content: typed.current });
      }
    };
    addEventListener("pagehide", flush);
    return () => {
      removeEventListener("pagehide", flush);
      return flush();
    };
  }, [id]);

  // A section's link: its heading at the top once the text is drawn, flashed, as the Mac's. Once per link (not again
  // on a write).
  const jumped = useRef("");
  const drawn = !!pad;
  useEffect(() => {
    if (!(hash && drawn) || jumped.current === hash) {
      return;
    }
    jumped.current = hash;
    const heading = document.querySelector<HTMLElement>(
      `#${CSS.escape(decodeURIComponent(hash))}`
    );
    heading?.scrollIntoView({ block: "start" });
    heading?.animate(
      { backgroundColor: ["var(--selected)", "transparent"] },
      { duration: 1200, easing: "ease-out" }
    );
  }, [hash, drawn]);

  // A new pad opens to be written in.
  const fresh = useRef(takeWriteNext(id));
  // The title's line, folded away: not in the editor's text, put back before what it writes.
  const head = pad ? headOf(text, pad.title) : "";
  const padTitle = pad?.title ?? "";
  const typedIn = useCallback(
    (body: string) => change(headOf(typed.current, padTitle) + body),
    [change, padTitle]
  );
  // A click under the text: the caret at its end, on a line of its own after a table or a code block.
  const writeAtEnd = useCallback(
    () =>
      editor
        ?.chain()
        .command(({ tr, state }) => {
          if (!(state.doc.lastChild?.type.name === "paragraph")) {
            tr.insert(
              state.doc.content.size,
              state.schema.nodes.paragraph.create()
            );
          }
          return true;
        })
        .focus("end")
        .run(),
    [editor]
  );
  const startLinking = useCallback(() => setLinking(true), []);
  const read0 = pad && (
    <Prose fold={pad.title} sections={pad.sections} text={text} />
  );

  // Its links, Rename…, the moves and Move to Trash: its row's items, as the list has them.
  const menu = pad && (
    <PadMenu fail={setProblem} pad={pad} sections={pad.sections} />
  );
  const padCrumbs = [
    <CrumbLink key="pads" to="/pads">
      Scratchpads
    </CrumbLink>,
  ];
  if (missing && !pad) {
    return (
      <PadMissing
        crumbs={padCrumbs}
        inTrash={inTrash}
        missing={missing}
        problem={problem}
        putBack={putBack}
      />
    );
  }
  const page = (p: Pad) => (
    <article className="mx-auto flex w-full max-w-[816px] flex-col gap-4 px-4 pt-5 pb-40 md:px-6">
      <header className="flex flex-col gap-2">
        <div className="flex items-start gap-3">
          <Title fail={setProblem} pad={p} renamed={setPad} />
        </div>
        <p className="text-muted flex h-5 min-w-0 items-center gap-1.5 text-sm">
          {p.folder ? (
            <>
              <Link
                className="hover:text-ink flex min-w-0 items-center gap-1.5 transition-colors duration-150"
                search={{ folder: p.folder }}
                to="/pads"
              >
                <Icon className="text-faint size-4 shrink-0" name="folder" />
                <span className="truncate">{p.folder}</span>
              </Link>
              <span aria-hidden className="text-faint">
                ·
              </span>
            </>
          ) : null}
          <span className="shrink-0">Edited {stamp(p.updated * 1000)}</span>
        </p>
      </header>
      {problem ? (
        <p className="text-danger text-sm" role="alert">
          {problem}
        </p>
      ) : null}
      {/* In the skeleton, its room only: hidden, it'd still be drawn as bones. */}
      {pad && inTrash ? (
        <p
          className="bg-hover text-muted flex items-center gap-2 rounded-xl px-3 py-2 text-sm"
          role="status"
        >
          <span className="min-w-0 flex-1">
            This scratchpad is in the Trash.
          </span>
          <button
            className="text-ink shrink-0 font-medium hover:underline"
            onClick={putBack}
            type="button"
          >
            Put back
          </button>
        </p>
      ) : null}
      {pad ? (
        <Toolbar
          editor={editor}
          linking={linking}
          setLinking={setLinking}
          shown={!inTrash && (focused || linking)}
        />
      ) : (
        <div className="-my-2 h-11 md:h-9" />
      )}
      {/* The text: read until the editor is there, then written in, in the same place. */}
      <TextMenu pad={p}>
        {(!editor || inTrash) && (
          <div className="prose-zero pad-text text-[15px] pointer-coarse:text-base">
            {read0 ?? (
              <Prose fold={p.title} sections={p.sections} text={p.content} />
            )}
          </div>
        )}
        {pad && !inTrash && (
          <Suspense>
            <PadEditor
              change={typedIn}
              fail={setProblem}
              focused={setFocused}
              folded={head && pad.title}
              fresh={fresh.current}
              link={startLinking}
              ready={setEditor}
              text={text.slice(head.length)}
            />
          </Suspense>
        )}
      </TextMenu>
      {/* Under the text: a click writes at its end. */}
      {pad && !inTrash && (
        <button
          aria-label="Write at the end"
          className="min-h-24 flex-1 cursor-text"
          onClick={writeAtEnd}
          type="button"
        />
      )}
    </article>
  );
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        actions={menu}
        back={{ to: "/pads", label: "Scratchpads" }}
        title={pad ? pad.title || "Untitled" : "Scratchpad"}
      />
      <TopBar
        crumbs={pad?.folder ? [...padCrumbs, pad.folder] : padCrumbs}
        menu={menu}
        title={pad ? pad.title || "Untitled" : null}
      />
      {/* The text fades out under the top bar and at the foot while more is beyond, never cut at a line. */}
      <div
        className="fades pad-wait relative min-h-0 flex-1 overflow-y-auto"
        ref={fades}
      >
        {/* Read before (the pointer was over its row, or an earlier visit): drawn at once, with no skeleton to fade from. */}
        {direct.current && pad ? (
          page(pad)
        ) : (
          <Skeleton data={pad} label="Loading the scratchpad" sample={sample}>
            {page}
          </Skeleton>
        )}
        {theirs ? (
          <div
            className="border-border bg-elevated shadow-composer sticky bottom-4 mx-auto flex w-[min(768px,calc(100%-2rem))] items-center gap-3 rounded-2xl border px-4 py-3 dark:shadow-none"
            role="alert"
            title={problem ?? undefined}
          >
            <span className="min-w-0 flex-1 text-sm">
              Changed elsewhere while you were typing.
            </span>
            <button className={button} onClick={keepMine} type="button">
              Keep mine
            </button>
            <button className={primary} onClick={takeTheirs} type="button">
              Take theirs
            </button>
          </div>
        ) : null}
      </div>
    </div>
  );
}

const mac =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad/u.test(navigator.userAgent);

// The formatting bar (the Mac's PadToolbar): each button does what its shortcut does. Laid out in both views, shown
// while writing, so the text doesn't move as it comes and goes; a button keeps the field's focus and selection.
interface Tool {
  icon: IconName;
  keys?: string;
  name: string;
  run?: (editor: Editor) => unknown;
}
const tools: (Tool | null)[] = [
  {
    icon: "text-bold",
    name: "Bold",
    keys: "⌘B",
    run: (e) => e.chain().focus().toggleBold().run(),
  },
  {
    icon: "text-italic",
    name: "Italic",
    keys: "⌘I",
    run: (e) => e.chain().focus().toggleItalic().run(),
  },
  {
    icon: "text-strikethrough",
    name: "Strikethrough",
    keys: "⇧⌘X",
    run: (e) => e.chain().focus().toggleStrike().run(),
  },
  {
    icon: "code",
    name: "Code",
    keys: "⌘E",
    run: (e) => e.chain().focus().toggleCode().run(),
  },
  // No `run`: the bar asks for its address.
  { icon: "link", name: "Link", keys: "⌘K" },
  null,
  {
    icon: "heading-1",
    name: "Heading 1",
    keys: "⌥⌘1",
    run: (e) => e.chain().focus().toggleHeading({ level: 1 }).run(),
  },
  {
    icon: "heading-2",
    name: "Heading 2",
    keys: "⌥⌘2",
    run: (e) => e.chain().focus().toggleHeading({ level: 2 }).run(),
  },
  {
    icon: "heading-3",
    name: "Heading 3",
    keys: "⌥⌘3",
    run: (e) => e.chain().focus().toggleHeading({ level: 3 }).run(),
  },
  null,
  {
    icon: "unordered-list",
    name: "Bulleted list",
    keys: "⇧⌘8",
    run: (e) => e.chain().focus().toggleBulletList().run(),
  },
  {
    icon: "ordered-list",
    name: "Numbered list",
    keys: "⇧⌘7",
    run: (e) => e.chain().focus().toggleOrderedList().run(),
  },
  {
    icon: "checkbox-checked",
    name: "Checklist",
    keys: "⇧⌘9",
    run: (e) => e.chain().focus().toggleTaskList().run(),
  },
  {
    icon: "quote",
    name: "Quote",
    keys: "⇧⌘B",
    run: (e) => e.chain().focus().toggleBlockquote().run(),
  },
  null,
  {
    icon: "square-code",
    name: "Code block",
    keys: "⌥⌘C",
    run: (e) => e.chain().focus().toggleCodeBlock().run(),
  },
  {
    icon: "table",
    name: "Table",
    run: (e) =>
      e
        .chain()
        .focus()
        .insertTable({ rows: 2, cols: 2, withHeaderRow: true })
        .run(),
  },
  {
    icon: "minus",
    name: "Divider",
    run: (e) => e.chain().focus().setHorizontalRule().run(),
  },
];
// ⌘ on a Mac, Ctrl elsewhere, as the shortcuts take them.
const keysFor = (keys: string) =>
  mac
    ? keys
    : `Ctrl+${keys.replace("⇧", "Shift+").replace("⌥", "Alt+").replace("⌘", "")}`;

// A tool's press keeps the caret in the text.
function keepCaret(e: MouseEvent) {
  e.preventDefault();
}

function ToolButton({
  tool,
  editor,
  setLinking,
}: {
  tool: Tool;
  editor: Editor | null;
  setLinking: (on: boolean) => void;
}) {
  const use = useCallback(
    () => editor && (tool.run ? tool.run(editor) : setLinking(true)),
    [editor, tool, setLinking]
  );
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            aria-label={tool.name}
            className="text-muted hover:bg-hover hover:text-ink relative flex size-9 shrink-0 items-center justify-center rounded-full transition-colors duration-150 after:absolute after:inset-x-0 after:-inset-y-1 md:size-8 md:after:hidden"
            onClick={use}
            onMouseDown={keepCaret}
            type="button"
          />
        }
      >
        <Icon className="size-[18px]" name={tool.icon} />
      </TooltipTrigger>
      <TooltipContent shortcut={tool.keys ? keysFor(tool.keys) : undefined}>
        {tool.name}
      </TooltipContent>
    </Tooltip>
  );
}

function Toolbar({
  editor,
  shown,
  linking,
  setLinking,
}: {
  editor: Editor | null;
  shown: boolean;
  linking: boolean;
  setLinking: (on: boolean) => void;
}) {
  // The address typed: given to the words selected (or to the link the caret is in); with none selected, written as
  // the link's own words. Empty, the link is taken off.
  const link = useCallback(
    (href: string) => {
      setLinking(false);
      if (!editor) {
        return;
      }
      const chain = editor.chain().focus().extendMarkRange("link");
      if (!href) {
        chain.unsetLink().run();
      } else if (editor.state.selection.empty && !editor.isActive("link")) {
        chain
          .insertContent({
            type: "text",
            text: href,
            marks: [{ type: "link", attrs: { href } }],
          })
          .run();
      } else {
        chain.setLink({ href }).run();
      }
    },
    [editor, setLinking]
  );
  const stopLinking = useCallback(() => setLinking(false), [setLinking]);
  const addressKey = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => {
      if (e.key === "Enter") {
        link(e.currentTarget.value.trim());
      }
      if (e.key === "Escape") {
        setLinking(false);
        editor?.commands.focus();
      }
    },
    [link, setLinking, editor]
  );
  return (
    // Held at the top while the text scrolls under it, as the Mac's sits over its own scroll view; as wide as the
    // widest block under it (a picture bleeds).
    <div
      className={`bg-page sticky top-0 z-10 -my-2 transition-opacity duration-150 ease-out md:-mx-4 md:px-4 ${shown ? "" : "invisible opacity-0"}`}
    >
      {linking ? (
        <input
          aria-label="Link address"
          autoFocus
          className="placeholder:text-faint block h-11 w-full bg-transparent text-[15px] outline-none md:h-9 pointer-coarse:text-base"
          defaultValue={editor?.getAttributes("link").href ?? ""}
          onBlur={stopLinking}
          onKeyDown={addressKey}
          placeholder="Paste a link, then Return"
        />
      ) : (
        <div
          aria-label="Formatting"
          className="-ml-[9px] flex items-center gap-0.5 overflow-x-auto py-1"
          role="toolbar"
        >
          {withKeys(tools, (tool) => tool?.name ?? "divider").map(
            ({ key, item: tool }) =>
              tool ? (
                <ToolButton
                  editor={editor}
                  key={tool.name}
                  setLinking={setLinking}
                  tool={tool}
                />
              ) : (
                <span
                  aria-hidden
                  className="bg-border mx-[5px] h-4 w-px shrink-0"
                  key={key}
                />
              )
          )}
        </div>
      )}
    </div>
  );
}

const padTitle = "text-2xl leading-[30px] font-normal";

// The title, renamed in place: a click makes it a field, Return or leaving it renames; blank or unchanged, it stays.
function Title({
  pad,
  renamed,
  fail,
}: {
  pad: Pad;
  renamed: (pad: Pad) => void;
  fail: (said: string) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const done = useCallback(() => {
    const title = draft?.replace(/\s+/gu, " ").trim();
    setDraft(null);
    if (!title || title === pad.title) {
      return;
    }
    // Shown at once, here and in the list (zero.guess); refused, the title it had, and why.
    renamed({ ...pad, title });
    (zero.pad("rename", { pad: pad.id, title }) as Promise<Pad>).then(
      (got) => renamed({ ...pad, title: got.title }),
      (e: Error) => {
        renamed(pad);
        return fail(e.message);
      }
    );
  }, [draft, pad, renamed, fail]);
  const key = useCallback(
    (e: KeyboardEvent<HTMLTextAreaElement>) => {
      if (e.key === "Enter") {
        e.preventDefault();
        done();
      }
      if (e.key === "Escape") {
        setDraft(null);
      }
    },
    [done]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLTextAreaElement>) =>
      setDraft(e.target.value.replace(NEWLINES, " ")),
    []
  );
  const edit = useCallback(() => setDraft(pad.title), [pad.title]);
  if (draft !== null) {
    return (
      // As tall as the title it stands in for (up to two lines), so a click doesn't move the page; a newline is a space.
      <textarea
        aria-label="Title"
        autoFocus
        className={`${padTitle} placeholder:text-faint field-sizing-content max-h-[2lh] min-w-0 flex-1 resize-none bg-transparent outline-none`}
        data-1p-ignore
        onBlur={done}
        onChange={type}
        onKeyDown={key}
        placeholder="Untitled"
        rows={1}
        value={draft}
      />
    );
  }
  return (
    <h1 className={`${padTitle} min-w-0 flex-1`}>
      <button
        className="line-clamp-2 cursor-text text-left"
        onClick={edit}
        type="button"
      >
        {pad.title || <span className="text-faint">Untitled</span>}
      </button>
    </h1>
  );
}

// A right-click in the text (the Mac's, in its editor): a link to the section the click is in, and to the pad, as
// Markdown, under what the click is on (selected words, a link, an image); on a phone, a long press selects.
function TextMenu({ pad, children }: { pad: Pad; children: ReactNode }) {
  const [section, setSection] = useState<PadSection | undefined>(undefined);
  const link = `zero://pad/${pad.id}`;
  const copySection = useCallback(
    () => section && copy(`[${section.title}](${link}#${section.slug})`),
    [section, link]
  );
  const copyPad = useCallback(
    () => copy(`[${pad.title}](${link})`),
    [pad.title, link]
  );
  const { sections } = pad;
  const opened = useCallback(
    (target: Element, box: HTMLElement) => {
      const heads = [
        ...box.querySelectorAll(
          "h1[id], h2[id], h3[id], h4[id], h5[id], h6[id]"
        ),
      ];
      const above = heads
        .filter(
          (h) =>
            h.contains(target) ||
            h.compareDocumentPosition(target) ===
              Node.DOCUMENT_POSITION_FOLLOWING
        )
        .at(-1);
      setSection(sections.find((s) => s.slug === above?.id));
    },
    [sections]
  );
  const items = (
    <>
      {section ? (
        <DropdownMenuItem onClick={copySection}>
          <Icon name="link" />
          Copy link to “{section.title}”
        </DropdownMenuItem>
      ) : null}
      <DropdownMenuItem onClick={copyPad}>
        <Icon name="link" />
        Copy link to scratchpad
      </DropdownMenuItem>
    </>
  );
  return (
    <RowMenu items={items} onOpen={opened} text>
      <div>{children}</div>
    </RowMenu>
  );
}

// Not there: in the Trash (with Put back), or why Zero can't open it.
function PadMissing({
  crumbs,
  inTrash,
  missing,
  problem,
  putBack,
}: {
  crumbs: Crumb[];
  inTrash: boolean;
  missing: string;
  problem: string | null;
  putBack: () => void;
}) {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        back={{ to: "/pads", label: "Scratchpads" }}
        title="Scratchpad"
      />
      <TopBar crumbs={crumbs} title="Scratchpad" />
      <div className="px-4 md:pt-16">
        {inTrash ? (
          <ListEmpty
            detail="Put it back to read and edit it again."
            role="status"
            rows={0}
            title="This scratchpad is in the Trash"
          >
            <button className={button} onClick={putBack} type="button">
              Put back
            </button>
          </ListEmpty>
        ) : (
          <ListEmpty
            detail={missing}
            role="alert"
            rows={0}
            title="Zero can't open this scratchpad"
          >
            <Link className={button} to="/pads">
              Scratchpads
            </Link>
          </ListEmpty>
        )}
      </div>
      {problem ? (
        <p className="text-danger px-6 pb-6 text-center text-sm" role="alert">
          {problem}
        </p>
      ) : null}
    </div>
  );
}
