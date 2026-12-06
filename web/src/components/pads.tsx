import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  type ChangeEvent,
  createContext,
  type DragEvent,
  type KeyboardEvent,
  memo,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useState,
} from "react";
import { copy } from "../lib/copy";
import type { Pad, PadSection, PadSummary } from "../lib/pads";
import { useCount } from "../lib/shape";
import { stamp } from "../lib/words";
import { errorText, shortId, useZero, zero } from "../lib/zero";
import { Confirm } from "./confirm";
import { EmptyState, emptyAction, type Ghost } from "./empty-state";
import { NameDialog } from "./name-dialog";
import { BarMenu } from "./top-bar";
import { RowMenu } from "./ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
  ShareItem,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { iconButton } from "./ui/look";
import { grows, Skeleton } from "./ui/skeleton";
import {
  crumb,
  crumbs,
  searchField,
  useView,
  type View,
  ViewToggle,
  views,
} from "./view";

// Scratchpads, as the Mac's page (ScratchpadsView): folders and pads in a tree, the pads of the workspace shown, folders
// shared by all; a search over titles and folders; the Trash at the foot. Every change is one `pad` tool (PROTOCOL.md).

const parentOf = (folder: string) =>
  folder.slice(0, Math.max(0, folder.lastIndexOf("/")));
const nameOf = (folder: string) => folder.slice(folder.lastIndexOf("/") + 1);
const within = (folder: string, outer: string) =>
  folder === outer || folder.startsWith(`${outer}/`);
const byTitle = (a: PadSummary, b: PadSummary) =>
  a.title.localeCompare(b.title, undefined, { numeric: true });
const link = (pad: { id: string }) => `zero://pad/${pad.id}`;

// Asks the list once Zero is there; its `pads` events keep it current after, and a read every 30 s.
export function usePads() {
  const status = useZero((s) => s.status);
  const all = useZero((s) => s.pads);
  const trash = useZero((s) => s.padTrash);
  const workspace = useZero((s) => s.workspace);
  // Why the list couldn't be read, while there is none to show: said in its place, gone once a read lands.
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (status === "ready" && !zero.state.pads) {
      zero.padsList().then(
        () => setFailed(null),
        (e) => setFailed(errorText(e))
      );
    }
  }, [status]);
  // A file changed outside Zero raises no event: read again every 30 s while the page is shown, as the Mac does.
  useEffect(() => {
    const again = setInterval(
      () =>
        document.visibilityState === "visible" &&
        zero.state.status === "ready" &&
        zero.padsList().then(
          () => setFailed(null),
          () => undefined
        ),
      30_000
    );
    return () => clearInterval(again);
  }, []);
  const here = all && {
    pads: all.pads.filter((p) => p.workspace === workspace),
    folders: all.folders,
  };
  return {
    here,
    trash: trash?.filter((p) => p.workspace === workspace) ?? [],
    workspace,
    failed: all ? null : failed,
  };
}

// Whether the Trash is unfolded, kept in this browser as the Mac keeps it.
const TRASH = "zero.pads.trashOpen";

// What went wrong with a change, said once at the list's top (the Mac's toast).
const Problem = createContext<(said: string) => void>(() => undefined);
// A refusal said in the page's words; the next change that goes through takes the line away.
const tried = (fail: (said: string) => void, work: Promise<unknown>) =>
  work.then(
    () => fail(""),
    (e: Error) => fail(`Zero couldn't do that: ${e.message}`)
  );

// A new pad, "Untitled", in a folder of the workspace shown, opened to be written in.
let writeNext: string | null = null;
export function newPad(
  folder: string,
  workspace: string,
  go: (id: string) => void
) {
  const id = shortId();
  const made = zero.pad("create", { id, title: "Untitled", folder, workspace });
  writeNext = id;
  go(id);
  return made;
}

