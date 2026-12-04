// A task's folder beside its conversation (over it on a phone), read-only and live: Changes (the changed files, a
// file's diff) and Files (the folder, a file). Lines selected in either go to the task's composer as a quote.
import {
  type ReactNode,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { usePane } from "../components/pane";
import { Icon } from "../components/ui/icon";
import { Diff, type Shown } from "./Diff";
import { Guarded } from "./Guarded";
import { quote, type Range, type Source, selected as textOf } from "./lines";
import {
  type Base,
  type ChangeRow,
  type Changes,
  type Entry,
  type FileDiff,
  type FileText,
  fileDiff,
  fileUpTo,
  file as readFile,
  folder as readFolder,
  type Status,
  taskChanges,
  useFiles,
} from "./ops";
import { headed } from "./patch";

type Tab = "changes" | "files";
type Open = { tab: Tab; path: string } | null;

// The changes listed: none outside a repo; since the last commit, or since the latest message.
function rowsOf(changes: Changes | null, base: Base): ChangeRow[] {
  if (!changes?.repo) {
    return [];
  }
  return base === "turn" ? (changes.turn?.files ?? []) : changes.files;
}

// The lines a selection runs over, as Send says them.
const linesOf = ({ start, end }: Range) =>
  start === end
    ? `line ${start}`
    : `lines ${Math.min(start, end)}–${Math.max(start, end)}`;

export default function FilesPanel({
  session,
  hidden,
  onQuote,
  onClose,
}: {
  session: string;
  hidden: boolean;
  onQuote: (text: string) => void;
  onClose: () => void;
}) {
  const pane = usePane(onClose, !hidden);
  const [tab, setTab] = useState<Tab>("changes");
  const [open, setOpen] = useState<Open>(null);
  const [split, setSplit] = useState(false);
  const [base, setBase] = useState<Base>("head");
  const [changes, setChanges] = useState<Changes | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // Bumped by the folder's `files` event: the open views read again what they show, in place.
  const [fresh, setFresh] = useState<{ n: number; paths: string[] }>({
    n: 0,
    paths: [],
  });
  const [selection, setSelection] = useState<{
    path: string;
    range: Range;
    source: Source;
  } | null>(null);

  const load = useCallback(
    () =>
      taskChanges(session).then(
        (c) => {
          setChanges(c);
          return setProblem(null);
        },
        (e: Error) => setProblem(e.message)
      ),
    [session]
  );
  useEffect(() => {
    load();
  }, [load]);
  useFiles(session, (paths) => {
    load();
    setFresh((f) => ({ n: f.n + 1, paths }));
  });

  const rows = rowsOf(changes, base);
  const showing = open?.tab === tab ? open.path : null;
  const send = () => {
    if (!selection) {
      return;
    }
    const text = textOf(selection.source, selection.range);
    onQuote(
      quote(
        selection.path,
        selection.range,
        text,
        selection.range.side === "deletions"
      )
    );
    setSelection(null);
    // On a phone the panel covers the composer: out of the way, so the quote is seen where it went.
    if (matchMedia("(max-width: 767px)").matches) {
      onClose();
    }
  };

  // The panel's body: why the folder can't be read, the changes (one file's diff, or their list), or the files.
  let body: ReactNode;
  if (problem) {
    body = (
      <p className="text-muted px-4 py-6 text-sm" role="alert">
        Zero can't read this task's folder: {problem}
      </p>
    );
  } else if (tab !== "changes") {
    body = (
      <>
        {showing ? (
          <Guarded key={showing} path={showing}>
            <FileView
              fresh={fresh}
              path={showing}
              select={(range, source) =>
                setSelection(range ? { path: showing, range, source } : null)
              }
              session={session}
            />
          </Guarded>
        ) : null}
        {/* Kept while a file is open, so going back finds the folders as they were left. */}
        <div hidden={!!showing}>
          <Tree
            fresh={fresh}
            open={(path) => setOpen({ tab: "files", path })}
            session={session}
          />
        </div>
      </>
    );
  } else if (showing) {
    body = (
      <Guarded key={`${base} ${showing}`} path={showing}>
        <ChangeDiff
          base={base}
          fresh={fresh}
          openFile={() => {
            setTab("files");
            return setOpen({ tab: "files", path: showing });
          }}
          path={showing}
          select={(range, source) =>
            setSelection(range ? { path: showing, range, source } : null)
          }
          session={session}
          split={split}
        />
      </Guarded>
    );
  } else {
    body = (
      <ChangeList
        base={base}
        changes={changes}
        open={(path) => setOpen({ tab: "changes", path })}
        rows={rows}
      />
    );
  }
  return (
    <aside
      aria-label="The task's files"
      className="bg-page md:border-line fixed inset-0 z-30 flex flex-col pt-[env(safe-area-inset-top)] md:static md:z-auto md:w-[min(50%,760px)] md:shrink-0 md:border-l md:pt-0"
      hidden={hidden}
      onKeyDown={pane.onKeyDown}
      ref={pane.ref}
    >
      <div className="border-line flex h-12 shrink-0 items-center gap-1 border-b px-2 md:h-[38px]">
        <div className="flex gap-0.5" role="tablist">
          {(["changes", "files"] as const).map((t) => (
            <button
              aria-selected={tab === t}
              className="text-muted hover:bg-hover aria-selected:bg-selected aria-selected:text-ink relative h-8 rounded-lg px-2.5 text-[13px] font-medium after:absolute after:inset-x-0 after:-inset-y-1.5 md:h-7 md:after:hidden"
              key={t}
              onClick={() => setTab(t)}
              role="tab"
              type="button"
            >
              {t === "changes" ? "Changes" : "Files"}
              {t === "changes" && changes?.repo && (
                <span className="text-faint ml-1.5 tabular-nums">
                  {changes.files.length}
                </span>
              )}
            </button>
          ))}
        </div>
        <div className="flex-1" />
        {tab === "changes" && changes?.repo && (
          <button
            className="text-muted hover:bg-hover relative h-8 rounded-lg px-2.5 text-[13px] after:absolute after:inset-x-0 after:-inset-y-1.5 disabled:opacity-50 md:h-7 md:after:hidden"
            disabled={!changes.turn}
            onClick={() => setBase(base === "head" ? "turn" : "head")}
            title={
              changes.turn
                ? "Changes since the last commit, or since the latest message"
                : "Zero kept no snapshot of the latest message"
            }
            type="button"
          >
            {base === "head" ? "Since commit" : "This turn"}
          </button>
        )}
        {tab === "changes" && showing && (
          <button
            aria-pressed={split}
            className="text-muted hover:bg-hover aria-pressed:text-ink relative h-8 rounded-lg px-2.5 text-[13px] after:absolute after:inset-x-0 after:-inset-y-1.5 md:h-7 md:after:hidden"
            onClick={() => setSplit(!split)}
            type="button"
          >
            {split ? "Split" : "Unified"}
          </button>
        )}
        <button
          aria-label="Close the files"
          className="text-muted hover:bg-hover flex size-11 items-center justify-center rounded-lg md:size-7"
          onClick={pane.close}
          type="button"
        >
          <Icon className="size-4" name="xmark" />
        </button>
      </div>

      {showing ? (
        <button
          className="border-line text-muted hover:text-ink flex h-9 shrink-0 items-center gap-1 border-b px-3 text-left text-[13px] pointer-coarse:h-11"
          onClick={() => {
            setOpen(null);
            setSelection(null);
          }}
          type="button"
        >
          <Icon className="size-3.5 rotate-180" name="chevron-right" />
          <span className="truncate">
            {tab === "changes" ? "All changes" : "All files"}
          </span>
        </button>
      ) : null}

      <div className="min-h-0 flex-1 overflow-auto overscroll-contain">
        {body}
      </div>

      {selection ? (
        <div className="border-line flex shrink-0 justify-end border-t p-2 pb-[max(8px,env(safe-area-inset-bottom))]">
          <button
            className="bg-knob text-on-knob relative h-9 rounded-full px-4 text-[13px] font-medium after:absolute after:inset-x-0 after:-inset-y-1 md:after:hidden"
            onClick={send}
            type="button"
          >
            Send {linesOf(selection.range)} to the task
          </button>
        </div>
      ) : null}
    </aside>
  );
}

const marks: Record<Status, [string, string]> = {
  added: ["A", "text-green"],
  modified: ["M", "text-orange"],
  deleted: ["D", "text-red"],
  renamed: ["R", "text-blue"],
  copied: ["C", "text-blue"],
  typechange: ["T", "text-purple"],
};

function Mark({ status }: { status: Status }) {
  const [letter, color] = marks[status] ?? ["?", "text-muted"];
  return (
    <span
      className={`w-3 shrink-0 text-center font-mono text-[12px] font-semibold ${color}`}
      title={status}
    >
      {letter}
    </span>
  );
}

function ChangeList({
  changes,
  rows,
  base,
  open,
}: {
  changes: Changes | null;
  rows: ChangeRow[];
  base: Base;
  open: (path: string) => void;
}) {
  if (!changes) {
    return <div aria-busy="true" className="h-40" />;
  }
  if (!changes.repo) {
    return (
      <p className="text-muted px-4 py-6 text-sm">
        This folder isn't a git repository: open Files to read it.
      </p>
    );
  }
  if (!rows.length) {
    return (
      <p className="text-muted px-4 py-6 text-sm">
        {base === "head"
          ? "No changes since the last commit."
          : "No changes since the latest message."}
      </p>
    );
  }
  return (
    <ul className="py-1">
      {rows.map((row) => {
        const slash = row.path.lastIndexOf("/");
        return (
          <li key={row.path}>
            <button
              className="hover:bg-hover active:bg-hover flex h-9 w-full items-center gap-2.5 px-3 text-left text-[13px] pointer-coarse:h-11"
              onClick={() => open(row.path)}
              type="button"
            >
              <Mark status={row.status} />
              <span
                className="flex min-w-0 flex-1"
                title={row.from ? `${row.from} → ${row.path}` : row.path}
              >
                <span className="text-muted min-w-0 shrink-[0.01] truncate">
                  {slash >= 0 ? row.path.slice(0, slash + 1) : ""}
                </span>
                <span className="truncate">{row.path.slice(slash + 1)}</span>
              </span>
              {row.binary ? (
                <span className="text-faint shrink-0">binary</span>
              ) : (
                <span className="shrink-0 font-mono text-[12px] tabular-nums">
                  <span className="text-green">+{row.insertions}</span>{" "}
                  <span className="text-red">−{row.deletions}</span>
                </span>
              )}
            </button>
          </li>
        );
      })}
      {changes.more ? (
        <li className="text-faint px-3 py-2 text-[13px]">
          Zero lists the first 2000 changed files.
        </li>
      ) : null}
    </ul>
  );
}

interface Fresh {
  n: number;
  paths: string[];
}
const touches = (fresh: Fresh, path: string) =>
  fresh.n > 0 && (!fresh.paths.length || fresh.paths.includes(path));

// What's drawn stays until the new version is here, so a reload never blanks the view or moves its scroll.
function ChangeDiff({
  session,
  path,
  base,
  split,
  fresh,
  select,
  openFile,
}: {
  session: string;
  path: string;
  base: Base;
  split: boolean;
  fresh: Fresh;
  select: (range: Range | null, source: Source) => void;
  openFile: () => void;
}) {
  const [diff, setDiff] = useState<FileDiff | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [range, setRange] = useState<Range | null>(null);
  const seen = useRef(-1);
  useEffect(() => {
    if (seen.current >= 0 && !touches(fresh, path)) {
      return;
    }
    seen.current = fresh.n;
    fileDiff(session, path, base).then(setDiff, (e: Error) =>
      setProblem(e.message)
    );
  }, [session, path, base, fresh]);
  if (problem) {
    return <p className="text-muted px-4 py-6 text-sm">{problem}</p>;
  }
  if (!diff) {
    return <div aria-busy="true" className="h-40" />;
  }
  if (diff.binary) {
    return (
      <p className="text-muted px-4 py-6 text-sm">
        A binary file: Zero shows no diff of it.
      </p>
    );
  }
  if (
    diff.tooLarge ||
    (diff.patch === undefined && diff.newText === undefined)
  ) {
    return (
      <div className="text-muted flex flex-col items-start gap-2 px-4 py-6 text-sm">
        <p>This diff is too large to show here.</p>
        {diff.status !== "deleted" && (
          <button
            className="text-ink font-medium underline decoration-dashed underline-offset-4"
            onClick={openFile}
            type="button"
          >
            Read the file
          </button>
        )}
      </div>
    );
  }
  const patch =
    diff.patch === undefined ? undefined : headed(diff.patch, diff.path);
  const source: Source =
    patch === undefined
      ? { old: diff.oldText ?? "", new: diff.newText ?? "" }
      : { patch };
  const shown: Shown =
    patch === undefined
      ? {
          old: { name: diff.from ?? diff.path, contents: diff.oldText ?? "" },
          new: { name: diff.path, contents: diff.newText ?? "" },
          snippet: false,
        }
      : { patch };
  return (
    <Diff
      onSelect={(r) => {
        setRange(r);
        select(r, source);
      }}
      selected={range}
      shown={shown}
      split={split}
    />
  );
}

function FileView({
  session,
  path,
  fresh,
  select,
}: {
  session: string;
  path: string;
  fresh: Fresh;
  select: (range: Range | null, source: Source) => void;
}) {
  const [text, setText] = useState<FileText | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [range, setRange] = useState<Range | null>(null);
  const seen = useRef(-1);
  // As far as was read already: the text shown when the read starts, not a reason to read again. A file comes in
  // parts of about 64 KB; a reload reads again as far as was read.
  const reread = useEffectEvent((task: string, file: string) =>
    fileUpTo(task, file, text ? (text.more ?? text.size) : 0).then(
      setText,
      (e: Error) => setProblem(e.message)
    )
  );
  useEffect(() => {
    if (seen.current >= 0 && !touches(fresh, path)) {
      return;
    }
    seen.current = fresh.n;
    reread(session, path);
  }, [session, path, fresh]);
  if (problem) {
    return <p className="text-muted px-4 py-6 text-sm">{problem}</p>;
  }
  if (!text) {
    return <div aria-busy="true" className="h-40" />;
  }
  if (text.binary) {
    return (
      <p className="text-muted px-4 py-6 text-sm">
        A binary file, {size(text.size)}.
      </p>
    );
  }
  const contents = text.text ?? "";
  return (
    <>
      <Diff
        onSelect={(r) => {
          setRange(r);
          select(r, { text: contents });
        }}
        selected={range}
        shown={{ file: { name: path, contents } }}
      />
      {text.more !== undefined && (
        <button
          className="text-muted hover:text-ink m-3 text-[13px] font-medium"
          onClick={() =>
            readFile(session, path, text.more).then((next) =>
              setText({ ...next, at: 0, text: contents + (next.text ?? "") })
            )
          }
          type="button"
        >
          Read more ({size(text.size - text.more)} left)
        </button>
      )}
    </>
  );
}

const size = (bytes: number) => {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  return bytes < 1024 * 1024
    ? `${Math.round(bytes / 1024)} KB`
    : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
};

// The folder as a tree: a folder read when it's first opened, and again when the event names a path in it.
function Tree({
  session,
  fresh,
  open,
}: {
  session: string;
  fresh: Fresh;
  open: (path: string) => void;
}) {
  const [ignored, setIgnored] = useState(false);
  const [folders, setFolders] = useState<Record<string, Entry[]>>({});
  const [expanded, setExpanded] = useState<Set<string>>(new Set([""]));
  const [problem, setProblem] = useState<string | null>(null);
  const read = (task: string, all: boolean, path: string) =>
    readFolder(task, path, all).then(
      (f) => setFolders((had) => ({ ...had, [path]: f.entries })),
      (e: Error) => setProblem(e.message)
    );
  // The folders open as it reads: opening one reads it itself, so that's no reason to read them all again.
  const readOpen = useEffectEvent(
    (task: string, all: boolean, only?: (path: string) => boolean) => {
      for (const path of expanded) {
        if (!only || only(path)) {
          read(task, all, path);
        }
      }
    }
  );
  useEffect(() => readOpen(session, ignored), [session, ignored]);
  const seen = useRef(0);
  useEffect(() => {
    if (fresh.n === seen.current) {
      return;
    }
    seen.current = fresh.n;
    readOpen(
      session,
      ignored,
      (path) =>
        !fresh.paths.length ||
        fresh.paths.some((p) => p.startsWith(path ? `${path}/` : ""))
    );
  }, [fresh, session, ignored]);
  const toggle = (path: string) => {
    const next = new Set(expanded);
    if (next.has(path)) {
      next.delete(path);
    } else {
      next.add(path);
      if (!folders[path]) {
        read(session, ignored, path);
      }
    }
    setExpanded(next);
  };
  const rows = (path: string, depth: number): React.ReactNode =>
    (folders[path] ?? []).map((entry) => {
      const full = path ? `${path}/${entry.name}` : entry.name;
      const dir = entry.kind === "dir";
      return (
        <li key={full}>
          <button
            aria-expanded={dir ? expanded.has(full) : undefined}
            className={`hover:bg-hover active:bg-hover flex h-8 w-full items-center gap-1.5 pr-3 text-left text-[13px] pointer-coarse:h-11 ${entry.ignored ? "text-faint" : ""}`}
            onClick={() => (dir ? toggle(full) : open(full))}
            style={{ paddingLeft: 12 + depth * 14 }}
            type="button"
          >
            <Icon
              className={`text-faint size-3.5 shrink-0 ${dir && expanded.has(full) ? "rotate-90" : ""}`}
              name={dir ? "chevron-right" : "code"}
            />
            <span className="min-w-0 flex-1 truncate">{entry.name}</span>
            {entry.status ? <Mark status={entry.status} /> : null}
          </button>
          {dir && expanded.has(full) && <ul>{rows(full, depth + 1)}</ul>}
        </li>
      );
    });
  if (problem) {
    return <p className="text-muted px-4 py-6 text-sm">{problem}</p>;
  }
  if (!folders[""]) {
    return <div aria-busy="true" className="h-40" />;
  }
  return (
    <>
      <ul className="py-1">{rows("", 0)}</ul>
      <label className="text-muted flex items-center gap-2 px-3 py-3 text-[13px]">
        <input
          checked={ignored}
          onChange={(e) => setIgnored(e.target.checked)}
          type="checkbox"
        />
        Show ignored files
      </label>
    </>
  );
}
