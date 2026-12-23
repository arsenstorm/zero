import {
  type ChangeEvent,
  type KeyboardEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { type Entry, type Folder, folder as listFolder } from "../files/ops";
import { findPads, mentionOf, padLink } from "../lib/add";
import { coarsePointer } from "../lib/media";
import type { PadSummary } from "../lib/pads";
import { FILES } from "../lib/tokens";
import { errorText, useZero, zero } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";
import { row } from "./ui/look";

// The device's files as a row: any file once zerod gives the agent a path to them, until then images and videos.
const upload = FILES
  ? ({
      detail: "Any file from this device",
      icon: "arrow-up",
      title: "Upload files",
    } as const)
  : ({
      detail: "From this device",
      icon: "image",
      title: "Images and videos",
    } as const);

// The composer's + menu, as the Mac's AddMenu: what can go with a message, each with a line about it. Files and
// folders are the task's own (its folder on the Mac, as the agent reads them); a scratchpad opens a list to find one.
export default function AddMenu({
  session,
  images,
  insert,
}: {
  session?: string;
  images?: () => void;
  insert: (words: string) => void;
}) {
  const [page, setPage] = useState<"add" | "files" | "pads">("add");
  // Back from a page: the focus on the first row, not lost to the page under the popover.
  const returned = useRef<boolean>(false);
  const rows = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (page === "add" && returned.current) {
      rows.current?.querySelector("button")?.focus();
    }
  }, [page]);
  const back = () => {
    returned.current = true;
    return setPage("add");
  };
  const openFiles = useCallback(() => setPage("files"), []);
  const openPads = useCallback(() => setPage("pads"), []);
  if (page === "files" && session) {
    return <Files back={back} insert={insert} session={session} />;
  }
  if (page === "pads") {
    return <Pads back={back} insert={insert} />;
  }
  return (
    <div className="flex w-full flex-col" ref={rows}>
      <p className="text-faint px-2.5 pt-1 pb-1.5 text-[12px] leading-4">Add</p>
      {images ? <Row {...upload} onClick={images} /> : null}
      {session ? (
        <Row
          detail="From the task's folder, as its path"
          icon="file-content"
          onClick={openFiles}
          opens
          title="Files and folders"
        />
      ) : null}
      <Row
        detail="Point the agent at one of your pads"
        icon="note-3"
        onClick={openPads}
        opens
        title="Scratchpad"
      />
    </div>
  );
}

// A list to pick from in the menu (the folder's files, the scratchpads): a fixed height, so the menu never jumps.
const pickList = "h-[264px] overflow-y-auto overscroll-contain";

// Plain buttons in the menu's look: the row's fill on hover and on a key's focus (Base UI marks only its own items).
const keyed =
  "hover:bg-menu-hover hover:text-menu-hot focus-visible:bg-menu-hover focus-visible:text-menu-hot";

function Row({
  icon,
  title,
  detail,
  onClick,
  opens,
}: {
  icon: IconName;
  title: string;
  detail?: string;
  onClick: () => void;
  /** It opens a page of the menu: a "›" at its end. */
  opens?: boolean;
}) {
  return (
    <button className={`${row} ${keyed}`} onClick={onClick} type="button">
      <Icon name={icon} />
      <span className="truncate">{title}</span>
      {detail ? (
        <span className="text-faint min-w-0 truncate">{detail}</span>
      ) : null}
      {opens ? <Icon className="ml-auto !size-3" name="chevron-right" /> : null}
    </button>
  );
}

function Header({
  back,
  children,
}: {
  back: () => void;
  children: React.ReactNode;
}) {
  return (
    <div className="flex h-9 items-center gap-1 pb-1">
      {/* The page before it went with the focus: Back takes it (a field after it takes it instead, where it has one). */}
      <button
        aria-label="Back"
        autoFocus
        className="text-muted hover:bg-menu-hover hover:text-menu-hot relative flex size-8 shrink-0 items-center justify-center rounded-lg pointer-coarse:after:absolute pointer-coarse:after:-inset-1.5"
        onClick={back}
        title="Back"
        type="button"
      >
        <Icon className="size-[13px]" name="arrow-left" />
      </button>
      {children}
    </div>
  );
}