// The page: the workspace's pads as cards in a grid, folders first (one opens in the page, `folder` in the address);
// New scratchpad, New folder and a search over titles and folders at its top; the Trash at its foot.
export function PadsPage({
  folder,
  open,
}: {
  folder: string;
  open: (folder: string) => void;
}) {
  const { here, trash, workspace, failed } = usePads();
  const navigate = useNavigate();
  const [search, setSearch] = useState("");
  const [view, setView] = useView();
  // An empty state draws the view it stands in for: its cards, or its rows.
  const shape: Ghost = view === "grid" ? "cards" : "rows";
  const look = views[view];
  const [problem, setProblem] = useState<string | null>(null);
  const [naming, setNaming] = useState(false);
  // Kept between visits, as the Mac's @AppStorage.
  const [trashOpen, setTrash] = useState(
    () => localStorage.getItem(TRASH) === "1"
  );
  const toggleTrash = useCallback(() => {
    localStorage.setItem(TRASH, trashOpen ? "0" : "1");
    return setTrash(!trashOpen);
  }, [trashOpen]);
  const go = useCallback(
    (id: string) => navigate({ to: "/pads/$id", params: { id } }),
    [navigate]
  );
  const create = useCallback(() => {
    setProblem(null);
    return tried(setProblem, newPad(folder, workspace, go));
  }, [folder, workspace, go]);
  const openTop = useCallback(() => open(""), [open]);
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setSearch(e.target.value),
    []
  );
  const clear = useCallback(() => setSearch(""), []);
  const key = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => e.key === "Escape" && setSearch(""),
    []
  );
  const startNaming = useCallback(() => setNaming(true), []);
  const stopNaming = useCallback(() => setNaming(false), []);
  const dismiss = useCallback(() => setProblem(null), []);
  const words = search.trim().toLowerCase();
  // Nothing at all (no pad, folder or Trash): the empty page, with the one way to start.
  const bare =
    !!here && !here.pads.length && !here.folders.length && !trash.length;
  // As many bones as this folder had cards the last time (a folder and a pad are cards of one size): the cards land
  // where the bones were.
  const cards =
    here &&
    here.folders.filter((f) => parentOf(f) === folder).length +
      here.pads.filter((p) => p.folder === folder).length;
  // None the last time: nothing is drawn until the list is read, not bones of cards that never come.
  const kept = useCount(`pads:${folder}`, cards);
  const [sampleList] = useState<Tree>(() => ({
    pads: Array.from({ length: kept }, (_, i) => ({
      ...samplePad(i + 1),
      folder,
    })),
    folders: [],
  }));
  // The folders down to the one open, each a link back up.
  const trail = folder
    ? folder.split("/").map((_, i, parts) => parts.slice(0, i + 1).join("/"))
    : [];
  // The list, or what stands in for it: none yet, why Zero couldn't list them, or the empty ghost while it isn't read.
  let listed: ReactNode = null;
  if (bare) {
    listed = (
      <EmptyState
        detail="Notes you and your agents share: copy a pad's link to hand it to one."
        ghost={shape}
        title="No scratchpads yet"
      >
        <button className={emptyAction} onClick={create} type="button">
          New scratchpad
        </button>
      </EmptyState>
    );
  } else if (failed) {
    listed = (
      <EmptyState
        detail={failed}
        ghost={shape}
        role="alert"
        title="Zero couldn't list the scratchpads"
      />
    );
  } else if (here || kept) {
    listed = (
      <Skeleton
        className={grows}
        data={here ?? null}
        label="Loading the scratchpads"
        sample={sampleList}
      >
        {(list) => {
          const folders = words
            ? []
            : list.folders.filter((f) => parentOf(f) === folder);
          const pads = (
            words
              ? list.pads.filter((p) =>
                  `${p.title}\n${p.folder}`.toLowerCase().includes(words)
                )
              : list.pads.filter((p) => p.folder === folder)
          ).sort(byTitle);
          // A folder the address names that isn't there (renamed, or its last pad moved out): said as gone.
          const gone =
            !!folder &&
            !list.folders.some((f) => within(f, folder)) &&
            !list.pads.some((p) => within(p.folder, folder));
          if (!(folders.length || pads.length)) {
            return (
              <Nothing
                clear={clear}
                create={create}
                gone={gone}
                openTop={openTop}
                searching={!!words}
                shape={shape}
              />
            );
          }
          return (
            <ul aria-label="Scratchpads" className={look.list}>
              {folders.map((f) => (
                <FolderCard
                  count={list.pads.filter((p) => within(p.folder, f)).length}
                  folder={f}
                  key={f}
                  look={look}
                  open={open}
                />
              ))}
              {pads.map((p) => (
                <PadCard
                  folders={list.folders}
                  key={p.id}
                  look={look}
                  pad={p}
                  withFolder={!!words}
                />
              ))}
            </ul>
          );
        }}
      </Skeleton>
    );
  } else {
    // None the last time: until the list is read, its ghost alone, the words held in their place.
    listed = <EmptyState ghost={shape} title="No scratchpads yet" waiting />;
  }
  return (
    <Problem.Provider value={setProblem}>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex min-h-full max-w-[1040px] flex-col gap-6 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-3">
            {/* The page's name, then the folders down to the one open: more than two, the ones between in a ⋯'s menu. */}
            <nav
              aria-label="Folder"
              className={`${crumbs} ${folder ? "max-md:w-full" : "max-md:hidden"}`}
            >
              {folder ? (
                <button
                  className={`${crumb} shrink-0`}
                  onClick={openTop}
                  type="button"
                >
                  Scratchpads
                </button>
              ) : (
                <h1>Scratchpads</h1>
              )}
              {trail.length > 2 && (
                <>
                  <Icon
                    className="text-faint size-3 shrink-0"
                    name="chevron-right"
                  />
                  <DropdownMenu>
                    <DropdownMenuTrigger
                      aria-label="Folders between"
                      className="text-muted hover:bg-hover hover:text-ink data-popup-open:bg-hover relative flex size-7 shrink-0 items-center justify-center rounded-md transition-colors duration-150 after:absolute after:-inset-x-1 after:-inset-y-2 md:after:hidden"
                    >
                      <Icon className="size-4" name="dots" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="start">
                      {trail.slice(0, -2).map((f) => (
                        <FolderItem folder={f} key={f} open={open} />
                      ))}
                    </DropdownMenuContent>
                  </DropdownMenu>
                </>
              )}
              {trail.slice(trail.length > 2 ? -2 : 0).map((f, i, shown) => (
                <span className="flex min-w-0 items-center gap-1.5" key={f}>
                  <Icon
                    className="text-faint size-3 shrink-0"
                    name="chevron-right"
                  />
                  {i < shown.length - 1 ? (
                    <FolderCrumb folder={f} open={open} />
                  ) : (
                    <h1 className="truncate">{nameOf(f)}</h1>
                  )}
                </span>
              ))}
            </nav>
            <label className={searchField}>
              <Icon className="size-3.5 shrink-0" name="magnifier" />
              <input
                aria-label="Search scratchpads"
                autoComplete="off"
                className="text-ink placeholder:text-muted min-w-0 flex-1 bg-transparent text-base outline-none md:text-[13px] pointer-coarse:text-base [&::-webkit-search-cancel-button]:hidden"
                data-1p-ignore
                disabled={!here?.pads.length}
                onChange={type}
                onKeyDown={key}
                placeholder="Search scratchpads"
                spellCheck={false}
                type="search"
                value={search}
              />
            </label>
            <ViewToggle set={setView} view={view} />
            <div className="flex">
              <button
                aria-label="New folder"
                className={iconButton}
                onClick={startNaming}
                title="New folder"
                type="button"
              >
                <Icon className="size-4" name="folder-plus" />
              </button>
              <button
                aria-label="New scratchpad"
                className={`${iconButton} md:-mr-2`}
                onClick={create}
                title="New scratchpad"
                type="button"
              >
                <Icon className="size-4" name="compose" />
              </button>
            </div>
          </div>
          {problem ? (
            <p
              className="bg-well text-red flex items-start gap-2 rounded-lg px-3 py-2 text-[13px]"
              role="alert"
            >
              <span className="min-w-0 flex-1">{problem}</span>
              <button
                aria-label="Dismiss"
                className="text-muted hover:text-ink transition-colors duration-150"
                onClick={dismiss}
                type="button"
              >
                <Icon className="size-3" name="xmark" />
              </button>
            </p>
          ) : null}
          {listed}
          {!(words || folder) && trash.length > 0 && (
            <section aria-label="Trash" className="flex flex-col gap-3">
              <button
                aria-expanded={trashOpen}
                className="text-muted hover:text-ink flex h-11 items-center gap-2 self-start rounded-lg px-1 text-[13px] transition-colors duration-150 md:h-8"
                onClick={toggleTrash}
                type="button"
              >
                <Icon
                  className={`size-3.5 transition-transform duration-150 ${trashOpen ? "" : "-rotate-90"}`}
                  name="chevron-down"
                />
                Trash
                <span className="tabular-nums">{trash.length}</span>
              </button>
              {trashOpen ? (
                <ul aria-label="Trash" className={look.list}>
                  {trash.map((p) => (
                    <Trashed key={p.id} look={look} pad={p} />
                  ))}
                </ul>
              ) : null}
            </section>
          )}
        </div>
      </div>
      {naming ? (
        <NewFolder made={open} onClose={stopNaming} parent={folder} />
      ) : null}
    </Problem.Provider>
  );
}

