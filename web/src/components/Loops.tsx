import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { type FormEvent, type ReactElement, useEffect, useRef, useState } from "react";
import { findLoops, type Loop, refusal, slug } from "../lib/loops";
import { errorText, useZero, zero } from "../lib/zero";

import { Confirm } from "./Settings";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { RowMenu } from "./ui/context-menu";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { Sidebar, SidebarHeader, useSidebar } from "./ui/sidebar";
import { fills, Skeleton } from "./ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";
import { button, field, primary } from "./ui/look";

// Loops, as the Mac's page (LoopsView): the workspace's loops by name, a search over names and descriptions, New loop,
// and each row's ⋯ (Copy name, Delete…). Every change is a `saveLoop` or `deleteLoop` (notes.rs).

export const copyName = (name: string) => navigator.clipboard?.writeText(`@${name}`).catch(() => {});

// Asks the list once Zero is there; its `loops` events keep it current after. `all`: every workspace's, as a name is
// one across them.
export function useLoops() {
  const status = useZero((s) => s.status);
  const all = useZero((s) => s.loops);
  const workspace = useZero((s) => s.workspace);
  useEffect(() => {
    if (status === "ready" && !zero.state.loops) zero.loopsList().catch(() => {});
  }, [status]);
  return { all, here: all && findLoops(all.filter((l) => l.workspace === workspace), ""), workspace };
}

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

const sample: Loop[] = [1, 2, 3].map((n) => ({ name: n % 2 ? `a-loop-${n}` : "a-longer-loop", description: "What this loop is for, in a line", body: "", workspace: "", children: [], uses: [] }));
const dots =
  "absolute right-1 flex size-8 items-center justify-center rounded-md text-muted opacity-0 transition-opacity duration-150 group-hover/row:opacity-100 hover:text-ink focus-visible:opacity-100 data-popup-open:opacity-100 pointer-coarse:opacity-100 md:size-6 icons:hidden";

// The list: in the Loops sidebar on a wider screen, the page itself on a phone.
export function LoopsList() {
  const { all, here } = useLoops();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const shown = path.startsWith("/loops/") ? decodeURIComponent(path.slice(7)) : null;
  const [search, setSearch] = useState("");
  const [naming, setNaming] = useState(false);
  const [deleting, setDeleting] = useState<string | null>(null);
  const searchField = useRef<HTMLInputElement>(null);
  const { toggleSidebar } = useSidebar();
  const navigate = useNavigate();
  const found = here && findLoops(here, search);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-1 px-3 pb-2 icons:flex-col icons:px-2.5">
        <Tip name="Search">
          <button
            type="button"
            aria-label="Search"
            onClick={() => (toggleSidebar(), setTimeout(() => searchField.current?.focus(), 250))}
            className="hidden size-8 items-center justify-center rounded-lg text-muted hover:bg-hover hover:text-ink icons:flex"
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
            disabled={!here?.length}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setSearch("")}
            className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-muted md:text-[13px] [&::-webkit-search-cancel-button]:hidden"
          />
        </label>
        <Tip name="New loop">
          <button
            type="button"
            aria-label="New loop"
            title="New loop"
            onClick={() => setNaming(true)}
            className="flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-[30px] icons:size-8"
          >
            <Icon name="compose" className="size-4" />
          </button>
        </Tip>
      </div>
      <Skeleton data={found ?? null} sample={sample} label="Loading the loops" className={fills}>
        {(list) => (
          <ul aria-label="Loops" className="fades min-h-0 flex-1 overflow-y-auto px-2 pb-3 icons:px-2.5">
            {!list.length && search.trim() && <li className="flex h-11 items-center px-2.5 text-[13px] text-muted md:h-[30px] icons:hidden">No matches</li>}
            {list.map((l) => (
              <LoopRow key={l.name} loop={l} shown={shown === l.name} remove={() => setDeleting(l.name)} />
            ))}
          </ul>
        )}
      </Skeleton>
      {naming && <NewLoop loops={all ?? []} onClose={() => setNaming(false)} made={(name) => navigate({ to: "/loops/$name", params: { name } })} />}
      {deleting && (
        <DeleteLoop
          name={deleting}
          onClose={() => setDeleting(null)}
          gone={() => shown === deleting && navigate({ to: "/loops", replace: true })}
        />
      )}
    </div>
  );
}

