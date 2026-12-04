import { useNavigate, useRouter } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import { type ReactElement, type ReactNode, type RefObject, useEffect, useRef, useState } from "react";
import { folder } from "../files/ops";
import { goesWith } from "../lib/board";
import { capital } from "../lib/models";
import { type BoardState, errorText, markWaits, nameOf, placeOf, useZero, zero } from "../lib/zero";
import { ContinueRow } from "./InTerminal";
import { copy, copyLater, titleLink } from "../lib/copy";

// The texts that read the conversation, loaded on the click (copyLater waits for them).
const texts = () => import("../lib/copy-task");
import { NameDialog } from "./NameDialog";
import { StateIcon } from "./StateIcon";
import { WorkspaceGlyph } from "./WorkspaceMark";
import { RowMenu } from "./ui/context-menu";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { button, primary } from "./ui/look";

// What the agent is asked when the user wants to know where it is: sent as Zero's (TasksSidebar.swift statusCheck).
const statusCheck = `The user asked for a status update.

Where is this task now? Answer in two or three lines, then post the same as a Zero note: \`zero note "<where it is>"\`, with --blocked and --needs "<what you need from the user>" if you're waiting on them, --waiting if on something else, --done if it's finished, --merged once it's merged. Keep the task's state pad current too. Then carry on with what you were doing.`;

// The states the user may set when its agent can't know (the last of it was the user's own work).
const settable: BoardState[] = ["done", "waiting", "blocked"];

type Asking = { kind: "archive" | "rename" | "restart" | "pair" } | { kind: "move"; to: { path: string; name: string; files: number } };

// A folder zerod made for a task started without a project: its own, in ~/Zero (Projects.isTaskFolder).
// ponytail: the home read from the path's shape (/Users/x or /home/x); zerod checks it again on setCwd.
const ownFolder = (cwd?: string) => !!cwd && /^\/(Users|home)\/[^/]+\/Zero\/[^/]+$/.test(cwd);

// A task's menu in its title bar, as the Mac's (TasksSidebar.swift TaskMenu): the task itself, then what its agent does,
// then copying it, then putting it away. A worker's has no Later of its own, and leaves its lead instead of moving.
export function TaskMenu({ id, name, workers }: { id: string; name: string; workers: number }) {
  const more = useRef<HTMLButtonElement>(null);
  const dialogs = useTaskDialogs(id, name, workers, more);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          ref={more}
          aria-label="More"
          title="More"
          className="relative flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink md:size-7 md:rounded-[7px] md:before:absolute md:before:-inset-1.5"
        >
          <Icon name="dots" className="size-[18px] md:size-[15px]" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <TaskItems id={id} ask={dialogs.ask} fail={dialogs.fail} />
        </DropdownMenuContent>
      </DropdownMenu>
      {dialogs.shown}
    </>
  );
}

/** The same menu on a task's row (the sidebar's, All tasks', a lead's workers): right-click, Shift+F10, a long press. */
export function TaskRowMenu({ id, name, workers = 0, children }: { id: string; name: string; workers?: number; children: ReactElement }) {
  const dialogs = useTaskDialogs(id, name, workers);
  return (
    <>
      <RowMenu items={<TaskItems id={id} ask={dialogs.ask} fail={dialogs.fail} />}>{children}</RowMenu>
      {dialogs.shown}
    </>
  );
}

/** A row that stands for a task without being its list's (the Inbox's): Open task and Copy link, then the row's own `more`. */
export function TaskLinkMenu({ id, children, more }: { id: string; children: ReactElement; more?: ReactNode }) {
  const navigate = useNavigate();
  const items = (
    <>
      <DropdownMenuItem onClick={() => navigate({ to: "/t/$id", params: { id } })}><Icon name="arrow-up-right" />Open task</DropdownMenuItem>
      <DropdownMenuItem onClick={() => copy(`${location.origin}/t/${id}`)}><Icon name="link" />Copy link</DropdownMenuItem>
      {more && (
        <>
          <DropdownMenuSeparator />
          {more}
        </>
      )}
    </>
  );
  return <RowMenu items={items}>{children}</RowMenu>;
}

type Ask = (asking: Asking) => void;
type Fail = (said: string) => void;