// A folder's card: a click opens it in the page.
const FolderCard = memo(function FolderCardView({
  folder,
  count,
  look,
  open,
}: {
  folder: string;
  count: number;
  look: Look;
  open: (folder: string) => void;
}) {
  const openIt = useCallback(() => open(folder), [open, folder]);
  return (
    <li className={look.item}>
      <Icon className={look.icon} name="folder" />
      <span className={look.title}>{nameOf(folder)}</span>
      <span className={look.foot}>
        {count === 1 ? "1 scratchpad" : `${count} scratchpads`}
      </span>
      <button
        aria-label={`Open ${nameOf(folder)}`}
        className={look.cover}
        data-cover
        onClick={openIt}
        type="button"
      />
    </li>
  );
});

// A folder between, in the trail's ⋯.
function FolderItem({
  folder,
  open,
}: {
  folder: string;
  open: (folder: string) => void;
}) {
  const openIt = useCallback(() => open(folder), [open, folder]);
  return (
    <DropdownMenuItem onClick={openIt}>
      <Icon name="folder" />
      {nameOf(folder)}
    </DropdownMenuItem>
  );
}

// A folder up the trail, a click back to it.
function FolderCrumb({
  folder,
  open,
}: {
  folder: string;
  open: (folder: string) => void;
}) {
  const openIt = useCallback(() => open(folder), [open, folder]);
  return (
    <button className={crumb} onClick={openIt} type="button">
      {nameOf(folder)}
    </button>
  );
}

