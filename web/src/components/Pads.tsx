import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  createContext,
  type ReactNode,
  useContext,
  useEffect,
  useState,
} from "react";
import type { Pad, PadSection, PadSummary } from "../lib/pads";
import { errorText, shortId, useZero, zero } from "../lib/zero";

import { Confirm } from "./Settings";
import { BarMenu } from "./TopBar";
import { NameDialog } from "./NameDialog";
import { copy } from "../lib/copy";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { RowMenu } from "./ui/context-menu";
import { Icon } from "./ui/icon";
import { useCount } from "../lib/shape";
import {
  crumb,
  crumbs,
  iconButton,
  searchField,
  type View,
  ViewToggle,
  useView,
  views,
} from "./View";
import { Skeleton } from "./ui/skeleton";
import { stamp } from "../lib/timeline";
import { EmptyState } from "./EmptyState";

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
          () => {}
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
const Problem = createContext<(said: string) => void>(() => {});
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
  const look = views[view];
  const [problem, setProblem] = useState<string | null>(null);
  const [naming, setNaming] = useState(false);
  // Kept between visits, as the Mac's @AppStorage.
  const [trashOpen, setTrash] = useState(
    () => localStorage.getItem(TRASH) === "1"
  );
  const setTrashOpen = (on: boolean) => (
    localStorage.setItem(TRASH, on ? "1" : "0"), setTrash(on)
  );
  const go = (id: string) => navigate({ to: "/pads/$id", params: { id } });
  const create = () => (
    setProblem(null), tried(setProblem, newPad(folder, workspace, go))
  );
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
                  type="button"
                  onClick={() => open("")}
                  className={`${crumb} shrink-0`}
                >
                  Scratchpads
                </button>
              ) : (
                <h1>Scratchpads</h1>
              )}
              {trail.length > 2 && (
                <>
                  <Icon
                    name="chevron-right"
                    className="size-3 shrink-0 text-faint"
                  />
                  <DropdownMenu>
                    <DropdownMenuTrigger
                      aria-label="Folders between"
                      className="relative after:absolute after:-inset-x-1 after:-inset-y-2 md:after:hidden flex size-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors duration-150 hover:bg-hover hover:text-ink data-popup-open:bg-hover"
                    >
                      <Icon name="dots" className="size-4" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="start">
                      {trail.slice(0, -2).map((f) => (
                        <DropdownMenuItem key={f} onClick={() => open(f)}>
                          <Icon name="folder" />
                          {nameOf(f)}
                        </DropdownMenuItem>
                      ))}
                    </DropdownMenuContent>
                  </DropdownMenu>
                </>
              )}
              {trail.slice(trail.length > 2 ? -2 : 0).map((f, i, shown) => (
                <span key={f} className="flex min-w-0 items-center gap-1.5">
                  <Icon
                    name="chevron-right"
                    className="size-3 shrink-0 text-faint"
                  />
                  {i < shown.length - 1 ? (
                    <button
                      type="button"
                      onClick={() => open(f)}
                      className={crumb}
                    >
                      {nameOf(f)}
                    </button>
                  ) : (
                    <h1 className="truncate">{nameOf(f)}</h1>
                  )}
                </span>
              ))}
            </nav>
            <label className={searchField}>
              <Icon name="magnifier" className="size-3.5 shrink-0" />
              <input
                data-1p-ignore
                type="search"
                aria-label="Search scratchpads"
                placeholder="Search scratchpads"
                value={search}
                disabled={!here?.pads.length}
                onChange={(e) => setSearch(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && setSearch("")}
                spellCheck={false}
                autoComplete="off"
                className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-muted md:text-[13px] pointer-coarse:text-base [&::-webkit-search-cancel-button]:hidden"
              />
            </label>
            <ViewToggle view={view} set={setView} />
            <div className="flex">
              <button
                type="button"
                aria-label="New folder"
                title="New folder"
                onClick={() => setNaming(true)}
                className={iconButton}
              >
                <Icon name="folder-plus" className="size-4" />
              </button>
              <button
                type="button"
                aria-label="New scratchpad"
                title="New scratchpad"
                onClick={create}
                className={`${iconButton} md:-mr-2`}
              >
                <Icon name="compose" className="size-4" />
              </button>
            </div>
          </div>
          {problem && (
            <p
              role="alert"
              className="flex items-start gap-2 rounded-lg bg-well px-3 py-2 text-[13px] text-red"
            >
              <span className="min-w-0 flex-1">{problem}</span>
              <button
                type="button"
                aria-label="Dismiss"
                onClick={() => setProblem(null)}
                className="text-muted transition-colors duration-150 hover:text-ink"
              >
                <Icon name="xmark" className="size-3" />
              </button>
            </p>
          )}
          {bare ? (
            <EmptyState
              fill
              title="No scratchpads yet"
              detail="Notes you and your agents share: copy a pad's link to hand it to one."
            />
          ) : failed ? (
            <p role="alert" className="text-sm text-red">
              Zero couldn't list them: {failed}
            </p>
          ) : !here && !kept ? null : (
            <Skeleton
              data={here ?? null}
              sample={sampleList}
              label="Loading the scratchpads"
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
                if (!folders.length && !pads.length) {
                  return (
                    <p className="pt-6 text-center text-sm text-faint">
                      {words
                        ? "No scratchpads match"
                        : gone
                          ? "No such folder"
                          : folder
                            ? "This folder is empty"
                            : "No scratchpads here"}
                    </p>
                  );
                }
                return (
                  <ul aria-label="Scratchpads" className={look.list}>
                    {folders.map((f) => {
                      const count = list.pads.filter((p) =>
                        within(p.folder, f)
                      ).length;
                      return (
                        <li key={f} className={look.item}>
                          <Icon name="folder" className={look.icon} />
                          <span className={look.title}>{nameOf(f)}</span>
                          <span className={look.foot}>
                            {count === 1
                              ? "1 scratchpad"
                              : `${count} scratchpads`}
                          </span>
                          <button
                            type="button"
                            data-cover
                            aria-label={`Open ${nameOf(f)}`}
                            onClick={() => open(f)}
                            className={look.cover}
                          />
                        </li>
                      );
                    })}
                    {pads.map((p) => (
                      <PadCard
                        key={p.id}
                        pad={p}
                        folders={list.folders}
                        withFolder={!!words}
                        look={look}
                      />
                    ))}
                  </ul>
                );
              }}
            </Skeleton>
          )}
          {!words && !folder && trash.length > 0 && (
            <section aria-label="Trash" className="flex flex-col gap-3">
              <button
                type="button"
                aria-expanded={trashOpen}
                onClick={() => setTrashOpen(!trashOpen)}
                className="flex h-11 items-center gap-2 self-start rounded-lg px-1 text-[13px] text-muted transition-colors duration-150 hover:text-ink md:h-8"
              >
                <Icon
                  name="chevron-down"
                  className={`size-3.5 transition-transform duration-150 ${trashOpen ? "" : "-rotate-90"}`}
                />
                Trash
                <span className="tabular-nums">{trash.length}</span>
              </button>
              {trashOpen && (
                <ul aria-label="Trash" className={look.list}>
                  {trash.map((p) => (
                    <Trashed key={p.id} pad={p} look={look} />
                  ))}
                </ul>
              )}
            </section>
          )}
        </div>
      </div>
      {naming && (
        <NewFolder
          parent={folder}
          onClose={() => setNaming(false)}
          made={open}
        />
      )}
    </Problem.Provider>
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
        <Icon name="dots" className="size-4" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}