// The items, mounted only while a menu is open: a sidebar of rows reads nothing until one is.
function TaskItems({ id, ask, fail }: { id: string; ask: Ask; fail: Fail }) {
  const navigate = useNavigate();
  const router = useRouter();
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const conversation = useZero((s) => s.conversations[id]);
  const workspaces = useZero((s) => s.workspaces);
  const own = tasks.find((t) => t.id === id);
  const worker = !!own?.parent;
  const lead = rows.find((r) => r.session === (placeOf(tasks, id)?.lead ?? id));
  const row = rows.find((r) => r.session === id);
  // Paused by the user: its own state on its row, or a worker's on its lead's.
  const paused = row ? row.own === "paused" : lead?.team?.find((m) => m.session === id)?.state === "paused";
  const state = row ? (row.own ?? row.state) : lead?.team?.find((m) => m.session === id)?.state;
  const title = row?.task ?? (own ? nameOf(own) : id);
  const link = `${location.origin}/t/${id}`;
  // Its ticket rides on its summary too (zerod sends a task whole but for its items), so a row never opened has it.
  const ticket = conversation?.ticket ?? (own as { ticket?: string | null } | undefined)?.ticket;
  const status = conversation?.status;
  const turn = status === "working" || status === "waiting" || status === "starting";
  // Leads it could go under: the other leads of its machine and workspace (a task joins a tree at its lead).
  const leads = worker ? [] : rows.filter((r) => r.session !== id && (r.device ?? null) === (row?.device ?? null) && (r.workspace ?? "zero") === (row?.workspace ?? "zero"));
  const others = rows.some((r) => r.session !== id);
  // Out of its own ~/Zero folder into a project of zerod's machine (a joined Mac's projects are its own).
  const movable = !worker && !row?.device && ownFolder(conversation?.cwd);
  const projects = useZero((s) => s.projects);
  useEffect(() => {
    if (movable && !projects) zero.projectFolders().catch(() => {});
  }, [movable, projects]);

  // An op from the menu: its failure said in a dialog, as nothing else on the page shows it.
  const act = (what: string, op: string, fields: Record<string, unknown> = {}) => () =>
    zero.call(op, { session: id, ...fields }).catch((e) => fail(`Zero couldn't ${what}: ${errorText(e)}`));
  // Its files go with it: asked first when it has any (the Mac's MoveDialog), moved at once when it has none.
  async function moveTo(project: { path: string; name: string }) {
    const listed = await folder(id, "", true).catch(() => null);
    const files = listed ? listed.entries.filter((e) => e.name !== ".git").length + (listed.more ?? 0) : 1;
    if (!files) return act("move it", "setCwd", { cwd: project.path })();
    ask({ kind: "move", to: { ...project, files } });
  }

  return (
    <>
      <DropdownMenuItem onClick={() => ask({ kind: "rename" })}>
        <Icon name="pen" />
        Rename task
      </DropdownMenuItem>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <Icon name="circle-check" />
          Status
        </DropdownMenuSubTrigger>
        <DropdownMenuContent side="right" align="start" sideOffset={4}>
          {settable.map((s) => {
            // One that wouldn't show now says why on hover: never picked to show nothing.
            const waits = state === s ? null : markWaits(rows, id, s);
            return (
              <DropdownMenuItem key={s} disabled={!!waits} title={waits ?? undefined} data-current={state === s || undefined} className="[&_svg]:text-current!" onClick={act("set its status", "setStatus", { state: s })}>
                <span aria-hidden className="contents">
                  <StateIcon state={s} />
                </span>
                {capital(s)}
                {state === s && <Icon name="check" className="ml-auto" />}
              </DropdownMenuItem>
            );
          })}
        </DropdownMenuContent>
      </DropdownMenuSub>
      {/* Every workspace, the one it is in ticked; another moves it there (a lead's: a worker goes with its lead). */}
      {!worker && !row?.device && workspaces.length > 1 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="layers" />
            Workspace
          </DropdownMenuSubTrigger>
          <DropdownMenuContent side="right" align="start" sideOffset={4} className="max-h-80 max-w-72 overflow-y-auto">
            {workspaces.map((w) => {
              const here = w.id === (row?.workspace ?? own?.workspace ?? "zero");
              return (
                <DropdownMenuItem key={w.id} data-current={here || undefined} onClick={here ? undefined : () => zero.placeInWorkspace(id, w.id).catch((e) => fail(`Zero couldn't move it: ${errorText(e)}`))}>
                  <WorkspaceGlyph glyph={w.glyph} fill="glyph" className="size-4 shrink-0 text-menu-icon" />
                  <span className="truncate">{w.name}</span>
                  {here && <Icon name="check" className="ml-auto" />}
                </DropdownMenuItem>
              );
            })}
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      {worker ? (
        <DropdownMenuItem onClick={act("detach it", "setParent", { args: { parent: null } })}>
          <Icon name="link-slash" />
          Detach from lead
        </DropdownMenuItem>
      ) : (
        leads.length > 0 && (
          <DropdownMenuSub>
            <DropdownMenuSubTrigger>
              <Icon name="unordered-list" />
              Move under
            </DropdownMenuSubTrigger>
            <DropdownMenuContent side="right" align="start" sideOffset={4} className="max-h-80 max-w-72 overflow-y-auto">
              {leads.map((r) => (
                <DropdownMenuItem key={r.session} onClick={act("move it", "setParent", { args: { parent: r.session } })}>
                  <span className="truncate">{r.task}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenuSub>
        )
      )}
      {movable && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="folder" />
            Move to project
          </DropdownMenuSubTrigger>
          <DropdownMenuContent side="right" align="start" sideOffset={4} className="max-h-80 max-w-72 overflow-y-auto">
            {(projects ?? []).map((p) => (
              <DropdownMenuItem key={p.path} onClick={() => moveTo(p)} title={p.path}>
                <Icon name="folder" />
                <span className="truncate">{p.name}</span>
              </DropdownMenuItem>
            ))}
            {!!projects?.length && <DropdownMenuSeparator />}
            <DropdownMenuItem
              onClick={() =>
                zero.addProjectFolder(conversation!.cwd).catch((e) => fail(`Zero couldn't make it a project: ${errorText(e)}`))
              }
            >
              <Icon name="folder-plus" />
              New project from this folder
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      {others && (
        <DropdownMenuItem onClick={() => ask({ kind: "pair" })}>
          <Icon name="link" />
          Work with
        </DropdownMenuItem>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={act("ask it", "notify", { text: statusCheck, from: "zero" })}>
        <Icon name="message-check" />
        Ask for a status update
      </DropdownMenuItem>
      {paused ? (
        <DropdownMenuItem onClick={act("resume it", "unpause", { sessions: [id] })}>
          <Icon name="media-play" />
          Resume
        </DropdownMenuItem>
      ) : (
        <>
          <DropdownMenuItem onClick={act("pause it", "pause", { sessions: [id] })}>
            <Icon name="circle-pause" />
            Pause
          </DropdownMenuItem>
          <DropdownMenuItem onClick={turn ? () => ask({ kind: "restart" }) : act("restart its agent", "restartAgent")}>
            <Icon name="arrow-rotate-clockwise" />
            Restart agent
          </DropdownMenuItem>
        </>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <Icon name="copy" />
          Copy
        </DropdownMenuSubTrigger>
        {/* As the Mac's (TaskCopyMenu), in its order. Its "Copy branch name" is left out: zerod has no op for the branch
            a task's folder is on now. */}
        <DropdownMenuContent side="right" align="start" sideOffset={4}>
          <DropdownMenuItem onClick={() => copy(id)}>
            <Icon name="hashtag" />
            Copy ID
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copy(link)}>
            <Icon name="link" />
            Copy link
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copy(title)}>
            <Icon name="text" />
            Copy title
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copy(titleLink(title, link))}>
            <Icon name="file-link" />
            Copy title as link
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copyLater(texts().then((t) => t.whole(id).then((c) => t.lastAnswer(c.items))), "It has no answer yet to copy.")}>
            <Icon name="quote" />
            Copy last answer
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => copyLater(texts().then((t) => t.whole(id).then((c) => t.markdown(title, c.items))), "")}>
            <Icon name="file-content" />
            Copy conversation as Markdown
          </DropdownMenuItem>
          {ticket && (
            <DropdownMenuItem onClick={() => copy(ticket)}>
              <Icon name="ticket" />
              Copy ticket
            </DropdownMenuItem>
          )}
          <DropdownMenuItem onClick={() => copyLater(texts().then((t) => t.taskPrompt(id, title, row ?? lead?.team?.find((m) => m.session === id), row?.issues)), "")}>
            <Icon name="wand-sparkle" />
            Copy as prompt
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenuSub>
      <ContinueRow id={id} act={act} />
      <DropdownMenuSeparator />
      {!worker && (
        <DropdownMenuItem
          onClick={() => {
            // Its notice at once, saying so; Open waits for the item's id. Home when its page (or a worker's) is the one
            // open, as the task leaves; from a row's menu the page open stays, the notice on it. Still there when zerod
            // answers: the id goes in, or a refusal takes the notice back (the task's row is back already).
            const at = Date.now();
            const here = () => router.state.location.state.savedForLater?.at === at;
            const stays = !goesWith(router.state.location.pathname, id, tasks);
            const say = (saved: { id: string; at: number } | undefined, replace: boolean) =>
              stays
                ? router.navigate({ to: router.state.location.pathname as "/", search: true, hash: true, replace: true, resetScroll: false, state: (s) => ({ ...s, savedForLater: saved }) })
                : navigate({ to: "/", replace, state: saved ? { savedForLater: saved } : {} });
            say({ id: "", at }, false);
            zero.call("saveForLater", { session: id }).then(
              (item) => {
                const later = (item as { id?: string } | null)?.id;
                if (later && here()) say({ id: later, at }, true);
              },
              (e) => {
                if (here()) say(undefined, true);
                zero.fail(`Zero couldn't save it for later: ${errorText(e)}`);
              },
            );
          }}
        >
          <Icon name="bookmark" />
          Save for later
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={() => ask({ kind: "archive" })}>
        <Icon name="archive" />
        Archive
      </DropdownMenuItem>
    </>
  );
}

// The dialogs the items open, apart from them: a menu's rows go as it closes. `back`: where the focus goes after (the ⋯;
// on a row, the browser's default).
function useTaskDialogs(id: string, name: string, workers: number, back?: RefObject<HTMLElement | null>) {
  const [asking, setAsking] = useState<Asking | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const navigate = useNavigate();
  const router = useRouter();
  const moving = asking?.kind === "move" ? asking.to : null;
  const kind = asking?.kind;

  async function confirm(run: () => Promise<unknown>, then?: () => void) {
    setBusy(true);
    setError(null);
    try {
      await run();
      setAsking(null);
      then?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  const close = (open: boolean) => !open && !busy && (setAsking(null), setError(null));
  // Gone from the lists at once (zero.guess), so home at once when its page (or a worker's) is the one open: from a
  // row's menu, the page open stays. Refused, it comes back, and the Rail says why, as this menu may have gone with
  // its row.
  function archive() {
    setAsking(null);
    const leaves = goesWith(router.state.location.pathname, id, zero.state.tasks);
    zero.archive(id).catch((e) => zero.fail(`Zero couldn't archive it: ${errorText(e)}`));
    if (leaves) navigate({ to: "/" });
  }

  const shown = (
    <>
      {kind === "rename" && <NameDialog title="Rename" label="Rename" value={name} finalFocus={back} onClose={() => setAsking(null)} save={async (label) => void zero.rename(id, label).catch((e) => setFailed(`Zero couldn't rename it: ${errorText(e)}`))} />}

      <Dialog open={kind === "archive" || kind === "restart" || kind === "move"} onOpenChange={close}>
        {/* Closed, the focus goes back to `back`: the menu item that opened it is gone. */}
        <DialogContent finalFocus={back} className="w-[min(340px,calc(100vw-2rem))]">
          <div className="flex flex-col gap-1.5">
            {kind === "move" && moving ? (
              <>
                {/* The folder named once, in the title, cut at 2 lines: never a dialog grown by a long name. */}
                <DialogTitle className="line-clamp-2 wrap-anywhere">Move to “{moving.name}”?</DialogTitle>
                <DialogDescription>
                  Its {moving.files === 1 ? "file goes" : `${moving.files} files go`} with it. If a file there has the same name, nothing moves.
                </DialogDescription>
              </>
            ) : kind === "restart" ? (
              <>
                <DialogTitle>Restart agent?</DialogTitle>
                <DialogDescription>Its current turn stops.</DialogDescription>
              </>
            ) : (
              <>
                <DialogTitle className="line-clamp-2 wrap-anywhere">Archive “{name}”?</DialogTitle>
                <DialogDescription>
                  {workers === 0 ? "" : workers === 1 ? "Its worker goes with it. " : `Its ${workers} workers go with it. `}
                  Bring {workers ? "them" : "it"} back from Archived tasks.
                </DialogDescription>
              </>
            )}
          </div>
          {error && (
            <p role="alert" className="text-sm text-red">
              Zero couldn't {kind === "move" ? "move it" : kind === "restart" ? "restart it" : "archive it"}: {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose disabled={busy} className={button}>
              Cancel
            </DialogClose>
            <button
              type="button"
              disabled={busy}
              onClick={() =>
                kind === "move" && moving
                  ? confirm(() => zero.call("setCwd", { session: id, cwd: moving.path }))
                  : kind === "restart"
                    ? confirm(() => zero.call("restartAgent", { session: id }))
                    : archive()
              }
              className={primary}
            >
              {kind === "move" ? "Move" : kind === "restart" ? "Restart" : "Archive"}
            </button>
          </div>
        </DialogContent>
      </Dialog>

      {kind === "pair" && <PairDialog id={id} name={name} finalFocus={back} onClose={() => setAsking(null)} pick={(other) => zero.call("introduce", { session: id, args: { other } })} />}

      <Failed said={failed} back={back} onClose={() => setFailed(null)} />
    </>
  );
  return { ask: setAsking as Ask, fail: setFailed as Fail, shown };
}

/** An op a menu started, refused: said in a dialog, as nothing else on the page shows it. */
export function Failed({ said, back, onClose }: { said: string | null; back?: RefObject<HTMLElement | null>; onClose: () => void }) {
  return (
    <Dialog open={!!said} onOpenChange={(open) => !open && onClose()}>
      <DialogContent finalFocus={back} className="w-[min(340px,calc(100vw-2rem))]">
        <DialogTitle>Something went wrong</DialogTitle>
        <p role="alert" className="text-sm text-muted">
          {said}
        </p>
        <div className="flex justify-end">
          <DialogClose className={primary}>OK</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Two tasks to work together: the other picked, and both told about each other and how to reach it (PairSheet).
function PairDialog({ id, name, finalFocus, onClose, pick }: { id: string; name: string; finalFocus?: RefObject<HTMLElement | null>; onClose: () => void; pick: (other: string) => Promise<unknown> }) {
  const others = useZero((s) => s.rows).filter((r) => r.session !== id);
  const [chosen, setChosen] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  async function go() {
    if (!chosen) return;
    setBusy(true);
    try {
      await pick(chosen);
      onClose();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent finalFocus={finalFocus} className="w-[min(440px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Work with another task</DialogTitle>
          <DialogDescription>{name} and the task you pick each hear about the other and how to reach it, and settle between them what they can.</DialogDescription>
        </div>
        <div role="listbox" aria-label="Tasks" className="-mx-1 flex max-h-64 flex-col gap-0.5 overflow-y-auto px-1">
          {others.map((r) => (
            <button
              key={r.session}
              type="button"
              role="option"
              aria-selected={chosen === r.session}
              onClick={() => setChosen(r.session)}
              className="flex h-9 shrink-0 items-center gap-2 rounded-lg px-2.5 text-left text-sm hover:bg-hover aria-selected:bg-selected md:h-[30px]"
            >
              <span className="min-w-0 flex-1 truncate">{r.task}</span>
              {chosen === r.session && <Icon name="check" className="size-3.5" />}
            </button>
          ))}
        </div>
        {error && (
          <p role="alert" className="text-sm text-red">
            Zero couldn't introduce them: {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <DialogClose disabled={busy} className={button}>
            Cancel
          </DialogClose>
          <button type="button" disabled={!chosen || busy} onClick={go} className={primary}>
            Work together
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