// An empty list: nothing matches the search, the folder is gone, or it is empty.
function Nothing({
  searching,
  gone,
  clear,
  create,
  openTop,
  shape,
}: {
  shape: Ghost;
  searching: boolean;
  gone: boolean;
  clear: () => void;
  create: () => void;
  openTop: () => void;
}) {
  if (searching) {
    return (
      <EmptyState
        detail="No scratchpad's title or folder has these words."
        ghost={shape}
        title="No scratchpads match"
      >
        <button className={emptyAction} onClick={clear} type="button">
          Clear search
        </button>
      </EmptyState>
    );
  }
  if (gone) {
    return (
      <EmptyState
        detail="It was renamed, or its last scratchpad moved out."
        ghost={shape}
        title="This folder is gone"
      >
        <button className={emptyAction} onClick={openTop} type="button">
          Scratchpads
        </button>
      </EmptyState>
    );
  }
  return (
    <EmptyState
      detail="Move a scratchpad here, or write a new one."
      ghost={shape}
      title="This folder is empty"
    >
      <button className={emptyAction} onClick={create} type="button">
        New scratchpad
      </button>
    </EmptyState>
  );
}

// A card's ⋯: its items, which a right-click on the card (RowMenu) shows too.
function Dots({
  label,
  items,
  className,
}: {
  label: string;
  items: ReactNode;
  className: string;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`More for ${label}`}
        className={className}
      >
        <Icon className="size-4" name="dots" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}