type Look = (typeof views)[View];
type Tree = { pads: PadSummary[]; folders: string[] };
const samplePad = (n: number): PadSummary => ({
  id: `s${n}`,
  title: n % 2 ? "A scratchpad" : "A scratchpad's title",
  folder: "",
  link: "",
  updated: 0,
  workspace: "",
});

// A pad's card: its title, when it last changed (its folder too, in a search's answer), its ⋯.
function PadCard({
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
  return (
    <RowMenu items={menu.items}>
      <li className={look.item}>
        <Icon name="file-content" className={look.icon} />
        <span className={look.title}>{name}</span>
        <span className={look.foot}>
          {withFolder && pad.folder ? `${pad.folder} · ` : ""}
          {pad.updated ? `Edited ${stamp(pad.updated * 1000)}` : " "}
        </span>
        <Link
          to="/pads/$id"
          params={{ id: pad.id }}
          aria-label={name}
          // Only while the pointer's on it: the page shows it in its first frame.
          // Once a card: its page reads it again as it opens, so a pass of the pointer over the grid is a read each, not one a pass.
          onMouseEnter={() =>
            readAhead.has(pad.id) ||
            (zero.pad("read", { pad: pad.id }) as Promise<Pad>).then(
              (got) => readAhead.set(pad.id, got),
              () => {}
            )
          }
          // Dragged out (into a composer, another pad) as its zero://pad link, not this page's address.
          onDragStart={(e) => {
            e.dataTransfer.clearData();
            e.dataTransfer.setData("text/uri-list", link(pad));
            e.dataTransfer.setData("text/plain", link(pad));
          }}
          className={look.cover}
        />
        <Dots label={name} items={menu.items} className={look.dots} />
        {menu.dialogs}
      </li>
    </RowMenu>
  );
}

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
  const move = (args: Record<string, string>) =>
    tried(
      fail,
      zero.pad(args.workspace ? "place" : "move", { pad: pad.id, ...args })
    );
  const trash = () =>
    tried(
      fail,
      zero.pad("delete", { pad: pad.id }).then(() => {
        if (path === `/pads/${pad.id}`) {
          navigate({ to: "/pads" });
        }
      })
    );
  const items = (
    <>
      <DropdownMenuItem onClick={() => copy(link(pad))}>
        <Icon name="link" />
        Copy link
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => copy(`[${pad.title}](${link(pad)})`)}>
        <Icon name="copy" />
        Copy Markdown link
      </DropdownMenuItem>
      {/* On the pad's own page: a section's Markdown link, by its heading. */}
      {sections.length > 0 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="link" />
            Copy link to section
          </DropdownMenuSubTrigger>
          <DropdownMenuContent side="right" align="start" sideOffset={4}>
            {sections.map((s) => (
              <DropdownMenuItem
                key={s.slug}
                onClick={() =>
                  copy(`[${pad.title} › ${s.title}](${link(pad)}#${s.slug})`)
                }
              >
                {"\u00a0".repeat(3 * Math.max(0, s.level - 1))}
                {s.title}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={() => setRenaming(true)}>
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
          <DropdownMenuContent side="right" align="start" sideOffset={4}>
            {elsewhere.map((f) => (
              <DropdownMenuItem
                key={f || "/"}
                onClick={() => move({ folder: f })}
              >
                <Icon name={f ? "folder" : "note-3"} />
                {f || "Scratchpads"}
              </DropdownMenuItem>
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
          <DropdownMenuContent side="right" align="start" sideOffset={4}>
            {workspaces
              .filter((w) => w.id !== pad.workspace)
              .map((w) => (
                <DropdownMenuItem
                  key={w.id}
                  onClick={() => move({ workspace: w.id })}
                >
                  {w.name}
                </DropdownMenuItem>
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
      <Rename pad={pad} fail={fail} onClose={() => setRenaming(false)} />
    ),
  };
}

// A pad in the Trash: Put back (and it opens), or Delete forever after a Confirm.
function Trashed({ pad, look }: { pad: PadSummary; look: Look }) {
  const fail = useContext(Problem);
  const navigate = useNavigate();
  const [purging, setPurging] = useState(false);
  const items = (
    <>
      <DropdownMenuItem
        onClick={() =>
          tried(
            fail,
            zero
              .pad("restore", { pad: pad.id })
              .then(() => navigate({ to: "/pads/$id", params: { id: pad.id } }))
          )
        }
      >
        <Icon name="undo" />
        Put back
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => setPurging(true)}>
        <Icon name="trash" />
        Delete forever
      </DropdownMenuItem>
    </>
  );
  const name = pad.title || "Untitled";
  return (
    <RowMenu items={items}>
      <li className={`${look.item} hover:bg-transparent`}>
        <Icon name="file-content" className={`${look.icon} opacity-60`} />
        <span className={`${look.title} text-muted`}>{name}</span>
        <Dots
          label={name}
          items={items}
          className={`${look.dots} opacity-100`}
        />
        {purging && (
          <Confirm
            title={`Delete “${name}” forever?`}
            detail="It can't be put back."
            action="Delete"
            onClose={() => setPurging(false)}
            // Closes at once: it goes from the trash (zero.guess); refused, it comes back and the Rail says why.
            run={async () =>
              void zero
                .call("padPurge", { args: { pad: pad.id } })
                .catch((e) =>
                  zero.fail(`Zero couldn't delete it: ${errorText(e)}`)
                )
            }
          />
        )}
      </li>
    </RowMenu>
  );
}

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
  return (
    <NameDialog
      title="Rename"
      label="Rename"
      value={pad.title}
      onClose={onClose}
      save={async (title) =>
        void tried(fail, zero.pad("rename", { pad: pad.id, title }))
      }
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
  const save = async (name: string) => {
    const folder = parent ? `${parent}/${name}` : name;
    await zero.pad("folder", { folder });
    made(folder);
  };
  return (
    <NameDialog
      title={parent ? `New folder in ${nameOf(parent)}` : "New folder"}
      label="Create"
      value=""
      onClose={onClose}
      save={save}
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
export { copy, NameDialog };
