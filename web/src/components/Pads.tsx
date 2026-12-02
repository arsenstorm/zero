import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { type CSSProperties, createContext, type FormEvent, type MouseEvent, type ReactElement, type RefObject, useContext, useEffect, useRef, useState } from "react";
import type { Pad, PadSummary } from "../lib/pads";
import { useZero, zero } from "../lib/zero";

import { Confirm } from "./Settings";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { Sidebar, SidebarHeader, useSidebar } from "./ui/sidebar";
import { fills, Skeleton } from "./ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";
import { button, field, primary } from "./ui/look";

// Scratchpads, as the Mac's page (ScratchpadsView): folders and pads in a tree, the pads of the workspace shown, folders
// shared by all; a search over titles and folders; the Trash at the foot. Every change is one `pad` tool (PROTOCOL.md).

const parentOf = (folder: string) => folder.slice(0, Math.max(0, folder.lastIndexOf("/")));
const nameOf = (folder: string) => folder.slice(folder.lastIndexOf("/") + 1);
const within = (folder: string, outer: string) => folder === outer || folder.startsWith(`${outer}/`);
const byTitle = (a: PadSummary, b: PadSummary) => a.title.localeCompare(b.title, undefined, { numeric: true });
const link = (pad: { id: string }) => `zero://pad/${pad.id}`;
export const copy = (text: string) => navigator.clipboard?.writeText(text).catch(() => {});

// A row's name beside it while the sidebar shows its icons, as SidebarMenuButton's tooltip.
function Tip({ name, children }: { name: string; children: ReactElement }) {
  const { collapsed } = useSidebar();
  return (
    <Tooltip disabled={!collapsed}>
      <TooltipTrigger render={children} />
      <TooltipContent side="right" sideOffset={8}>
        {name}
      </TooltipContent>
    </Tooltip>
  );
}
const indent = (px: number) => ({ "--indent": `${px}px` }) as CSSProperties;

// Asks the list once Zero is there; its `pads` events keep it current after, and a read every 30 s.
export function usePads() {
  const status = useZero((s) => s.status);
  const all = useZero((s) => s.pads);
  const trash = useZero((s) => s.padTrash);
  const workspace = useZero((s) => s.workspace);
  useEffect(() => {
    if (status === "ready" && !zero.state.pads) zero.padsList().catch(() => {});
  }, [status]);
  // A file changed outside Zero raises no event: read again every 30 s while the page is shown, as the Mac does.
  useEffect(() => {
    const again = setInterval(() => document.visibilityState === "visible" && zero.state.status === "ready" && zero.padsList().catch(() => {}), 30_000);
    return () => clearInterval(again);
  }, []);
  const here = all && { pads: all.pads.filter((p) => p.workspace === workspace), folders: all.folders };
  return { here, trash: trash?.filter((p) => p.workspace === workspace) ?? [], workspace };
}

// Which folders are open, kept in this browser as the Mac keeps them.
const OPEN = "zero.pads.open";
const TRASH = "zero.pads.trashOpen";
function useOpen() {
  const [open, setOpen] = useState<Set<string>>(() => new Set(JSON.parse(localStorage.getItem(OPEN) ?? "[]") as string[]));
  const set = (folder: string, on: boolean) =>
    setOpen((was) => {
      const next = new Set(was);
      if (on) for (let f = folder; f; f = parentOf(f)) next.add(f);
      else next.delete(folder);
      localStorage.setItem(OPEN, JSON.stringify([...next]));
      return next;
    });
  return [open, set] as const;
}

// What went wrong with a change, said once at the list's top (the Mac's toast).
const Problem = createContext<(said: string) => void>(() => {});
const tried = (fail: (said: string) => void, work: Promise<unknown>) => work.catch((e: Error) => fail(e.message));