// The task's folder, a level at a time: a file or this folder goes in as its path.
function Files({
  session,
  back,
  insert,
}: {
  session: string;
  back: () => void;
  insert: (words: string) => void;
}) {
  const [path, setPath] = useState("");
  const [at, setAt] = useState<Folder | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setAt(null);
    setProblem(null);
    listFolder(session, path).then(
      (got) => live && setAt(got),
      (e) => live && setProblem(`Zero couldn't open it: ${errorText(e)}`)
    );
    return () => {
      live = false;
    };
  }, [session, path]);
  const up = useCallback(
    () => setPath(path.slice(0, Math.max(0, path.lastIndexOf("/")))),
    [path]
  );
  const addFolder = useCallback(() => insert(mentionOf(path)), [insert, path]);
  return (
    <div className="flex w-full flex-col">
      <Header back={path ? up : back} key={path}>
        <span
          className="min-w-0 flex-1 truncate px-1 text-[13px] font-medium"
          title={path || undefined}
        >
          {path ? path.slice(path.lastIndexOf("/") + 1) : "The task's folder"}
        </span>
        {path ? (
          <button
            className="hover:bg-menu-hover h-7 shrink-0 rounded-md px-2 text-[12.5px] font-medium"
            onClick={addFolder}
            type="button"
          >
            Add this folder
          </button>
        ) : null}
      </Header>
      <ul aria-label="Files" className={pickList}>
        {problem ? (
          <li className="text-red px-2 py-2 text-[13px]">{problem}</li>
        ) : null}
        {!(at || problem) && (
          <li className="text-faint px-2 py-2 text-[13px]">Loading…</li>
        )}
        {at?.entries.length === 0 && (
          <li className="text-faint px-2 py-2 text-[13px]">Nothing here</li>
        )}
        {at?.entries.map((e) => (
          <FileRow
            entry={e}
            insert={insert}
            key={e.name}
            open={setPath}
            path={path}
          />
        ))}
      </ul>
    </div>
  );
}

function FileRow({
  entry: e,
  path,
  open,
  insert,
}: {
  entry: Entry;
  path: string;
  open: (path: string) => void;
  insert: (words: string) => void;
}) {
  const click = useCallback(() => {
    const joined = path ? `${path}/${e.name}` : e.name;
    return e.kind === "dir" ? open(joined) : insert(mentionOf(joined));
  }, [path, e.name, e.kind, open, insert]);
  return (
    <li>
      <button
        className={`${row} ${keyed} ${e.ignored ? "opacity-60" : ""}`}
        onClick={click}
        type="button"
      >
        <Icon name={e.kind === "dir" ? "folder" : "file-content"} />
        <span className="min-w-0 flex-1 truncate text-left">{e.name}</span>
        {e.kind === "dir" && <Icon className="size-3.5" name="chevron-right" />}
      </button>
    </li>
  );
}

function Pads({
  back,
  insert,
}: {
  back: () => void;
  insert: (words: string) => void;
}) {
  const list = useZero((s) => s.pads);
  const [query, setQuery] = useState("");
  // Why the list couldn't be read, in its place: never "Loading…" for good.
  const [problem, setProblem] = useState<string | null>(null);
  // Read when it isn't (it's kept once read, and fresh with each `pads` event).
  const unread = !list;
  useEffect(() => {
    if (unread) {
      zero
        .padsList()
        .catch((e) => setProblem(`Zero couldn't list them: ${errorText(e)}`));
    }
  }, [unread]);
  const found = findPads(list?.pads ?? [], query);
  const [first] = found;
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setQuery(e.target.value),
    []
  );
  const key = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => {
      if (e.key === "Enter" && first) {
        e.preventDefault();
        insert(padLink(first));
      }
    },
    [first, insert]
  );
  return (
    <div className="flex w-full flex-col">
      <Header back={back}>
        <input
          aria-label="Find a scratchpad"
          // Not on touch: a phone's keyboard would rise over the list.
          autoFocus={!coarsePointer()}
          className="placeholder:text-faint h-8 min-w-0 flex-1 bg-transparent px-1 text-base outline-none md:text-[13px] pointer-coarse:text-base"
          data-1p-ignore
          onChange={type}
          onKeyDown={key}
          placeholder="Find a scratchpad"
          value={query}
        />
      </Header>
      <ul aria-label="Scratchpads" className={pickList}>
        {!found.length && (
          <li
            className={`px-2 py-2 text-[13px] ${!list && problem ? "text-red" : "text-faint"}`}
            role={!list && problem ? "alert" : undefined}
          >
            {list ? "No scratchpad matches" : (problem ?? "Loading…")}
          </li>
        )}
        {found.map((p) => (
          <PadRow insert={insert} key={p.id} pad={p} />
        ))}
      </ul>
    </div>
  );
}

function PadRow({
  pad: p,
  insert,
}: {
  pad: PadSummary;
  insert: (words: string) => void;
}) {
  const click = useCallback(() => insert(padLink(p)), [insert, p]);
  return (
    <li>
      <button className={`${row} ${keyed}`} onClick={click} type="button">
        <Icon name="note-3" />
        <span className="truncate">{p.title}</span>
        {p.folder ? (
          <span className="text-muted min-w-0 truncate text-[12.5px]">
            {p.folder}
          </span>
        ) : null}
      </button>
    </li>
  );
}
