// A task's folder beside its conversation (over it on a phone), read-only and live: Changes (the changed files, a
// file's diff) and Files (the folder, a file). Lines selected in either go to the task's composer as a quote.
import { useEffect, useRef, useState } from "react";
import { usePane } from "../components/pane";
import { Icon } from "../components/ui/icon";
import { Guarded } from "./Guarded";
import { Diff, type Shown } from "./Diff";
import { headed } from "./patch";
import { quote, type Range, type Source, selected as textOf } from "./lines";
import {
  type Base,
  type ChangeRow,
  type Changes,
  type Entry,
  type FileDiff,
  type FileText,
  type Status,
  file as readFile,
  fileDiff,
  folder as readFolder,
  taskChanges,
  useFiles,
} from "./ops";

type Tab = "changes" | "files";
type Open = { tab: Tab; path: string } | null;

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

  const load = () =>
    taskChanges(session).then(
      (c) => (setChanges(c), setProblem(null)),
      (e: Error) => setProblem(e.message)
    );
  useEffect(() => void load(), [session]);
  useFiles(session, (paths) => {
    void load();
    setFresh((f) => ({ n: f.n + 1, paths }));
  });

  const rows = changes?.repo
    ? base === "turn"
      ? (changes.turn?.files ?? [])
      : changes.files
    : [];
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

  return (
    <aside
      ref={pane.ref}
      onKeyDown={pane.onKeyDown}
      hidden={hidden}
      aria-label="The task's files"
      className="fixed inset-0 z-30 flex flex-col bg-page pt-[env(safe-area-inset-top)] md:static md:z-auto md:w-[min(50%,760px)] md:shrink-0 md:border-l md:border-line md:pt-0"
    >
      <div className="flex h-12 shrink-0 items-center gap-1 border-b border-line px-2 md:h-[38px]">
        <div role="tablist" className="flex gap-0.5">
          {(["changes", "files"] as const).map((t) => (
            <button
              key={t}
              role="tab"
              aria-selected={tab === t}
              onClick={() => setTab(t)}
              className="relative after:absolute after:-inset-y-1.5 after:inset-x-0 md:after:hidden h-8 rounded-lg px-2.5 text-[13px] font-medium text-muted hover:bg-hover aria-selected:bg-selected aria-selected:text-ink md:h-7"
            >
              {t === "changes" ? "Changes" : "Files"}
              {t === "changes" && changes?.repo && (
                <span className="ml-1.5 tabular-nums text-faint">
                  {changes.files.length}
                </span>
              )}
            </button>
          ))}
        </div>
        <div className="flex-1" />
        {tab === "changes" && changes?.repo && (
          <button
            onClick={() => setBase(base === "head" ? "turn" : "head")}
            disabled={!changes.turn}
            title={
              changes.turn
                ? "Changes since the last commit, or since the latest message"
                : "Zero kept no snapshot of the latest message"
            }
            className="relative after:absolute after:-inset-y-1.5 after:inset-x-0 md:after:hidden h-8 rounded-lg px-2.5 text-[13px] text-muted hover:bg-hover disabled:opacity-50 md:h-7"
          >
            {base === "head" ? "Since commit" : "This turn"}
          </button>
        )}
        {tab === "changes" && showing && (
          <button
            onClick={() => setSplit(!split)}
            aria-pressed={split}
            className="relative after:absolute after:-inset-y-1.5 after:inset-x-0 md:after:hidden h-8 rounded-lg px-2.5 text-[13px] text-muted hover:bg-hover aria-pressed:text-ink md:h-7"
          >
            {split ? "Split" : "Unified"}
          </button>
        )}
        <button
          onClick={pane.close}
          aria-label="Close the files"
          className="flex size-11 items-center justify-center rounded-lg text-muted hover:bg-hover md:size-7"
        >
          <Icon name="xmark" className="size-4" />
        </button>
      </div>

      {showing && (
        <button
          onClick={() => (setOpen(null), setSelection(null))}
          className="flex h-9 shrink-0 items-center gap-1 border-b border-line px-3 pointer-coarse:h-11 text-left text-[13px] text-muted hover:text-ink"
        >
          <Icon name="chevron-right" className="size-3.5 rotate-180" />
          <span className="truncate">
            {tab === "changes" ? "All changes" : "All files"}
          </span>
        </button>
      )}

      <div className="min-h-0 flex-1 overflow-auto overscroll-contain">
        {problem ? (
          <p role="alert" className="px-4 py-6 text-sm text-muted">
            Zero can't read this task's folder: {problem}
          </p>
        ) : tab === "changes" ? (
          showing ? (
            <Guarded key={`${base} ${showing}`} path={showing}>
              <ChangeDiff
                session={session}
                path={showing}
                base={base}
                split={split}
                fresh={fresh}
                select={(range, source) =>
                  setSelection(range ? { path: showing, range, source } : null)
                }
                openFile={() => (
                  setTab("files"), setOpen({ tab: "files", path: showing })
                )}
              />
            </Guarded>
          ) : (
            <ChangeList
              changes={changes}
              rows={rows}
              base={base}
              open={(path) => setOpen({ tab: "changes", path })}
            />
          )
        ) : (
          <>
            {showing && (
              <Guarded key={showing} path={showing}>
                <FileView
                  session={session}
                  path={showing}
                  fresh={fresh}
                  select={(range, source) =>
                    setSelection(
                      range ? { path: showing, range, source } : null
                    )
                  }
                />
              </Guarded>
            )}
            {/* Kept while a file is open, so going back finds the folders as they were left. */}
            <div hidden={!!showing}>
              <Tree
                session={session}
                fresh={fresh}
                open={(path) => setOpen({ tab: "files", path })}
              />
            </div>
          </>
        )}
      </div>

      {selection && (
        <div className="flex shrink-0 justify-end border-t border-line p-2 pb-[max(8px,env(safe-area-inset-bottom))]">
          <button
            onClick={send}
            className="relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-full bg-knob px-4 text-[13px] font-medium text-on-knob"
          >
            Send{" "}
            {selection.range.start === selection.range.end
              ? `line ${selection.range.start}`
              : `lines ${Math.min(selection.range.start, selection.range.end)}–${Math.max(selection.range.start, selection.range.end)}`}{" "}
            to the task
          </button>
        </div>
      )}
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
      title={status}
      className={`w-3 shrink-0 text-center font-mono text-[12px] font-semibold ${color}`}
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
      <p className="px-4 py-6 text-sm text-muted">
        This folder isn't a git repository: open Files to read it.
      </p>
    );
  }
  if (!rows.length) {
    return (
      <p className="px-4 py-6 text-sm text-muted">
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
              onClick={() => open(row.path)}
              className="flex h-9 w-full items-center gap-2.5 px-3 text-left text-[13px] hover:bg-hover active:bg-hover pointer-coarse:h-11"
            >
              <Mark status={row.status} />
              <span
                className="flex min-w-0 flex-1"
                title={row.from ? `${row.from} → ${row.path}` : row.path}
              >
                <span className="min-w-0 shrink-[0.01] truncate text-muted">
                  {slash >= 0 ? row.path.slice(0, slash + 1) : ""}
                </span>
                <span className="truncate">{row.path.slice(slash + 1)}</span>
              </span>
              {row.binary ? (
                <span className="shrink-0 text-faint">binary</span>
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
      {changes.more && (
        <li className="px-3 py-2 text-[13px] text-faint">
          Zero lists the first 2000 changed files.
        </li>
      )}
    </ul>
  );
}

type Fresh = { n: number; paths: string[] };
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
    return <p className="px-4 py-6 text-sm text-muted">{problem}</p>;
  }
  if (!diff) {
    return <div aria-busy="true" className="h-40" />;
  }
  if (diff.binary) {
    return (
      <p className="px-4 py-6 text-sm text-muted">
        A binary file: Zero shows no diff of it.
      </p>
    );
  }
  if (
    diff.tooLarge ||
    (diff.patch === undefined && diff.newText === undefined)
  ) {
    return (
      <div className="flex flex-col items-start gap-2 px-4 py-6 text-sm text-muted">
        <p>This diff is too large to show here.</p>
        {diff.status !== "deleted" && (
          <button
            onClick={openFile}
            className="font-medium text-ink underline decoration-dashed underline-offset-4"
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
    patch !== undefined
      ? { patch }
      : { old: diff.oldText ?? "", new: diff.newText ?? "" };
  const shown: Shown =
    patch !== undefined
      ? { patch }
      : {
          old: { name: diff.from ?? diff.path, contents: diff.oldText ?? "" },
          new: { name: diff.path, contents: diff.newText ?? "" },
          snippet: false,
        };
  return (
    <Diff
      shown={shown}
      split={split}
      selected={range}
      onSelect={(r) => {
        setRange(r);
        select(r, source);
      }}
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
  // A file comes in parts of about 64 KB; a reload reads again as far as was read.
  async function read(upTo = 0) {
    let got = await readFile(session, path);
    while (got.more !== undefined && got.more < upTo) {
      const next = await readFile(session, path, got.more);
      got = { ...next, at: 0, text: (got.text ?? "") + (next.text ?? "") };
    }
    return got;
  }
  useEffect(() => {
    if (seen.current >= 0 && !touches(fresh, path)) {
      return;
    }
    seen.current = fresh.n;
    read(text ? (text.more ?? text.size) : 0).then(setText, (e: Error) =>
      setProblem(e.message)
    );
  }, [session, path, fresh]);
  if (problem) {
    return <p className="px-4 py-6 text-sm text-muted">{problem}</p>;
  }
  if (!text) {
    return <div aria-busy="true" className="h-40" />;
  }
  if (text.binary) {
    return (
      <p className="px-4 py-6 text-sm text-muted">
        A binary file, {size(text.size)}.
      </p>
    );
  }
  const contents = text.text ?? "";
  return (
    <>
      <Diff
        shown={{ file: { name: path, contents } }}
        selected={range}
        onSelect={(r) => {
          setRange(r);
          select(r, { text: contents });
        }}
      />
      {text.more !== undefined && (
        <button
          onClick={() =>
            readFile(session, path, text.more).then((next) =>
              setText({ ...next, at: 0, text: contents + (next.text ?? "") })
            )
          }
          className="m-3 text-[13px] font-medium text-muted hover:text-ink"
        >
          Read more ({size(text.size - text.more)} left)
        </button>
      )}
    </>
  );
}

const size = (bytes: number) =>
  bytes < 1024
    ? `${bytes} B`
    : bytes < 1024 * 1024
      ? `${Math.round(bytes / 1024)} KB`
      : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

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
  const read = (path: string) =>
    readFolder(session, path, ignored).then(
      (f) => setFolders((all) => ({ ...all, [path]: f.entries })),
      (e: Error) => setProblem(e.message)
    );
  useEffect(() => {
    for (const path of expanded) {
      void read(path);
    }
  }, [session, ignored]);
  const seen = useRef(0);
  useEffect(() => {
    if (fresh.n === seen.current) {
      return;
    }
    seen.current = fresh.n;
    for (const path of expanded) {
      if (
        !fresh.paths.length ||
        fresh.paths.some((p) => p.startsWith(path ? `${path}/` : ""))
      ) {
        void read(path);
      }
    }
  }, [fresh]);
  const toggle = (path: string) => {
    const next = new Set(expanded);
    if (next.has(path)) {
      next.delete(path);
    } else {
      next.add(path), folders[path] || void read(path);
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
            onClick={() => (dir ? toggle(full) : open(full))}
            aria-expanded={dir ? expanded.has(full) : undefined}
            className={`flex h-8 w-full items-center gap-1.5 pr-3 text-left text-[13px] hover:bg-hover active:bg-hover pointer-coarse:h-11 ${entry.ignored ? "text-faint" : ""}`}
            style={{ paddingLeft: 12 + depth * 14 }}
          >
            <Icon
              name={dir ? "chevron-right" : "code"}
              className={`size-3.5 shrink-0 text-faint ${dir && expanded.has(full) ? "rotate-90" : ""}`}
            />
            <span className="min-w-0 flex-1 truncate">{entry.name}</span>
            {entry.status && <Mark status={entry.status} />}
          </button>
          {dir && expanded.has(full) && <ul>{rows(full, depth + 1)}</ul>}
        </li>
      );
    });
  if (problem) {
    return <p className="px-4 py-6 text-sm text-muted">{problem}</p>;
  }
  if (!folders[""]) {
    return <div aria-busy="true" className="h-40" />;
  }
  return (
    <>
      <ul className="py-1">{rows("", 0)}</ul>
      <label className="flex items-center gap-2 px-3 py-3 text-[13px] text-muted">
        <input
          type="checkbox"
          checked={ignored}
          onChange={(e) => setIgnored(e.target.checked)}
        />
        Show ignored files
      </label>
    </>
  );
}