// A new pad, "Untitled", in a folder of the workspace shown, opened to be written in.
let writeNext: string | null = null;
export async function newPad(folder: string, workspace: string, go: (id: string) => void) {
  const made = (await zero.pad("create", { title: "Untitled", folder, workspace })) as Pad;
  writeNext = made.id;
  go(made.id);
}

// The list: in the Scratchpads sidebar on a wider screen, the page itself on a phone.
export function PadsList() {
  const { here, trash, workspace } = usePads();
  const navigate = useNavigate();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const shown = path.startsWith("/pads/") ? decodeURIComponent(path.slice(6)) : null;
  const [open, setOpen] = useOpen();
  const [search, setSearch] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [naming, setNaming] = useState<{ parent: string } | null>(null);
  // Kept between visits, as the Mac's @AppStorage.
  const [trashOpen, setTrash] = useState(() => localStorage.getItem(TRASH) === "1");
  const setTrashOpen = (on: boolean) => (localStorage.setItem(TRASH, on ? "1" : "0"), setTrash(on));
  const searchField = useRef<HTMLInputElement>(null);
  const { toggleSidebar } = useSidebar();
  const go = (id: string) => navigate({ to: "/pads/$id", params: { id } });
  const create = (folder: string) => (setProblem(null), tried(setProblem, newPad(folder, workspace, go)));
  // The open pad's folders open with it.
  const openFolder = here?.pads.find((p) => p.id === shown)?.folder;
  useEffect(() => {
    if (openFolder) setOpen(openFolder, true);
  }, [openFolder]);

  const words = search.trim().toLowerCase();
  // Every pad in the Trash: it stays open, as the Mac holds it.
  const allTrashed = !!here && !here.pads.length && trash.length > 0;
  return (
    <Problem.Provider value={setProblem}>
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex items-center gap-1 px-3 pb-2 icons:flex-col icons:px-2.5">
          <Tip name="Search">
            <button
              type="button"
              aria-label="Search"
              onClick={() => (toggleSidebar(), setTimeout(() => searchField.current?.focus(), 250))}
              className="hidden size-8 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink icons:flex"
            >
              <Icon name="magnifier" className="size-4" />
            </button>
          </Tip>
          <label className="flex h-11 min-w-0 flex-1 items-center gap-2 rounded-lg bg-well px-2.5 text-muted has-disabled:opacity-50 md:h-[30px] icons:hidden">
            <Icon name="magnifier" className="size-[13px] shrink-0" />
            <input data-1p-ignore
              ref={searchField}
              type="search"
              aria-label="Search"
              placeholder="Search"
              value={search}
              disabled={!here?.pads.length}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && setSearch("")}
              className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-muted md:text-[13px] [&::-webkit-search-cancel-button]:hidden"
            />
            {search && (
              <button type="button" aria-label="Clear" title="Clear" onClick={() => setSearch("")} className="flex size-5 items-center justify-center rounded text-muted transition-colors duration-150 hover:text-ink">
                <Icon name="xmark" className="size-3" />
              </button>
            )}
          </label>
          <PadsActions onFolder={() => setNaming({ parent: "" })} onPad={() => create("")} />
        </div>
        {problem && (
          <p role="alert" className="mx-3 mb-2 flex icons:hidden items-start gap-2 rounded-lg bg-well px-2.5 py-2 text-[13px] text-red">
            <span className="min-w-0 flex-1">{problem}</span>
            <button type="button" aria-label="Dismiss" onClick={() => setProblem(null)} className="text-muted transition-colors duration-150 hover:text-ink">
              <Icon name="xmark" className="size-3" />
            </button>
          </p>
        )}
        <Skeleton data={here ?? null} sample={sampleList} label="Loading the scratchpads" className={fills}>
          {(list) => (
            <ul aria-label="Scratchpads" className="fades min-h-0 flex-1 overflow-y-auto px-2 pb-3 icons:px-2.5">
              {words ? (
                <Found pads={list.pads.filter((p) => `${p.title}\n${p.folder}`.toLowerCase().includes(words))} shown={shown} folders={list.folders} />
              ) : (
                <Folder
                  folder=""
                  depth={0}
                  list={list}
                  open={open}
                  setOpen={setOpen}
                  shown={shown}
                  create={create}
                  newFolder={(parent) => setNaming({ parent })}
                />
              )}
              {!words && trash.length > 0 && (
                <>
                  <li>
                    <Tip name="Trash">
                      <button
                        type="button"
                        aria-label="Trash"
                        aria-expanded={trashOpen || allTrashed}
                        disabled={allTrashed}
                        onClick={() => setTrashOpen(!trashOpen)}
                        style={indent(10)}
                        className={`${rowClass} disabled:pointer-events-none`}
                      >
                        <Icon name="chevron-down" className={`size-2.5 shrink-0 text-muted transition-transform duration-150 icons:hidden ${trashOpen || allTrashed ? "" : "-rotate-90"}`} />
                        <Icon name="trash" className="size-[15px] shrink-0 text-muted" />
                        <span className="flex-1 icons:sr-only">Trash</span>
                        <span className="text-xs text-muted tabular-nums icons:hidden">{trash.length}</span>
                      </button>
                    </Tip>
                  </li>
                  {(trashOpen || allTrashed) && trash.map((p) => <Trashed key={p.id} pad={p} />)}
                </>
              )}
            </ul>
          )}
        </Skeleton>
      </div>
      {naming && <NewFolder parent={naming.parent} onClose={() => setNaming(null)} made={(f) => setOpen(f, true)} />}
    </Problem.Provider>
  );
}

