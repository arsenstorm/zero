import { useNavigate, useRouter } from "@tanstack/react-router";
import { type RefObject, use, useEffect, useRef, useState } from "react";
import { folder } from "../files/ops";
import { goesWith } from "../lib/board";
import { copy, copyLater, titleLink } from "../lib/copy";
import { bytes } from "../lib/details";
import { capital } from "../lib/models";
import {
  lastOpenIn,
  none,
  openIcon,
  openIn,
  openOrder,
  type OpenTarget,
  openTargets,
} from "../lib/open-in";
import {
  type BoardRow,
  type BoardState,
  errorText,
  markWaits,
  nameOf,
  placeOf,
  type Project,
  teamOf,
  useZero,
  zero,
} from "../lib/zero";
import { ContinueRow } from "./InTerminal";
import { leftIcons } from "./LeftRunning";
import { NameDialog } from "./NameDialog";
import { StateIcon } from "./StateIcon";
import type { Ask, Asking, Fail } from "./TaskMenu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { button, primary } from "./ui/look";
import { WorkspaceGlyph } from "./WorkspaceMark";

const USERS_HOME_ZERO = /^\/(?<home>Users|home)\/[^/]+\/Zero\/[^/]+$/u;

// A task's menu's items and the dialogs they open (TaskMenu.tsx has the menus): loaded when a menu first opens, as
// every sidebar row has one and none is open on the first screen.

// The texts that read the conversation, loaded on the click (copyLater waits for them).
const texts = () => import("../lib/copy-task");

// What the agent is asked when the user wants to know where it is: sent as Zero's (TasksSidebar.swift statusCheck).
const statusCheck = `The user asked for a status update.

Where is this task now? Answer in two or three lines, then post the same as a Zero note: \`zero note "<where it is>"\`, with --blocked and --needs "<what you need from the user>" if you're waiting on them, --waiting if on something else, --done if it's finished, --merged once it's merged. Keep the task's state pad current too. Then carry on with what you were doing.`;

// The states the user may set when its agent can't know (the last of it was the user's own work).
const settable: BoardState[] = ["done", "waiting", "blocked"];

// A folder zerod made for a task started without a project: its own, in ~/Zero (Projects.isTaskFolder).
// ponytail: the home read from the path's shape (/Users/x or /home/x); zerod checks it again on setCwd.
const ownFolder = (cwd?: string) => !!cwd && USERS_HOME_ZERO.test(cwd);