// A loop's row: "@name" over its description, one height either way; its ⋯ shown under the pointer and on the open one.
// A component of its own: Skullet walks what the list's function returns, and a Tip drawn there lost its element.
function LoopRow({ loop, shown, remove }: { loop: Loop; shown: boolean; remove: () => void }) {
  const items = (
    <>
      <DropdownMenuItem onClick={() => copyName(loop.name)}>
        <Icon name="copy" />
        Copy name
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={() => remove()}>
        <Icon name="trash" />
        Delete…
      </DropdownMenuItem>
    </>
  );
  // None on the skeleton's rows: drawn there, a ⋯ hidden until hover was a box on each.
  const sampled = sample.includes(loop);
  const row = (
    <li className="group/row relative">
      <Tip name={`@${loop.name}`}>
        <Link
          to="/loops/$name"
          params={{ name: loop.name }}
          aria-current={shown ? "page" : undefined}
          className="flex h-14 min-w-0 flex-col justify-center rounded-lg pr-9 pl-2.5 hover:bg-hover aria-[current=page]:bg-selected md:h-[42px] icons:size-8 icons:items-center icons:p-0"
        >
          <Icon name="repeat" className="hidden! size-[15px] text-muted icons:block!" />
          <span className="truncate text-[15px] md:text-[13px] icons:sr-only">@{loop.name}</span>
          {/* No description keeps its line's room: the row is one height as it's typed. */}
          <span className="truncate text-[13px] text-muted md:text-[12px] icons:hidden">{loop.description || "\u00a0"}</span>
        </Link>
      </Tip>
      {!sampled && (
        <DropdownMenu>
          <DropdownMenuTrigger aria-label={`More for @${loop.name}`} className={`${dots} top-1/2 -translate-y-1/2 ${shown ? "opacity-100" : ""}`}>
            <Icon name="dots" className="size-4" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      )}
    </li>
  );
  return sampled ? row : <RowMenu items={items}>{row}</RowMenu>;
}

// "Delete @name?": a loop has no trash, so it's asked first.
function DeleteLoop({ name, onClose, gone }: { name: string; onClose: () => void; gone: () => void }) {
  return (
    <Confirm
      title={`Delete @${name}?`}
      detail="It goes at once: a loop has no trash."
      action="Delete"
      onClose={onClose}
      // Closes at once: it goes from the list (zero.guess); refused, it comes back and the Rail says why.
      run={async () => {
        zero.deleteLoop(name).catch((e) => zero.fail(`Zero couldn't delete it: ${errorText(e)}`));
        gone();
      }}
    />
  );
}

// A name typed, the loop it makes shown under it as "@slug", or why it won't do; made empty in the workspace shown.
export function NewLoop({ loops, onClose, made }: { loops: Loop[]; onClose: () => void; made: (name: string) => void }) {
  const workspace = useZero((s) => s.workspace);
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  const name = slug(typed);
  const refused = refusal(typed, loops);
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!name || refused || making) return;
    setMaking(true);
    try {
      await zero.saveLoop(name, "", "", workspace);
      onClose();
      made(name);
    } catch (err) {
      setProblem((err as Error).message);
      setMaking(false);
    }
  }
  const said = problem ?? refused;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogTitle>New loop</DialogTitle>
          <input data-1p-ignore
            aria-label="Name"
            placeholder="Name"
            value={typed}
            onChange={(e) => (setTyped(e.target.value), setProblem(null))}
            autoFocus
            autoComplete="off"
            className={field}
          />
          {/* The name it will have, or why it can't, beside the buttons: it never moves the field. */}
          <div className="flex items-center gap-2">
            <p role={said ? "alert" : undefined} className={`min-w-0 flex-1 truncate text-[12px] ${said ? "text-red" : "text-muted"}`}>
              {said ?? (name ? `@${name}` : " ")}
            </p>
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={!name || !!refused || making} className={primary}>
              Create
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// The Loops sidebar, in the tasks sidebar's place on a wider screen.
export function LoopsSidebar() {
  return (
    <Sidebar collapsible="icon" render={<nav aria-label="Loops" />} className="w-full shrink-0 overflow-hidden border-r border-stroke bg-sidebar max-md:hidden">
      <SidebarHeader>
        <Link to="/" aria-label="Tasks" title="Tasks" className="-ml-2 flex size-7 items-center justify-center rounded-md text-muted hover:bg-hover hover:text-ink">
          <Icon name="chevron-right" className="size-4 rotate-180" />
        </Link>
        <h1 className="truncate text-[15px] font-semibold">Loops</h1>
      </SidebarHeader>
      <LoopsList />
    </Sidebar>
  );
}