function PadsActions({ onFolder, onPad }: { onFolder: () => void; onPad: () => void }) {
  const icon = "flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-[30px] icons:size-8";
  return (
    <>
      <Tip name="New folder">
        <button type="button" aria-label="New folder" title="New folder" onClick={onFolder} className={icon}>
          <Icon name="folder-plus" className="size-4" />
        </button>
      </Tip>
      <Tip name="New scratchpad">
        <button type="button" aria-label="New scratchpad" title="New scratchpad" onClick={onPad} className={icon}>
          <Icon name="compose" className="size-4" />
        </button>
      </Tip>
    </>
  );
}

// With the sidebar's icons, a row is its 32 px icon alone, its name beside it (Tip), as the tasks sidebar's rows.
const rowClass =
  "group/row relative flex h-11 w-full min-w-0 items-center gap-1.5 rounded-lg pr-1 pl-(--indent) text-left text-[15px] transition-colors duration-150 hover:bg-hover md:h-[30px] md:text-[13px] icons:size-8 icons:justify-center icons:gap-0 icons:p-0";
const inner = "flex min-w-0 flex-1 items-center gap-1.5 self-stretch text-left icons:justify-center";
const dots =
  "flex size-8 shrink-0 items-center justify-center rounded-md text-muted opacity-0 transition-opacity duration-150 group-hover/row:opacity-100 hover:text-ink focus-visible:opacity-100 data-popup-open:opacity-100 pointer-coarse:opacity-100 md:size-6 icons:hidden";

// A right-click on a row opens its ⋯ menu, as the Mac's rows do; not where the ⋯ is hidden (the sidebar's icons).
const rightClick = (open: () => void) => (e: MouseEvent<HTMLElement>) => {
  if (!e.currentTarget.querySelector<HTMLElement>("[aria-label^='More for']")?.offsetParent) return;
  e.preventDefault();
  open();
};

type Tree = { pads: PadSummary[]; folders: string[] };
const samplePad = (n: number): PadSummary => ({ id: `s${n}`, title: n % 2 ? "A scratchpad" : "A scratchpad's title", folder: "", link: "", updated: 0, workspace: "" });
const sampleList: Tree = { pads: [1, 2, 3, 4].map(samplePad), folders: ["A folder", "Another"] };
type FolderProps = {
  folder: string;
  depth: number;
  list: Tree;
  open: Set<string>;
  setOpen: (folder: string, on: boolean) => void;
  shown: string | null;
  create: (folder: string) => void;
  newFolder: (parent: string) => void;
};

