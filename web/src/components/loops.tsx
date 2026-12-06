import { Link, useNavigate } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  type KeyboardEvent,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useState,
} from "react";
import { copy } from "../lib/copy";
import { findLoops, type Loop, refusal, slug } from "../lib/loops";
import { useCount } from "../lib/shape";
import { errorText, useZero, zero } from "../lib/zero";
import { Confirm } from "./confirm";
import { EmptyState, emptyAction, type Ghost } from "./empty-state";
import { RowMenu } from "./ui/context-menu";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { button, field, iconButton, primary } from "./ui/look";
import { grows, Skeleton } from "./ui/skeleton";
import {
  crumbs,
  searchField,
  useView,
  type View,
  ViewToggle,
  views,
} from "./view";

// Loops, as the Mac's page (LoopsView): the workspace's loops by name, a search over names and descriptions, New loop,
// and each row's ⋯ (Copy name, Delete…). Every change is a `saveLoop` or `deleteLoop` (notes.rs).

export const copyName = (name: string) => copy(`@${name}`);

// Asks the list once Zero is there; its `loops` events keep it current after. `all`: every workspace's, as a name is
// one across them.
export function useLoops() {
  const status = useZero((s) => s.status);
  const all = useZero((s) => s.loops);
  const workspace = useZero((s) => s.workspace);
  // Why the list couldn't be read, while there is none to show: said in its place, gone once a read lands.
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (status === "ready" && !zero.state.loops) {
      zero.loopsList().then(
        () => setFailed(null),
        (e) => setFailed(errorText(e))
      );
    }
  }, [status]);
  return {
    all,
    here:
      all &&
      findLoops(
        all.filter((l) => l.workspace === workspace),
        ""
      ),
    workspace,
    failed: all ? null : failed,
  };
}

const sample: Loop[] = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => ({
  name: n % 2 ? `a-loop-${n}` : "a-longer-loop",
  description: "What this loop is for, in a line",
  body: "",
  workspace: "",
  children: [],
  uses: [],
}));
// The page: the workspace's loops as cards in a grid, New loop and a search over names and descriptions at its top.
export function LoopsPage() {
  const { all, here, failed } = useLoops();
  const [search, setSearch] = useState("");
  const [view, setView] = useView();
  // An empty state draws the view it stands in for: its cards, or its rows.
  const shape: Ghost = view === "grid" ? "cards" : "rows";
  const [naming, setNaming] = useState(false);
  const [deleting, setDeleting] = useState<string | null>(null);
  const navigate = useNavigate();
  const found = here && findLoops(here, search);
  // As many bones as it had loops the last time; none then, and nothing is drawn until the list is read: bones of
  // cards that never come were a flash before the empty page.
  const kept = useCount("loops", here?.length);
  const [bones] = useState(() => sample.slice(0, kept));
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
  const made = useCallback(
    (name: string) => navigate({ to: "/loops/$name", params: { name } }),
    [navigate]
  );
  const stopDeleting = useCallback(() => setDeleting(null), []);
  // The list, or what stands in for it: none yet, why Zero couldn't list them, or the empty ghost while it isn't read.
  let listing: ReactNode = null;
  if (here && !here.length) {
    listing = (
      <EmptyState
        detail="A loop is an instruction an agent follows when a message names it as @name."
        ghost={shape}
        title="No loops yet"
      >
        <button className={emptyAction} onClick={startNaming} type="button">
          New loop
        </button>
      </EmptyState>
    );
  } else if (failed) {
    listing = (
      <EmptyState
        detail={failed}
        ghost={shape}
        role="alert"
        title="Zero couldn't list the loops"
      />
    );
  } else if (here || kept) {
    listing = (
      <Skeleton
        className={grows}
        data={found ?? null}
        label="Loading the loops"
        sample={bones}
      >
        {(list) =>
          list.length ? (
            <ul aria-label="Loops" className={views[view].list}>
              {list.map((l) => (
                <LoopCard
                  key={l.name}
                  look={views[view]}
                  loop={l}
                  remove={setDeleting}
                />
              ))}
            </ul>
          ) : (
            <EmptyState
              detail="No loop's name or description has these words."
              ghost={shape}
              title="No loops match"
            >
              <button className={emptyAction} onClick={clear} type="button">
                Clear search
              </button>
            </EmptyState>
          )
        }
      </Skeleton>
    );
  } else {
    // None the last time: until the list is read, its ghost alone, the words held in their place.
    listing = <EmptyState ghost={shape} title="No loops yet" waiting />;
  }
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto flex min-h-full max-w-[1040px] flex-col gap-6 px-3 pt-4 pb-10 md:px-9 md:pt-10">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-3">
          <h1 className={`${crumbs} max-md:hidden`}>Loops</h1>
          <label className={searchField}>
            <Icon className="size-3.5 shrink-0" name="magnifier" />
            <input
              aria-label="Search loops"
              autoComplete="off"
              className="text-ink placeholder:text-muted min-w-0 flex-1 bg-transparent text-base outline-none md:text-[13px] pointer-coarse:text-base [&::-webkit-search-cancel-button]:hidden"
              data-1p-ignore
              disabled={!here?.length}
              onChange={type}
              onKeyDown={key}
              placeholder="Search loops"
              spellCheck={false}
              type="search"
              value={search}
            />
          </label>
          <ViewToggle set={setView} view={view} />
          <button
            aria-label="New loop"
            className={`${iconButton} md:-mr-2`}
            onClick={startNaming}
            title="New loop"
            type="button"
          >
            <Icon className="size-4" name="compose" />
          </button>
        </div>
        {listing}
      </div>
      {naming ? (
        <NewLoop loops={all ?? []} made={made} onClose={stopNaming} />
      ) : null}
      {deleting ? <DeleteLoop name={deleting} onClose={stopDeleting} /> : null}
    </div>
  );
}