// The items, mounted only while a menu is open: a sidebar of rows reads nothing until one is.
export function TaskItems({
  id,
  ask,
  fail,
}: {
  id: string;
  ask: Ask;
  fail: Fail;
}) {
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
  const { paused, state } = standing(id, row, lead);
  const title = row?.task ?? (own ? nameOf(own) : id);
  const link = `${location.origin}/t/${id}`;
  // Its ticket rides on its summary too (zerod sends a task whole but for its items), so a row never opened has it.
  const ticket =
    conversation?.ticket ??
    (own as { ticket?: string | null } | undefined)?.ticket;
  const status = conversation?.status;
  const turn =
    status === "working" || status === "waiting" || status === "starting";
  // Leads it could go under: the other leads of its machine and workspace (a task joins a tree at its lead).
  const leads = worker
    ? []
    : rows.filter(
        (r) =>
          r.session !== id &&
          (r.device ?? null) === (row?.device ?? null) &&
          (r.workspace ?? "zero") === (row?.workspace ?? "zero")
      );
  const others = rows.some((r) => r.session !== id);
  // Out of its own ~/Zero folder into a project of zerod's machine (a joined Mac's projects are its own).
  const movable = !(worker || row?.device) && ownFolder(conversation?.cwd);
  const projects = useZero((s) => s.projects);
  useEffect(() => {
    if (movable && !projects) {
      zero.projectFolders().catch(() => undefined);
    }
  }, [movable, projects]);

  // The branch its folder is on now, read as the menu opens (the Copy menu is a step further in): offered once zerod
  // names one, never for a folder off a repository or a zerod without the op.
  const [branch, setBranch] = useState<string | null>(null);
  useEffect(() => {
    zero.branchNow(id).then(setBranch);
  }, [id]);

  // "Open in": the apps on zerod's machine its folder opens in. A window opens there, so only zerod's own page offers
  // it, never for another Mac's task (as Continue in Terminal). Read before the items draw (lib/open-in.ts).
  const relayed = useZero((s) => s.relayed);
  const places = openOrder(
    use(relayed || row?.device ? none : openTargets(id)),
    lastOpenIn()
  );
  const path = conversation?.cwd ?? own?.cwd;

  // An op from the menu: its failure said in a dialog, as nothing else on the page shows it.
  const act =
    (what: string, op: string, fields: Record<string, unknown> = {}) =>
    () =>
      zero
        .call(op, { session: id, ...fields })
        .catch((e) => fail(`Zero couldn't ${what}: ${errorText(e)}`));
  // Its files go with it: asked first when it has any (the Mac's MoveDialog), moved at once when it has none.
  async function moveTo(project: { path: string; name: string }) {
    const listed = await folder(id, "", true).catch(() => null);
    const files = listed
      ? listed.entries.filter((e) => e.name !== ".git").length +
        (listed.more ?? 0)
      : 1;
    if (!files) {
      return act("move it", "setCwd", { cwd: project.path })();
    }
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
        <DropdownMenuContent align="start" side="right" sideOffset={4}>
          {settable.map((s) => {
            // One that wouldn't show now says why on hover: never picked to show nothing.
            const waits = state === s ? null : markWaits(rows, id, s);
            return (
              <DropdownMenuItem
                className="[&_svg]:text-current!"
                data-current={state === s || undefined}
                disabled={!!waits}
                key={s}
                onClick={act("set its status", "setStatus", { state: s })}
                title={waits ?? undefined}
              >
                <span aria-hidden className="contents">
                  <StateIcon state={s} />
                </span>
                {capital(s)}
                {state === s && <Icon className="ml-auto" name="check" />}
              </DropdownMenuItem>
            );
          })}
        </DropdownMenuContent>
      </DropdownMenuSub>
      {/* Every workspace, the one it is in ticked; another moves it there (a lead's: a worker goes with its lead). */}
      {!(worker || row?.device) && workspaces.length > 1 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="layers" />
            Workspace
          </DropdownMenuSubTrigger>
          <DropdownMenuContent
            align="start"
            className="max-h-80 max-w-72 overflow-y-auto"
            side="right"
            sideOffset={4}
          >
            {workspaces.map((w) => {
              const here =
                w.id === (row?.workspace ?? own?.workspace ?? "zero");
              return (
                <DropdownMenuItem
                  data-current={here || undefined}
                  key={w.id}
                  onClick={
                    here
                      ? undefined
                      : () =>
                          zero
                            .placeInWorkspace(id, w.id)
                            .catch((e) =>
                              fail(`Zero couldn't move it: ${errorText(e)}`)
                            )
                  }
                >
                  <WorkspaceGlyph
                    className="text-menu-icon size-4 shrink-0"
                    fill="glyph"
                    glyph={w.glyph}
                  />
                  <span className="truncate">{w.name}</span>
                  {here && <Icon className="ml-auto" name="check" />}
                </DropdownMenuItem>
              );
            })}
          </DropdownMenuContent>
        </DropdownMenuSub>
      )}
      <LeadItems act={act} leads={leads} worker={worker} />
      {movable ? (
        <ProjectItems
          cwd={conversation?.cwd}
          fail={fail}
          moveTo={moveTo}
          projects={projects}
        />
      ) : null}
      {others && (
        <DropdownMenuItem onClick={() => ask({ kind: "pair" })}>
          <Icon name="link" />
          Work with
        </DropdownMenuItem>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem
        onClick={act("ask it", "notify", { text: statusCheck, from: "zero" })}
      >
        <Icon name="message-check" />
        Ask for a status update
      </DropdownMenuItem>
      <RunItems act={act} ask={ask} id={id} paused={paused} turn={turn} />
      <DropdownMenuSeparator />
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <Icon name="copy" />
          Copy
        </DropdownMenuSubTrigger>
        {/* As the Mac's (TaskCopyMenu), in its order. */}
        <DropdownMenuContent align="start" side="right" sideOffset={4}>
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
          <DropdownMenuItem
            onClick={() =>
              copyLater(
                texts().then((t) =>
                  t.whole(id).then((c) => t.lastAnswer(c.items))
                ),
                "It has no answer yet to copy."
              )
            }
          >
            <Icon name="quote" />
            Copy last answer
          </DropdownMenuItem>
          <DropdownMenuItem
            onClick={() =>
              copyLater(
                texts().then((t) =>
                  t.whole(id).then((c) => t.markdown(title, c.items))
                ),
                ""
              )
            }
          >
            <Icon name="file-content" />
            Copy conversation as Markdown
          </DropdownMenuItem>
          {ticket ? (
            <DropdownMenuItem onClick={() => copy(ticket)}>
              <Icon name="ticket" />
              Copy ticket
            </DropdownMenuItem>
          ) : null}
          {branch ? (
            <DropdownMenuItem onClick={() => copy(branch)}>
              <Icon name="code-branch" />
              Copy branch name
            </DropdownMenuItem>
          ) : null}
          <DropdownMenuItem
            onClick={() =>
              copyLater(
                texts().then((t) =>
                  t.taskPrompt(
                    id,
                    title,
                    row ?? lead?.team?.find((m) => m.session === id),
                    row?.issues
                  )
                ),
                ""
              )
            }
          >
            <Icon name="wand-sparkle" />
            Copy as prompt
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenuSub>
      <OpenInItems fail={fail} id={id} path={path} places={places} />
      <ContinueRow act={act} id={id} />
      <DropdownMenuSeparator />
      {!worker && (
        <DropdownMenuItem
          onClick={() => {
            // Its notice at once, saying so; Open waits for the item's id. Home when its page (or a worker's) is the one
            // open, as the task leaves; from a row's menu the page open stays, the notice on it. Still there when zerod
            // answers: the id goes in, or a refusal takes the notice back (the task's row is back already).
            const at = Date.now();
            const here = () =>
              router.state.location.state.savedForLater?.at === at;
            const stays = !goesWith(router.state.location.pathname, id, tasks);
            const say = (
              saved: { id: string; at: number } | undefined,
              replace: boolean
            ) =>
              stays
                ? router.navigate({
                    to: router.state.location.pathname as "/",
                    search: true,
                    hash: true,
                    replace: true,
                    resetScroll: false,
                    state: (s) => ({ ...s, savedForLater: saved }),
                  })
                : navigate({
                    to: "/",
                    replace,
                    state: saved ? { savedForLater: saved } : {},
                  });
            say({ id: "", at }, false);
            zero.call("saveForLater", { session: id }).then(
              (item) => {
                const later = (item as { id?: string } | null)?.id;
                if (later && here()) {
                  say({ id: later, at }, true);
                }
              },
              (e) => {
                if (here()) {
                  say(undefined, true);
                }
                zero.fail(`Zero couldn't save it for later: ${errorText(e)}`);
              }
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

type Act = (
  what: string,
  op: string,
  fields?: Record<string, unknown>
) => () => unknown;

// Paused by the user: its own state on its row, or a worker's on its lead's. And the state it shows.
function standing(id: string, row?: BoardRow, lead?: BoardRow) {
  if (row) {
    return { paused: row.own === "paused", state: row.own ?? row.state };
  }
  const state = lead?.team?.find((m) => m.session === id)?.state;
  return { paused: state === "paused", state };
}

// A worker detaches from its lead; a lead goes under another, where there is one.
function LeadItems({
  worker,
  leads,
  act,
}: {
  worker: boolean;
  leads: BoardRow[];
  act: Act;
}) {
  if (worker) {
    return (
      <DropdownMenuItem
        onClick={act("detach it", "setParent", { args: { parent: null } })}
      >
        <Icon name="link-slash" />
        Detach from lead
      </DropdownMenuItem>
    );
  }
  if (leads.length === 0) {
    return null;
  }
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>
        <Icon name="unordered-list" />
        Move under
      </DropdownMenuSubTrigger>
      <DropdownMenuContent
        align="start"
        className="max-h-80 max-w-72 overflow-y-auto"
        side="right"
        sideOffset={4}
      >
        {leads.map((r) => (
          <DropdownMenuItem
            key={r.session}
            onClick={act("move it", "setParent", {
              args: { parent: r.session },
            })}
          >
            <span className="truncate">{r.task}</span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenuSub>
  );
}

// Its own folder into one of the projects, or made a project itself.
function ProjectItems({
  projects,
  cwd,
  moveTo,
  fail,
}: {
  projects?: Project[];
  cwd?: string;
  moveTo: (project: Project) => unknown;
  fail: Fail;
}) {
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>
        <Icon name="folder" />
        Move to project
      </DropdownMenuSubTrigger>
      <DropdownMenuContent
        align="start"
        className="max-h-80 max-w-72 overflow-y-auto"
        side="right"
        sideOffset={4}
      >
        {(projects ?? []).map((p) => (
          <DropdownMenuItem
            key={p.path}
            onClick={() => moveTo(p)}
            title={p.path}
          >
            <Icon name="folder" />
            <span className="truncate">{p.name}</span>
          </DropdownMenuItem>
        ))}
        {!!projects?.length && <DropdownMenuSeparator />}
        <DropdownMenuItem
          onClick={() =>
            cwd !== undefined &&
            zero
              .addProjectFolder(cwd)
              .catch((e) =>
                fail(`Zero couldn't make it a project: ${errorText(e)}`)
              )
          }
        >
          <Icon name="folder-plus" />
          New project from this folder
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenuSub>
  );
}

// Paused: Resume. Else Pause, and Restart agent (asked first during a turn).
function RunItems({
  id,
  paused,
  turn,
  act,
  ask,
}: {
  id: string;
  paused: boolean;
  turn: boolean;
  act: Act;
  ask: Ask;
}) {
  if (paused) {
    return (
      <DropdownMenuItem
        onClick={act("resume it", "unpause", { sessions: [id] })}
      >
        <Icon name="media-play" />
        Resume
      </DropdownMenuItem>
    );
  }
  return (
    <>
      <DropdownMenuItem onClick={act("pause it", "pause", { sessions: [id] })}>
        <Icon name="circle-pause" />
        Pause
      </DropdownMenuItem>
      <DropdownMenuItem
        onClick={
          turn
            ? () => ask({ kind: "restart" })
            : act("restart its agent", "restartAgent")
        }
      >
        <Icon name="arrow-rotate-clockwise" />
        Restart agent
      </DropdownMenuItem>
    </>
  );
}

// The apps on zerod's machine its folder opens in, and its path to copy.
function OpenInItems({
  id,
  places,
  path,
  fail,
}: {
  id: string;
  places: OpenTarget[];
  path?: string;
  fail: Fail;
}) {
  if (places.length === 0) {
    return null;
  }
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>
        <Icon name="folder" />
        Open in
      </DropdownMenuSubTrigger>
      <DropdownMenuContent align="start" side="right" sideOffset={4}>
        {places.map((t) => (
          <DropdownMenuItem
            key={t.id}
            onClick={() =>
              openIn(id, t).catch((e) =>
                fail(`Zero couldn't open it in ${t.name}: ${errorText(e)}`)
              )
            }
          >
            <Icon name={openIcon[t.kind]} />
            {t.name}
          </DropdownMenuItem>
        ))}
        {path ? (
          <DropdownMenuItem onClick={() => copy(path)}>
            <Icon name="copy" />
            Copy path
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenuSub>
  );
}

const verbLabels = { archive: "Archive", move: "Move", restart: "Restart" };

// What the confirming dialog asks: moving to a folder, restarting the agent, else archiving with its workers.
function ConfirmText({
  moving,
  restart,
  name,
  workers,
}: {
  moving: Extract<Asking, { kind: "move" }>["to"] | null;
  restart: boolean;
  name: string;
  workers: number;
}) {
  if (moving) {
    return (
      <>
        {/* The folder named once, in the title, cut at 2 lines: never a dialog grown by a long name. */}
        <DialogTitle className="line-clamp-2 wrap-anywhere">
          Move to “{moving.name}”?
        </DialogTitle>
        <DialogDescription>
          Its {moving.files === 1 ? "file goes" : `${moving.files} files go`}{" "}
          with it. If a file there has the same name, nothing moves.
        </DialogDescription>
      </>
    );
  }
  if (restart) {
    return (
      <>
        <DialogTitle>Restart agent?</DialogTitle>
        <DialogDescription>Its current turn stops.</DialogDescription>
      </>
    );
  }
  let goes = "";
  if (workers === 1) {
    goes = "Its worker goes with it. ";
  } else if (workers > 1) {
    goes = `Its ${workers} workers go with it. `;
  }
  return (
    <>
      <DialogTitle className="line-clamp-2 wrap-anywhere">
        Archive “{name}”?
      </DialogTitle>
      <DialogDescription>
        {goes}
        Bring {workers ? "them" : "it"} back from Archived tasks.
      </DialogDescription>
    </>
  );
}

// The dialogs the items open, apart from them: a menu's rows go as it closes. `back`: where the focus goes after (the ⋯;
// on a row, the browser's default). Mounted while one is asked for.
export function TaskDialogs({
  id,
  name,
  workers,
  back,
  asking,
  setAsking,
  fail,
}: {
  id: string;
  name: string;
  workers: number;
  back?: RefObject<HTMLElement | null>;
  asking: Asking;
  setAsking: (asking: Asking | null) => void;
  fail: Fail;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const navigate = useNavigate();
  const router = useRouter();
  // What the task and its workers left running (zerod's left.rs), asked about as it's archived.
  const all = useZero((s) => s.left);
  const tasks = useZero((s) => s.tasks);
  const left =
    asking.kind === "archive"
      ? [id, ...teamOf(tasks, id).map((t) => t.id)].flatMap((session) =>
          all?.[session]?.things.length
            ? [[session, all[session]] as const]
            : []
        )
      : [];
  const [stopLeft, setStopLeft] = useState(true);
  // Opened on Cancel, as before the box was there: Return never ticks or archives unasked.
  const cancel = useRef<HTMLButtonElement>(null);
  const moving = asking.kind === "move" ? asking.to : null;
  const { kind } = asking;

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
  const close = (open: boolean) => {
    if (!(open || busy)) {
      setAsking(null);
      setError(null);
    }
  };
  // Gone from the lists at once (zero.guess), so home at once when its page (or a worker's) is the one open: from a
  // row's menu, the page open stays. Refused, it comes back, and the Rail says why, as this menu may have gone with
  // its row.
  function archive() {
    setAsking(null);
    const leaves = goesWith(
      router.state.location.pathname,
      id,
      zero.state.tasks
    );
    // What it and its workers left running is stopped first, unless unticked (the Mac's ArchiveDialog).
    const stopping = stopLeft ? left.map(([session]) => session) : [];
    Promise.all(stopping.map((session) => zero.call("stopLeft", { session })))
      .then(() => zero.archive(id))
      .catch((e) => zero.fail(`Zero couldn't archive it: ${errorText(e)}`));
    if (leaves) {
      navigate({ to: "/" });
    }
  }

  // The dialog's one action: a move, a restart, else archiving.
  let verb: keyof typeof verbLabels = "archive";
  if (kind === "move") {
    verb = "move";
  } else if (kind === "restart") {
    verb = "restart";
  }
  function act() {
    if (kind === "move" && moving) {
      return confirm(() =>
        zero.call("setCwd", { session: id, cwd: moving.path })
      );
    }
    if (kind === "restart") {
      return confirm(() => zero.call("restartAgent", { session: id }));
    }
    return archive();
  }

  return (
    <>
      {kind === "rename" && (
        <NameDialog
          finalFocus={back}
          label="Rename"
          onClose={() => setAsking(null)}
          save={(label) => {
            zero
              .rename(id, label)
              .catch((e) => fail(`Zero couldn't rename it: ${errorText(e)}`));
          }}
          title="Rename"
          value={name}
        />
      )}

      <Dialog
        onOpenChange={close}
        open={kind === "archive" || kind === "restart" || kind === "move"}
      >
        {/* Closed, the focus goes back to `back`: the menu item that opened it is gone. */}
        <DialogContent
          className="w-[min(340px,calc(100vw-2rem))]"
          finalFocus={back}
          initialFocus={cancel}
        >
          <div className="flex flex-col gap-1.5">
            <ConfirmText
              moving={kind === "move" ? moving : null}
              name={name}
              restart={kind === "restart"}
              workers={workers}
            />
          </div>
          {left.length > 0 && (
            <div className="flex flex-col gap-1.5 text-[13px]">
              <label className="flex min-h-6 items-center gap-2">
                <input
                  checked={stopLeft}
                  className="accent-knob size-4 shrink-0"
                  onChange={(e) => setStopLeft(e.target.checked)}
                  type="checkbox"
                />
                Stop what {left.length > 1 ? "they" : "it"} left running too
              </label>
              <ul className="text-muted flex flex-col gap-1 pl-6 text-[12px]">
                {left
                  .flatMap(([, l]) => l.things)
                  .map((t) => (
                    <li className="flex items-center gap-1.5" key={t.id}>
                      <Icon
                        className="size-3.5 shrink-0"
                        name={leftIcons[t.kind]}
                      />
                      <span className="min-w-0 flex-1 truncate" title={t.name}>
                        {t.name || "A process"}
                      </span>
                      {t.memory > 0 && (
                        <span className="shrink-0 tabular-nums">
                          {bytes(t.memory)}
                        </span>
                      )}
                    </li>
                  ))}
              </ul>
            </div>
          )}
          {error ? (
            <p className="text-red text-sm" role="alert">
              Zero couldn't {verb} it: {error}
            </p>
          ) : null}
          <div className="flex justify-end gap-2">
            <DialogClose className={button} disabled={busy} ref={cancel}>
              Cancel
            </DialogClose>
            <button
              className={primary}
              disabled={busy}
              onClick={act}
              type="button"
            >
              {verbLabels[verb]}
            </button>
          </div>
        </DialogContent>
      </Dialog>

      {kind === "pair" && (
        <PairDialog
          finalFocus={back}
          id={id}
          name={name}
          onClose={() => setAsking(null)}
          pick={(other) =>
            zero.call("introduce", { session: id, args: { other } })
          }
        />
      )}
    </>
  );
}

// Two tasks to work together: the other picked, and both told about each other and how to reach it (PairSheet).
function PairDialog({
  id,
  name,
  finalFocus,
  onClose,
  pick,
}: {
  id: string;
  name: string;
  finalFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
  pick: (other: string) => Promise<unknown>;
}) {
  const others = useZero((s) => s.rows).filter((r) => r.session !== id);
  const [chosen, setChosen] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  async function go() {
    if (!chosen) {
      return;
    }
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
    <Dialog onOpenChange={(open) => !(open || busy) && onClose()} open>
      <DialogContent
        className="w-[min(440px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Work with another task</DialogTitle>
          <DialogDescription>
            {name} and the task you pick each hear about the other and how to
            reach it, and settle between them what they can.
          </DialogDescription>
        </div>
        <div
          aria-label="Tasks"
          className="-mx-1 flex max-h-64 flex-col gap-0.5 overflow-y-auto px-1"
          role="listbox"
        >
          {others.map((r) => (
            <button
              aria-selected={chosen === r.session}
              className="hover:bg-hover aria-selected:bg-selected flex h-9 shrink-0 items-center gap-2 rounded-lg px-2.5 text-left text-sm md:h-[30px]"
              key={r.session}
              onClick={() => setChosen(r.session)}
              role="option"
              type="button"
            >
              <span className="min-w-0 flex-1 truncate">{r.task}</span>
              {chosen === r.session && (
                <Icon className="size-3.5" name="check" />
              )}
            </button>
          ))}
        </div>
        {error ? (
          <p className="text-red text-sm" role="alert">
            Zero couldn't introduce them: {error}
          </p>
        ) : null}
        <div className="flex justify-end gap-2">
          <DialogClose className={button} disabled={busy}>
            Cancel
          </DialogClose>
          <button
            className={primary}
            disabled={!chosen || busy}
            onClick={go}
            type="button"
          >
            Work together
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