// A folder's own folders first (each followed by what's in it, if open), then its pads by title: the Mac's tree.
function Folder({ folder, depth, list, ...rest }: FolderProps) {
  const { open, setOpen, shown, create, newFolder } = rest;
  const children = list.folders.filter((f) => parentOf(f) === folder);
  const pads = list.pads.filter((p) => p.folder === folder).sort(byTitle);
  const [menu, setMenu] = useState<string | null>(null);
  return (
    <>
      {children.map((f) => {
        const isOpen = open.has(f);
        const count = list.pads.filter((p) => within(p.folder, f)).length;
        return (
          <li key={f}>
            <div className={rowClass} style={indent(10 + depth * 14)} onContextMenu={rightClick(() => setMenu(f))}>
              <Tip name={nameOf(f)}>
                <button type="button" aria-label={nameOf(f)} aria-expanded={isOpen} onClick={() => setOpen(f, !isOpen)} className={inner}>
                  <Icon name="chevron-down" className={`size-2.5 shrink-0 text-muted transition-transform duration-150 icons:hidden ${isOpen ? "" : "-rotate-90"}`} />
                  <Icon name="folder" className="size-[15px] shrink-0 text-muted" />
                  <span className="min-w-0 flex-1 truncate icons:sr-only">{nameOf(f)}</span>
                  <span className="min-w-[15px] text-right text-xs text-muted tabular-nums group-hover/row:hidden group-has-data-popup-open/row:hidden pointer-coarse:hidden icons:hidden">{count}</span>
                </button>
              </Tip>
              <DropdownMenu open={menu === f} onOpenChange={(on) => setMenu(on ? f : null)}>
                <DropdownMenuTrigger aria-label={`More for ${nameOf(f)}`} className={`${dots} -ml-6 md:ml-0`}>
                  <Icon name="dots" className="size-4" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuItem onClick={() => create(f)}>
                    <Icon name="compose" />
                    New scratchpad here
                  </DropdownMenuItem>
                  <DropdownMenuItem onClick={() => newFolder(f)}>
                    <Icon name="folder-plus" />
                    New folder inside…
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
            {isOpen && (
              <ul>
                <Folder folder={f} depth={depth + 1} list={list} {...rest} />
              </ul>
            )}
          </li>
        );
      })}
      {pads.map((p) => (
        <PadRow key={p.id} pad={p} left={10 + depth * 14 + 17} shown={shown === p.id} folders={list.folders} />
      ))}
    </>
  );
}

// Search's answer: a flat list, each pad with its folder after its title.
function Found({ pads, shown, folders }: { pads: PadSummary[]; shown: string | null; folders: string[] }) {
  if (!pads.length) return <li className="flex h-11 items-center px-2.5 text-[13px] text-muted md:h-[30px] icons:hidden">No matches</li>;
  return pads.sort(byTitle).map((p) => <PadRow key={p.id} pad={p} left={10} shown={shown === p.id} folders={folders} withFolder />);
}