type Look = (typeof views)[View];
interface Tree {
  folders: string[];
  pads: PadSummary[];
}
const samplePad = (n: number): PadSummary => ({
  id: `s${n}`,
  title: n % 2 ? "A scratchpad" : "A scratchpad's title",
  folder: "",
  link: "",
  updated: 0,
  workspace: "",
});

// A pad's card: its title, when it last changed (its folder too, in a search's answer), its ⋯.
const PadCard = memo(function PadCardView({
  pad,
  folders,
  withFolder,
  look,
}: {
  pad: PadSummary;
  folders: string[];
  withFolder: boolean;
  look: Look;
}) {
  const menu = usePadMenu(pad, folders);
  const name = pad.title || "Untitled";
  const href = link(pad);
  // Dragged out (into a composer, another pad) as its zero://pad link, not this page's address.
  const drag = useCallback(
    (e: DragEvent) => {
      e.dataTransfer.clearData();
      e.dataTransfer.setData("text/uri-list", href);
      e.dataTransfer.setData("text/plain", href);
    },
    [href]
  );
  // Only while the pointer's on it: the page shows it in its first frame.
  // Once a card: its page reads it again as it opens, so a pass of the pointer over the grid is a read each, not one a pass.
  const { id } = pad;
  const readIt = useCallback(
    () =>
      readAhead.has(id) ||
      (zero.pad("read", { pad: id }) as Promise<Pad>).then(
        (got) => readAhead.set(id, got),
        () => undefined
      ),
    [id]
  );
  return (
    <RowMenu items={menu.items}>
      <li className={look.item}>
        <Icon className={look.icon} name="file-content" />
        <span className={look.title}>{name}</span>
        <span className={look.foot}>
          {withFolder && pad.folder ? `${pad.folder} · ` : ""}
          {pad.updated ? `Edited ${stamp(pad.updated * 1000)}` : " "}
        </span>
        <Link
          aria-label={name}
          className={look.cover}
          onDragStart={drag}
          onMouseEnter={readIt}
          params={{ id: pad.id }}
          to="/pads/$id"
        />
        <Dots className={look.dots} items={menu.items} label={name} />
        {menu.dialogs}
      </li>
    </RowMenu>
  );
});

// A pad's own page: the ⋯ after its name in the top bar and the phone's, with its row's items; a refusal in the page's
// problem line.
export function PadMenu({
  pad,
  fail,
  sections,
}: {
  pad: PadSummary;
  fail: (said: string) => void;
  sections?: PadSection[];
}) {
  const folders = useZero((s) => s.pads?.folders) ?? [];
  const menu = usePadMenu(pad, folders, fail, sections);
  return (
    <>
      <BarMenu items={menu.items} />
      {menu.dialogs}
    </>
  );
}