// A loop's card: "@name" over its description; its ⋯ shown under the pointer.
// A component of its own: Skullet walks what the list's function returns.
const LoopCard = memo(function LoopCardView({
  loop,
  look,
  remove,
}: {
  loop: Loop;
  look: (typeof views)[View];
  remove: (name: string) => void;
}) {
  const copyIt = useCallback(() => copyName(loop.name), [loop.name]);
  const removeIt = useCallback(() => remove(loop.name), [remove, loop.name]);
  const items = (
    <>
      <DropdownMenuItem onClick={copyIt}>
        <Icon name="copy" />
        Copy name
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={removeIt}>
        <Icon name="trash" />
        Delete
      </DropdownMenuItem>
    </>
  );
  // None on the skeleton's cards: drawn there, a ⋯ hidden until hover was a box on each.
  const sampled = sample.includes(loop);
  const row = (
    <li className={look.item}>
      <Icon className={look.icon} name="repeat" />
      <span className={`${look.title} shrink-0`}>@{loop.name}</span>
      <span className={`${look.detail} pr-9`}>{loop.description}</span>
      <Link
        aria-label={`@${loop.name}`}
        className={look.cover}
        params={{ name: loop.name }}
        to="/loops/$name"
      />
      {!sampled && (
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for @${loop.name}`}
            className={look.dots}
          >
            <Icon className="size-4" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      )}
    </li>
  );
  return sampled ? row : <RowMenu items={items}>{row}</RowMenu>;
});

// "Delete @name?": a loop has no trash, so it's asked first.
function DeleteLoop({ name, onClose }: { name: string; onClose: () => void }) {
  // Closes at once: it goes from the list (zero.guess); refused, it comes back and the Rail says why.
  const run = useCallback(() => {
    zero
      .deleteLoop(name)
      .catch((e) => zero.fail(`Zero couldn't delete it: ${errorText(e)}`));
  }, [name]);
  return (
    <Confirm
      action="Delete"
      detail="It goes at once: a loop has no trash."
      onClose={onClose}
      run={run}
      title={`Delete @${name}?`}
    />
  );
}

// A name typed, the loop it makes shown under it as "@slug", or why it won't do; made empty in the workspace shown.
export function NewLoop({
  loops,
  onClose,
  made,
}: {
  loops: Loop[];
  onClose: () => void;
  made: (name: string) => void;
}) {
  const workspace = useZero((s) => s.workspace);
  const [typed, setTyped] = useState("");
  const name = slug(typed);
  const refused = refusal(typed, loops);
  // Open at once; refused (made elsewhere meanwhile), it goes from the list and the Rail says why.
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      if (!name || refused) {
        return;
      }
      zero
        .makeLoop(name, workspace)
        .catch((err) =>
          zero.fail(`Zero couldn't make @${name}: ${errorText(err)}`)
        );
      onClose();
      made(name);
    },
    [name, refused, workspace, onClose, made]
  );
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setTyped(e.target.value),
    []
  );
  const said = refused;
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <DialogTitle>New loop</DialogTitle>
          <input
            aria-label="Name"
            autoComplete="off"
            autoFocus
            className={field}
            data-1p-ignore
            onChange={type}
            placeholder="Name"
            value={typed}
          />
          {/* The name it will have, or why it can't, beside the buttons: it never moves the field. */}
          <div className="flex items-center gap-2">
            <p
              className={`min-w-0 flex-1 truncate text-[12px] ${said ? "text-red" : "text-muted"}`}
              role={said ? "alert" : undefined}
            >
              {said ?? (name ? `@${name}` : " ")}
            </p>
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button
              className={primary}
              disabled={!name || !!refused}
              type="submit"
            >
              Create
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