function PadRow({ pad, left, shown, folders, withFolder }: { pad: PadSummary; left: number; shown: boolean; folders: string[]; withFolder?: boolean }) {
  const [menu, setMenu] = useState(false);
  // The open pad's row in view, clear of the list's faded edges.
  const row = useRef<HTMLLIElement>(null);
  useEffect(() => {
    if (shown) row.current?.scrollIntoView({ block: "nearest" });
  }, [shown]);
  return (
    <li ref={row} className="scroll-my-8">
      <div className={`${rowClass} ${shown ? "bg-selected hover:bg-selected" : ""}`} style={indent(left)} onContextMenu={rightClick(() => setMenu(true))}>
        <Tip name={pad.title || "Untitled"}>
          <Link
            to="/pads/$id"
            params={{ id: pad.id }}
            aria-current={shown ? "page" : undefined}
            // Only while the pointer's on it, and not for the pad already open: an old copy would be its first frame.
            onMouseEnter={() => !shown && (zero.pad("read", { pad: pad.id }) as Promise<Pad>).then((got) => !shown && readAhead.set(pad.id, got), () => {})}
            onMouseLeave={() => readAhead.delete(pad.id)}
            // Dragged out (into a composer, another pad) as its zero://pad link, not this page's address.
            onDragStart={(e) => {
              e.dataTransfer.clearData();
              e.dataTransfer.setData("text/uri-list", link(pad));
              e.dataTransfer.setData("text/plain", link(pad));
            }}
            className={inner}
          >
            <Icon name="file-content" className="size-[15px] shrink-0 text-muted" />
            <span className="min-w-0 truncate icons:sr-only" title={pad.title}>
              {pad.title || "Untitled"}
            </span>
            {withFolder && pad.folder && <span className="min-w-0 shrink-[2] truncate text-xs text-muted icons:hidden">{pad.folder}</span>}
          </Link>
        </Tip>
        <PadMenu pad={pad} folders={folders} open={menu} setOpen={setMenu} className={`${dots} ${shown ? "opacity-100" : ""}`} />
      </div>
    </li>
  );
}