// A pad's ⋯ and right-click: its links, Rename…, Move to folder ▸, Move to workspace ▸, Move to Trash; the Mac's menu.
// Rename's dialog apart from the items: a menu's rows go as it closes.
function usePadMenu(
  pad: PadSummary,
  folders: string[],
  failed?: (said: string) => void,
  sections: PadSection[] = []
) {
  const listed = useContext(Problem);
  const fail = failed ?? listed;
  const navigate = useNavigate();
  const workspaces = useZero((s) => s.workspaces);
  const path = useRouterState({ select: (s) => s.location.pathname });
  const [renaming, setRenaming] = useState(false);
  const elsewhere = [
    ...(pad.folder ? [""] : []),
    ...folders.filter((f) => f !== pad.folder),
  ];
  const { id } = pad;
  const href = link(pad);
  const move = useCallback(
    (args: Record<string, string>) =>
      tried(
        fail,
        zero.pad(args.workspace ? "place" : "move", { pad: id, ...args })
      ),
    [fail, id]
  );
  const trash = useCallback(
    () =>
      tried(
        fail,
        zero.pad("delete", { pad: id }).then(() => {
          if (path === `/pads/${id}`) {
            navigate({ to: "/pads" });
          }
        })
      ),
    [fail, id, path, navigate]
  );
  const copyLink = useCallback(() => copy(href), [href]);
  const copyMarkdown = useCallback(
    () => copy(`[${pad.title}](${href})`),
    [pad.title, href]
  );
  const startRenaming = useCallback(() => setRenaming(true), []);
  const stopRenaming = useCallback(() => setRenaming(false), []);
  const items = (
    <>
      <DropdownMenuItem onClick={copyLink}>
        <Icon name="link" />
        Copy link
      </DropdownMenuItem>
      <DropdownMenuItem onClick={copyMarkdown}>
        <Icon name="copy" />
        Copy Markdown link
      </DropdownMenuItem>
      <ShareItem text={pad.title} url={href} />
      {/* On the pad's own page: a section's Markdown link, by its heading. */}
      {sections.length > 0 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="link" />
            Copy link to section
          </DropdownMenuSubTrigger>
          <DropdownMenuContent align="start" side="right" sideOffset={4}>
            {sections.map((s) => (
              <SectionItem
                href={href}
                key={s.slug}
                section={s}
                title={pad.title}
              />
            ))}
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={startRenaming}>
        <Icon name="pen" />
        Rename
      </DropdownMenuItem>
      {(elsewhere.length > 0 || workspaces.length > 1) && (
        <DropdownMenuSeparator />
      )}
      {elsewhere.length > 0 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="folder-download" />
            Move to folder
          </DropdownMenuSubTrigger>
          <DropdownMenuContent align="start" side="right" sideOffset={4}>
            {elsewhere.map((f) => (
              <MoveItem field="folder" key={f || "/"} move={move} to={f}>
                <Icon name={f ? "folder" : "note-3"} />
                {f || "Scratchpads"}
              </MoveItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      {workspaces.length > 1 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="layers" />
            Move to workspace
          </DropdownMenuSubTrigger>
          <DropdownMenuContent align="start" side="right" sideOffset={4}>
            {workspaces
              .filter((w) => w.id !== pad.workspace)
              .map((w) => (
                <MoveItem field="workspace" key={w.id} move={move} to={w.id}>
                  {w.name}
                </MoveItem>
              ))}
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={trash}>
        <Icon name="trash" />
        Move to Trash
      </DropdownMenuItem>
    </>
  );
  return {
    items,
    dialogs: renaming && (
      <Rename fail={fail} onClose={stopRenaming} pad={pad} />
    ),
  };
}

// A section's Markdown link, by its heading, on the pad's own page.
function SectionItem({
  title,
  href,
  section: s,
}: {
  title: string;
  href: string;
  section: PadSection;
}) {
  const copyIt = useCallback(
    () => copy(`[${title} › ${s.title}](${href}#${s.slug})`),
    [title, s.title, href, s.slug]
  );
  return (
    <DropdownMenuItem onClick={copyIt}>
      {"\u00a0".repeat(3 * Math.max(0, s.level - 1))}
      {s.title}
    </DropdownMenuItem>
  );
}

// Move to a folder, or to a workspace.
function MoveItem({
  field,
  to,
  move,
  children,
}: {
  field: "folder" | "workspace";
  to: string;
  move: (args: Record<string, string>) => unknown;
  children: ReactNode;
}) {
  const moveIt = useCallback(() => move({ [field]: to }), [move, field, to]);
  return <DropdownMenuItem onClick={moveIt}>{children}</DropdownMenuItem>;
}

// A pad in the Trash: Put back (and it opens), or Delete forever after a Confirm.
const Trashed = memo(function TrashedCard({
  pad,
  look,
}: {
  pad: PadSummary;
  look: Look;
}) {
  const fail = useContext(Problem);
  const navigate = useNavigate();
  const [purging, setPurging] = useState(false);
  const { id } = pad;
  const putBack = useCallback(
    () =>
      tried(
        fail,
        zero
          .pad("restore", { pad: id })
          .then(() => navigate({ to: "/pads/$id", params: { id } }))
      ),
    [fail, id, navigate]
  );
  const startPurging = useCallback(() => setPurging(true), []);
  const stopPurging = useCallback(() => setPurging(false), []);
  // Closes at once: it goes from the trash (zero.guess); refused, it comes back and the Rail says why.
  const purge = useCallback(() => {
    zero
      .call("padPurge", { args: { pad: id } })
      .catch((e) => zero.fail(`Zero couldn't delete it: ${errorText(e)}`));
  }, [id]);
  const items = (
    <>
      <DropdownMenuItem onClick={putBack}>
        <Icon name="undo" />
        Put back
      </DropdownMenuItem>
      <DropdownMenuItem onClick={startPurging}>
        <Icon name="trash" />
        Delete forever
      </DropdownMenuItem>
    </>
  );
  const name = pad.title || "Untitled";
  return (
    <RowMenu items={items}>
      <li className={`${look.item} hover:bg-transparent`}>
        <Icon className={`${look.icon} opacity-60`} name="file-content" />
        <span className={`${look.title} text-muted`}>{name}</span>
        <Dots
          className={`${look.dots} opacity-100`}
          items={items}
          label={name}
        />
        {purging ? (
          <Confirm
            action="Delete"
            detail="It can't be put back."
            onClose={stopPurging}
            run={purge}
            title={`Delete “${name}” forever?`}
          />
        ) : null}
      </li>
    </RowMenu>
  );
});

// Renamed at once in the list (zero.guess): the dialog closes, a refusal in the page's problem line.
function Rename({
  pad,
  fail,
  onClose,
}: {
  pad: PadSummary;
  fail: (said: string) => void;
  onClose: () => void;
}) {
  const { id } = pad;
  const save = useCallback(
    (title: string) => {
      tried(fail, zero.pad("rename", { pad: id, title }));
    },
    [fail, id]
  );
  return (
    <NameDialog
      label="Rename"
      onClose={onClose}
      save={save}
      title="Rename"
      value={pad.title}
    />
  );
}

function NewFolder({
  parent,
  onClose,
  made,
}: {
  parent: string;
  onClose: () => void;
  made: (folder: string) => void;
}) {
  const save = useCallback(
    async (name: string) => {
      const folder = parent ? `${parent}/${name}` : name;
      await zero.pad("folder", { folder });
      made(folder);
    },
    [parent, made]
  );
  return (
    <NameDialog
      label="Create"
      onClose={onClose}
      save={save}
      title={parent ? `New folder in ${nameOf(parent)}` : "New folder"}
      value=""
    />
  );
}

// A pad read as the pointer came over its row: the page shows it in its first frame, then reads it again.
export const readAhead = new Map<string, Pad>();

// Whether this pad was just made here, so it opens to be written in (once).
export const takeWriteNext = (id: string) => {
  const yes = writeNext === id;
  if (yes) {
    writeNext = null;
  }
  return yes;
};

// In files of their own for TaskMenu, which the first load carries; kept here for the pages that import them from here.