// A pad's ⋯: its links, Rename…, Move to folder ▸, Move to workspace ▸, Move to Trash; the Mac's menu.
function PadMenu({ pad, folders, open, setOpen, className }: { pad: PadSummary; folders: string[]; open: boolean; setOpen: (open: boolean) => void; className: string }) {
  const fail = useContext(Problem);
  const navigate = useNavigate();
  const workspaces = useZero((s) => s.workspaces);
  const path = useRouterState({ select: (s) => s.location.pathname });
  const [renaming, setRenaming] = useState(false);
  const elsewhere = [...(pad.folder ? [""] : []), ...folders.filter((f) => f !== pad.folder)];
  const move = (args: Record<string, string>) => tried(fail, zero.pad(args.workspace ? "place" : "move", { pad: pad.id, ...args }));
  const trash = () =>
    tried(
      fail,
      zero.pad("delete", { pad: pad.id }).then(() => {
        if (path === `/pads/${pad.id}`) navigate({ to: "/pads" });
      }),
    );
  return (
    <>
      <DropdownMenu open={open} onOpenChange={setOpen}>
        <DropdownMenuTrigger aria-label={`More for ${pad.title || "Untitled"}`} className={className}>
          <Icon name="dots" className="size-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onClick={() => copy(link(pad))}>
            <Icon name="link" />
            Copy link
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copy(`[${pad.title}](${link(pad)})`)}>
            <Icon name="copy" />
            Copy Markdown link
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => setRenaming(true)}>
            <Icon name="pen" />
            Rename…
          </DropdownMenuItem>
          {(elsewhere.length > 0 || workspaces.length > 1) && <DropdownMenuSeparator />}
          {elsewhere.length > 0 && (
            <DropdownMenuSub>
              <DropdownMenuSubTrigger>
                <Icon name="folder-download" />
                Move to folder
              </DropdownMenuSubTrigger>
              <DropdownMenuContent side="right" align="start" sideOffset={4}>
                {elsewhere.map((f) => (
                  <DropdownMenuItem key={f || "/"} onClick={() => move({ folder: f })}>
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
                    <DropdownMenuItem key={w.id} onClick={() => move({ workspace: w.id })}>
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
        </DropdownMenuContent>
      </DropdownMenu>
      {renaming && <Rename pad={pad} onClose={() => setRenaming(false)} />}
    </>
  );
}

// A pad in the Trash: Put back (and it opens), or Delete forever after a Confirm.
function Trashed({ pad }: { pad: PadSummary }) {
  const fail = useContext(Problem);
  const navigate = useNavigate();
  const [purging, setPurging] = useState(false);
  const [menu, setMenu] = useState(false);
  return (
    <li className="icons:hidden">
      <div className={rowClass} style={indent(41)} onContextMenu={rightClick(() => setMenu(true))}>
        <Icon name="file-content" className="size-[15px] shrink-0 text-faint" />
        <span className="min-w-0 flex-1 truncate text-muted" title={pad.title}>
          {pad.title || "Untitled"}
        </span>
        <DropdownMenu open={menu} onOpenChange={setMenu}>
          <DropdownMenuTrigger aria-label={`More for ${pad.title || "Untitled"}`} className={`${dots} opacity-100`}>
            <Icon name="dots" className="size-4" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onClick={() => tried(fail, zero.pad("restore", { pad: pad.id }).then(() => navigate({ to: "/pads/$id", params: { id: pad.id } })))}>
              <Icon name="undo" />
              Put back
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setPurging(true)}>
              <Icon name="trash" />
              Delete forever…
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {purging && (
        <Confirm
          title={`Delete “${pad.title || "Untitled"}” forever?`}
          detail="It can't be put back."
          action="Delete"
          onClose={() => setPurging(false)}
          run={() => zero.call("padPurge", { args: { pad: pad.id } })}
        />
      )}
    </li>
  );
}

export function NameDialog({ title, label, value, placeholder = "Name", finalFocus, onClose, save }: { title: string; label: string; value: string; placeholder?: string; finalFocus?: RefObject<HTMLElement | null>; onClose: () => void; save: (name: string) => Promise<unknown> }) {
  const [name, setName] = useState(value);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      await save(name.trim());
      onClose();
    } catch (err) {
      setError((err as Error).message);
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent finalFocus={finalFocus} className="w-[min(400px,calc(100vw-2rem))]">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogTitle className="line-clamp-2">{title}</DialogTitle>
          <input data-1p-ignore aria-label="Name" placeholder={placeholder} value={name} onChange={(e) => setName(e.target.value)} onFocus={(e) => e.target.select()} autoFocus autoComplete="off" className={field} />
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={busy || !name.trim() || name.trim() === value} className={primary}>
              {label}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Rename({ pad, onClose }: { pad: PadSummary; onClose: () => void }) {
  return <NameDialog title="Rename" label="Rename" value={pad.title} onClose={onClose} save={(title) => zero.pad("rename", { pad: pad.id, title })} />;
}

function NewFolder({ parent, onClose, made }: { parent: string; onClose: () => void; made: (folder: string) => void }) {
  const save = async (name: string) => {
    const folder = parent ? `${parent}/${name}` : name;
    await zero.pad("folder", { folder });
    made(folder);
  };
  return <NameDialog title={parent ? `New folder in ${nameOf(parent)}` : "New folder"} label="Create" value="" onClose={onClose} save={save} />;
}

// The Scratchpads sidebar, in the tasks sidebar's place on a wider screen.
export function PadsSidebar() {
  return (
    <Sidebar collapsible="icon" render={<nav aria-label="Scratchpads" />} className="w-full shrink-0 overflow-hidden border-r border-stroke bg-sidebar max-md:hidden">
      <SidebarHeader>
        <Link to="/" aria-label="Tasks" title="Tasks" className="-ml-2 flex size-7 items-center justify-center rounded-md text-muted hover:bg-hover hover:text-ink">
          <Icon name="chevron-right" className="size-4 rotate-180" />
        </Link>
        <h1 className="truncate text-[15px] font-semibold">Scratchpads</h1>
      </SidebarHeader>
      <PadsList />
    </Sidebar>
  );
}

// A pad read as the pointer came over its row: the page shows it in its first frame, then reads it again.
export const readAhead = new Map<string, Pad>();

// Whether this pad was just made here, so it opens to be written in (once).
export const takeWriteNext = (id: string) => {
  const yes = writeNext === id;
  if (yes) writeNext = null;
  return yes;
};
