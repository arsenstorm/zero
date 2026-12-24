import { useNavigate, useRouter } from "@tanstack/react-router";
import {
  type ChangeEvent,
  memo,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { folder } from "../files/ops";
import { goesWith } from "../lib/board";
import { copy, copyLater, titleLink } from "../lib/copy";
import { bytes } from "../lib/details";
import { capital } from "../lib/models";
import {
  awayLine,
  type Mirrored,
  machineName,
  machines,
  moveTargets,
  openMoved,
  startMachines,
  useMacNames,
} from "../lib/network";
import {
  lastOpenIn,
  type OpenTarget,
  openIcon,
  openIn,
  openOrder,
  openTargets,
  targetsNow,
} from "../lib/open-in";
import { pairable } from "../lib/order";
import { taskHref, taskTo } from "../lib/task-url";
import {
  type BoardRow,
  type BoardState,
  errorText,
  markWaits,
  nameOf,
  type Project,
  placeOf,
  type Summary,
  teamOf,
  useZero,
  zero,
} from "../lib/zero";
import { FolderBrowser } from "./folder-browser";
import { ContinueRow } from "./in-terminal";
import { leftIcons } from "./left-running";
import { NameDialog } from "./name-dialog";
import { StateIcon } from "./state-icon";
import type { Ask, Asking, Fail } from "./task-menu";
import { useTheirProjects } from "./their-projects";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  ShareItem,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { button, primary, textAction } from "./ui/look";
import { WorkspaceGlyph } from "./workspace-mark";

// "Open in" drawn at once from what's known (lib/open-in.ts targetsNow), the task's own list taking its place when
// zerod answers: the menu never waits on it. Another machine's task opens here over SSH: its first answer takes up to
// 3 s, said pending meanwhile (`asking`).
function useTargets(id: string, machine?: string | null) {
  const [targets, setTargets] = useState<OpenTarget[]>(() =>
    targetsNow(id, machine)
  );
  const [asking, setAsking] = useState(!!machine && targets.length === 0);
  useEffect(() => {
    let live = true;
    openTargets(id, machine ? 3000 : 300, machine).then((list) => {
      if (live) {
        setAsking(false);
        if (list.length) {
          setTargets(list);
        }
      }
    });
    return () => {
      live = false;
    };
  }, [id, machine]);
  return { targets, asking };
}

const USERS_HOME_ZERO = /^\/(?<home>Users|home)\/[^/]+\/Zero\/[^/]+$/u;

// A task's menu's items and the dialogs they open (task-menu.tsx has the menus): loaded when a menu first opens, as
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

// Out of its own ~/Zero folder into a project of its machine: another machine's, as its zerod lists them (offered once
// it lists some). Null when not offered; `list` undefined while this machine's are read.
function useMoveTo(movable: boolean, device: string | null | undefined) {
  const ours = useZero((s) => s.projects);
  const theirs = useTheirProjects(movable ? (device ?? null) : null);
  useEffect(() => {
    if (movable && !(device || ours)) {
      zero.projectFolders().catch(() => undefined);
    }
  }, [movable, device, ours]);
  if (!movable || (device && !theirs?.length)) {
    return null;
  }
  return { list: device ? (theirs ?? undefined) : ours };
}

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
  const link = `${location.origin}${taskHref(id)}`;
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
  // Machines it could move to, with its workers (zerod's moving.rs): a lead's; another machine's lead also here.
  const macs = useLinkedMacs(!worker, row?.device);
  const projects = useMoveTo(
    !worker && ownFolder(conversation?.cwd),
    row?.device
  );

  // The branch its folder is on now, read as the menu opens (the Copy menu is a step further in): offered once zerod
  // names one, never for a folder off a repository or a zerod without the op.
  const [branch, setBranch] = useState<string | null>(null);
  useEffect(() => {
    zero.branchNow(id).then(setBranch);
  }, [id]);

  // "Open in": the apps on zerod's machine its folder opens in; another machine's task's over SSH (as Continue in
  // Terminal). A window opens there: through the relay, it says so. Read before the items draw (lib/open-in.ts).
  const away = useZero((s) => s.relayed) ?? false;

  const open = useTargets(id, row?.device);
  const places = openOrder(open.targets, lastOpenIn());
  const path = conversation?.cwd ?? own?.cwd;

  // An op from the menu: its failure said in a dialog, as nothing else on the page shows it.
  const act = useCallback(
    (what: string, op: string, fields: Record<string, unknown> = {}) =>
      () =>
        zero
          .call(op, { session: id, ...fields })
          .catch((e) => fail(`Zero couldn't ${what}: ${errorText(e)}`)),
    [id, fail]
  );
  // Its files go with it: asked first when it has any (the Mac's MoveDialog), moved at once when it has none.
  const moveTo = useCallback(
    async (project: { path: string; name: string }) => {
      const listed = await folder(id, "", true).catch(() => null);
      const files = listed
        ? listed.entries.filter((e) => e.name !== ".git").length +
          (listed.more ?? 0)
        : 1;
      if (!files) {
        return act("move it", "setCwd", { cwd: project.path })();
      }
      ask({ kind: "move", to: { ...project, files } });
    },
    [id, act, ask]
  );
  const rename = useCallback(() => ask({ kind: "rename" }), [ask]);
  const pair = useCallback(() => ask({ kind: "pair" }), [ask]);
  const archive = useCallback(() => ask({ kind: "archive" }), [ask]);
  const copyId = useCallback(() => copy(id), [id]);
  const copyLink = useCallback(() => copy(link), [link]);
  const copyTitle = useCallback(() => copy(title), [title]);
  const copyTitleLink = useCallback(
    () => copy(titleLink(title, link)),
    [title, link]
  );
  const copyAnswer = useCallback(
    () =>
      copyLater(
        texts().then((t) => t.whole(id).then((c) => t.lastAnswer(c.items))),
        "It has no answer yet to copy."
      ),
    [id]
  );
  const copyMarkdown = useCallback(
    () =>
      copyLater(
        texts().then((t) =>
          t.whole(id).then((c) => t.markdown(title, c.items))
        ),
        ""
      ),
    [id, title]
  );
  const copyTicket = useCallback(() => ticket && copy(ticket), [ticket]);
  const copyBranch = useCallback(() => branch && copy(branch), [branch]);
  const copyPrompt = useCallback(
    () =>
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
      ),
    [id, title, row, lead]
  );
  const saveForLater = useCallback(() => {
    // Its notice at once, saying so; Open waits for the item's id. Home when its page (or a worker's) is the one
    // open, as the task leaves; from a row's menu the page open stays, the notice on it. Still there when zerod
    // answers: the id goes in, or a refusal takes the notice back (the task's row is back already).
    const at = Date.now();
    const here = () => router.state.location.state.savedForLater?.at === at;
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
  }, [router, navigate, id, tasks]);

  return (
    <>
      <RunsOn device={row?.device ?? (own as Mirrored | undefined)?.device} />
      <DropdownMenuItem onClick={rename}>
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
          <SubMenu>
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
          </SubMenu>
        </DropdownMenuSub>
      )}
      <LeadItems act={act} leads={leads} worker={worker} />
      {projects ? (
        <ProjectItems
          // Made a project of this machine's: never another machine's folder.
          cwd={row?.device ? undefined : conversation?.cwd}
          fail={fail}
          moveTo={moveTo}
          projects={projects.list}
        />
      ) : null}
      {macs.length > 0 && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="monitor" />
            Move to machine
          </DropdownMenuSubTrigger>
          <SubMenu>
            {macs.map((m) => (
              <MachineItem ask={ask} key={m.key} machine={m} />
            ))}
          </SubMenu>
        </DropdownMenuSub>
      )}
      {others && (
        <DropdownMenuItem onClick={pair}>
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
          <DropdownMenuItem onClick={copyId}>
            <Icon name="hashtag" />
            Copy ID
          </DropdownMenuItem>
          <DropdownMenuItem onClick={copyLink}>
            <Icon name="link" />
            Copy link
          </DropdownMenuItem>
          <DropdownMenuItem onClick={copyTitle}>
            <Icon name="text" />
            Copy title
          </DropdownMenuItem>
          <DropdownMenuItem onClick={copyTitleLink}>
            <Icon name="file-link" />
            Copy title as link
          </DropdownMenuItem>
          <DropdownMenuItem onClick={copyAnswer}>
            <Icon name="quote" />
            Copy last answer
          </DropdownMenuItem>
          <DropdownMenuItem onClick={copyMarkdown}>
            <Icon name="file-content" />
            Copy conversation as Markdown
          </DropdownMenuItem>
          {ticket ? (
            <DropdownMenuItem onClick={copyTicket}>
              <Icon name="ticket" />
              Copy ticket
            </DropdownMenuItem>
          ) : null}
          {branch ? (
            <DropdownMenuItem onClick={copyBranch}>
              <Icon name="code-branch" />
              Copy branch name
            </DropdownMenuItem>
          ) : null}
          <DropdownMenuItem onClick={copyPrompt}>
            <Icon name="wand-sparkle" />
            Copy as prompt
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenuSub>
      <ShareItem text={title} url={link} />
      <OpenInItems
        asking={open.asking}
        away={away}
        fail={fail}
        id={id}
        path={path}
        places={places}
      />
      <ContinueRow act={act} id={id} />
      <DropdownMenuSeparator />
      {!worker && (
        <DropdownMenuItem onClick={saveForLater}>
          <Icon name="bookmark" />
          Save for later
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={archive}>
        <Icon name="archive" />
        Archive
      </DropdownMenuItem>
    </>
  );
}

// Where a task runs, atop its menu once another machine is linked (the list has no machine headings): its machine by
// name, away or paused said after it; this one's "this machine" (through the relay, Zero's).
function RunsOn({ device }: { device?: string | null }) {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const relayed = useZero((s) => s.relayed) ?? false;
  const names = useMacNames();
  const mac = device
    ? machines(rows, tasks, names).find((m) => m.key === device)
    : undefined;
  const offline = mac ? awayLine(mac) : null;
  let where: string | null = null;
  if (device) {
    where = machineName(device, names);
  } else if (tasks.some((t) => (t as Summary & Mirrored).device)) {
    where = relayed ? "Zero's machine" : "this machine";
  }
  if (!where) {
    return null;
  }
  return (
    <>
      <p className="text-muted truncate px-2 pt-1 pb-1.5 text-xs font-medium">
        Runs on {where}
        {offline ? ` · ${offline}` : ""}
      </p>
      <DropdownMenuSeparator />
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
      <SubMenu>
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
      </SubMenu>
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
  const makeProject = useCallback(
    () =>
      cwd !== undefined &&
      zero
        .addProjectFolder(cwd)
        .catch((e) => fail(`Zero couldn't make it a project: ${errorText(e)}`)),
    [cwd, fail]
  );
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>
        <Icon name="folder" />
        Move to project
      </DropdownMenuSubTrigger>
      <SubMenu>
        {(projects ?? []).map((p) => (
          <ProjectItem key={p.path} moveTo={moveTo} project={p} />
        ))}
        {cwd === undefined ? null : (
          <>
            {!!projects?.length && <DropdownMenuSeparator />}
            <DropdownMenuItem onClick={makeProject}>
              <Icon name="folder-plus" />
              New project from this folder
            </DropdownMenuItem>
          </>
        )}
      </SubMenu>
    </DropdownMenuSub>
  );
}

function ProjectItem({
  project,
  moveTo,
}: {
  project: Project;
  moveTo: (project: Project) => unknown;
}) {
  const move = useCallback(() => moveTo(project), [moveTo, project]);
  return (
    <DropdownMenuItem onClick={move} title={project.path}>
      <Icon name="folder" />
      <span className="truncate">{project.name}</span>
    </DropdownMenuItem>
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
  away,
  asking,
}: {
  asking: boolean;
  away: boolean;
  id: string;
  places: OpenTarget[];
  path?: string;
  fail: Fail;
}) {
  const copyPath = useCallback(() => path && copy(path), [path]);
  if (places.length === 0) {
    return asking ? (
      <DropdownMenuItem disabled>
        <Icon name="folder" />
        Open in…
      </DropdownMenuItem>
    ) : null;
  }
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>
        <Icon name="folder" />
        {away ? "Open on Zero's machine" : "Open in"}
      </DropdownMenuSubTrigger>
      <DropdownMenuContent align="start" side="right" sideOffset={4}>
        {places.map((t) => (
          <OpenInItem fail={fail} id={id} key={t.id} target={t} />
        ))}
        {path ? (
          <DropdownMenuItem onClick={copyPath}>
            <Icon name="copy" />
            Copy path
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenuSub>
  );
}

function OpenInItem({
  id,
  target: t,
  fail,
}: {
  id: string;
  target: OpenTarget;
  fail: Fail;
}) {
  // Copy SSH command: its command to the clipboard, no op.
  const open = useCallback(
    () =>
      t.kind === "copy"
        ? copy(t.command ?? "")
        : openIn(id, t).catch((e) =>
            fail(`Zero couldn't open it in ${t.name}: ${errorText(e)}`)
          ),
    [id, t, fail]
  );
  return (
    <DropdownMenuItem onClick={open}>
      <Icon name={openIcon[t.kind]} />
      {t.name}
    </DropdownMenuItem>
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
  const cancel = useRef<HTMLButtonElement | null>(null);
  const moving = asking.kind === "move" ? asking.to : null;
  const { kind } = asking;

  const confirm = useCallback(
    async (run: () => Promise<unknown>, then?: () => void) => {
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
    },
    [setAsking]
  );
  const close = useCallback(
    (open: boolean) => {
      if (!(open || busy)) {
        setAsking(null);
        setError(null);
      }
    },
    [busy, setAsking]
  );
  // Gone from the lists at once (zero.guess), so home at once when its page (or a worker's) is the one open: from a
  // row's menu, the page open stays. Refused, it comes back, and the Rail says why, as this menu may have gone with
  // its row.
  const archive = useCallback(() => {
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
  }, [setAsking, router, id, stopLeft, left, navigate]);

  // The dialog's one action: a move, a restart, else archiving.
  let verb: keyof typeof verbLabels = "archive";
  if (kind === "move") {
    verb = "move";
  } else if (kind === "restart") {
    verb = "restart";
  }
  const act = useCallback(() => {
    if (kind === "move" && moving) {
      return confirm(() =>
        zero.call("setCwd", { session: id, cwd: moving.path })
      );
    }
    if (kind === "restart") {
      return confirm(() => zero.call("restartAgent", { session: id }));
    }
    return archive();
  }, [kind, moving, id, confirm, archive]);
  const closeAsk = useCallback(() => setAsking(null), [setAsking]);
  const rename = useCallback(
    (label: string) => {
      zero
        .rename(id, label)
        .catch((e) => fail(`Zero couldn't rename it: ${errorText(e)}`));
    },
    [id, fail]
  );
  const stopToo = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setStopLeft(e.target.checked),
    []
  );
  const introduce = useCallback(
    (other: string) => zero.call("introduce", { session: id, args: { other } }),
    [id]
  );

  return (
    <>
      {kind === "rename" && (
        <NameDialog
          finalFocus={back}
          label="Rename"
          onClose={closeAsk}
          save={rename}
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
                  onChange={stopToo}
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
          <DialogFooter>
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
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {asking.kind === "machine" && (
        <MoveToMachine
          cwd={
            zero.state.conversations[id]?.cwd ??
            tasks.find((t) => t.id === id)?.cwd ??
            ""
          }
          finalFocus={back}
          from={zero.state.rows.find((r) => r.session === id)?.device}
          id={id}
          name={name}
          onClose={closeAsk}
          to={asking.to}
          workers={workers}
        />
      )}
      {kind === "pair" && (
        <PairDialog
          finalFocus={back}
          id={id}
          name={name}
          onClose={closeAsk}
          pick={introduce}
        />
      )}
    </>
  );
}

// A linked Mac in Move to machine: picked, the move is asked about first; one offline is there, greyed, saying since
// when.
function MachineItem({
  machine: m,
  ask,
}: {
  machine: { key: string; name: string; off: string | null };
  ask: Ask;
}) {
  const pick = useCallback(
    () => ask({ kind: "machine", to: { key: m.key, name: m.name } }),
    [ask, m.key, m.name]
  );
  return (
    <DropdownMenuItem
      disabled={!!m.off}
      onClick={pick}
      title={m.off ?? undefined}
    >
      <span className="truncate">{m.name}</span>
    </DropdownMenuItem>
  );
}

// The machines a task may move to (lib/network.ts moveTargets), by name; one offline says since when (read once, if not
// yet).
function useLinkedMacs(wanted: boolean, device?: string | null) {
  const devices = useZero((s) => s.devices);
  useEffect(() => {
    if (wanted && !zero.state.devices) {
      zero.loadDevices().catch(() => undefined);
    }
  }, [wanted]);
  return wanted ? moveTargets(startMachines(devices ?? []), device) : [];
}

// A task and its workers to another Mac, nothing typed: the folders that go, ticked (zerod's suggestion: the
// repositories it worked in, with their sizes; else its own folder), more added by browsing this machine, and where
// they land, browsed on that one (else the same place under its home folder). zerod's refusals are shown as they come.
// Another machine's task (`from`): its folders are browsed there, and "here" is this machine.
function MoveToMachine({
  id,
  name,
  cwd,
  to,
  from,
  workers,
  finalFocus,
  onClose,
}: {
  from?: string | null;
  id: string;
  name: string;
  cwd: string;
  to: { key: string; name: string };
  workers: number;
  finalFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const router = useRouter();
  const [folders, setFolders] = useState<MoveFolder[] | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const [browsing, setBrowsing] = useState<"add" | "path" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const back = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    let live = true;
    suggestedFolders(id, cwd).then((got) => live && setFolders(got));
    return () => {
      live = false;
    };
  }, [id, cwd]);
  const flip = useCallback(
    (at: string) =>
      setFolders((all) =>
        (all ?? []).map((f) => (f.path === at ? { ...f, on: !f.on } : f))
      ),
    []
  );
  const added = useCallback(
    (at: string) =>
      setFolders((all) => [
        ...(all ?? []).filter((f) => f.path !== at),
        { path: at, on: true },
      ]),
    []
  );
  const addOne = useCallback(() => setBrowsing("add"), []);
  const choosePath = useCallback(() => setBrowsing("path"), []);
  const samePlace = useCallback(() => setPath(null), []);
  const browse = useCallback(
    (opening: boolean) => !opening && setBrowsing(null),
    []
  );
  const ticked = (folders ?? []).filter((f) => f.on).map((f) => f.path);
  // This machine: zerod's "here", browsed and opened as this machine's.
  const onto = to.key === "here" ? undefined : to.key;
  const go = useCallback(async () => {
    setBusy(true);
    setError(null);
    const open = goesWith(router.state.location.pathname, id, zero.state.tasks);
    try {
      const moved = (await zero.call("move", {
        session: id,
        // The folder they go in, one folder or several (`into`): the CLI's --path is the one folder itself.
        args: { to: to.key, folders: ticked, ...(path ? { into: path } : {}) },
      })) as { session?: string } | null;
      onClose();
      if (open && moved?.session) {
        openMoved({ session: moved.session, device: onto ?? null }, (there) =>
          router.navigate(taskTo(there))
        );
      }
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }, [router, id, ticked, path, to.key, onto, onClose]);
  const openChange = useCallback(
    (open: boolean) => !(open || busy) && onClose(),
    [busy, onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="w-[min(440px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle>
            Move {name} to {to.name}?
          </DialogTitle>
          <DialogDescription>
            {workers
              ? `It and its ${workers} worker${workers === 1 ? "" : "s"} carry on there.`
              : "It carries on there."}{" "}
            The folders ticked are copied over; here they stay as they are.
          </DialogDescription>
        </div>
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-sm font-medium">Folders</legend>
          <ul className="border-menu-stroke flex max-h-48 min-h-11 flex-col overflow-y-auto overscroll-contain rounded-xl border p-1">
            {folders?.map((f) => (
              <MoveFolderRow flip={flip} folder={f} key={f.path} />
            ))}
          </ul>
          <button
            className={`${textAction} self-start`}
            disabled={busy}
            onClick={addOne}
            ref={back}
            type="button"
          >
            Add folder
          </button>
        </fieldset>
        <div className="flex flex-col gap-1.5">
          <span className="text-sm font-medium">Put them in</span>
          <div className="flex min-h-9 items-center gap-2">
            <span
              className={`min-w-0 flex-1 truncate text-sm ${path ? "font-mono text-[13px]" : "text-muted"}`}
              title={path ?? undefined}
            >
              {path ?? `The same place under the home folder on ${to.name}`}
            </span>
            {path ? (
              <button
                className={textAction}
                disabled={busy}
                onClick={samePlace}
                type="button"
              >
                Same place
              </button>
            ) : null}
            <button
              className={textAction}
              disabled={busy}
              onClick={choosePath}
              type="button"
            >
              Choose
            </button>
          </div>
        </div>
        {error ? (
          <p className="text-red text-sm text-pretty" role="alert">
            {error}
          </p>
        ) : null}
        <DialogFooter>
          <DialogClose className={button} disabled={busy}>
            Cancel
          </DialogClose>
          <button
            className={primary}
            disabled={busy || !folders || ticked.length === 0}
            onClick={go}
            type="button"
          >
            {busy ? "Moving…" : "Move"}
          </button>
        </DialogFooter>
        <FolderBrowser
          action={browsing === "path" ? "Put them in" : "Add"}
          detail={
            browsing === "path"
              ? `The folders land in it on ${to.name}.`
              : "It's copied over with the others."
          }
          device={browsing === "path" ? onto : (from ?? undefined)}
          finalFocus={back}
          onOpenChange={browse}
          open={!!browsing}
          pick={browsing === "path" ? setPath : added}
          title={
            browsing === "path" ? `A folder on ${to.name}` : "Add a folder"
          }
        />
      </DialogContent>
    </Dialog>
  );
}

// A folder a move may take: its size when zerod knows it.
interface MoveFolder {
  on: boolean;
  path: string;
  size?: number | null;
}

// What zerod suggests a move takes (the repositories it and its workers worked in, biggest first), ticked; none, or
// a zerod without the op: its folder.
async function suggestedFolders(
  id: string,
  cwd: string
): Promise<MoveFolder[]> {
  const got = (await zero
    .call("moveFolders", { session: id })
    .catch(() => null)) as { path: string; size?: number }[] | null;
  const listed = Array.isArray(got) ? got.map((f) => ({ ...f, on: true })) : [];
  return listed.length || !cwd ? listed : [{ path: cwd, on: true }];
}

function MoveFolderRow({
  folder: f,
  flip,
}: {
  folder: MoveFolder;
  flip: (path: string) => void;
}) {
  const toggle = useCallback(() => flip(f.path), [flip, f.path]);
  return (
    <li>
      <label className="hover:bg-hover flex h-8 items-center gap-2 rounded-lg px-2 text-[13px] transition-colors duration-150 pointer-coarse:h-11">
        <input
          checked={f.on}
          className="accent-knob size-4 shrink-0"
          onChange={toggle}
          type="checkbox"
        />
        <span className="min-w-0 flex-1 truncate font-mono" title={f.path}>
          {f.path}
        </span>
        {f.size ? (
          <span className="text-muted shrink-0 tabular-nums">
            {bytes(f.size)}
          </span>
        ) : null}
      </label>
    </li>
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
  const rows = useZero((s) => s.rows);
  const self = rows.find((r) => r.session === id);
  const others = pairable(rows, self ?? { session: id });
  const [chosen, setChosen] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const go = useCallback(async () => {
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
  }, [chosen, pick, onClose]);
  const openChange = useCallback(
    (open: boolean) => !(open || busy) && onClose(),
    [busy, onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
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
            <PairOption
              choose={setChosen}
              key={r.session}
              row={r}
              selected={chosen === r.session}
            />
          ))}
        </div>
        {error ? (
          <p className="text-red text-sm" role="alert">
            Zero couldn't introduce them: {error}
          </p>
        ) : null}
        <DialogFooter>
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
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

// A task to work with, in the list: memoized, as every task of the machine is listed.
const PairOption = memo(function PairRow({
  row,
  selected,
  choose,
}: {
  row: BoardRow;
  selected: boolean;
  choose: (session: string) => void;
}) {
  const { session } = row;
  const pick = useCallback(() => choose(session), [choose, session]);
  return (
    <button
      aria-selected={selected}
      className="hover:bg-hover aria-selected:bg-selected flex h-9 shrink-0 items-center gap-2 rounded-lg px-2.5 text-left text-sm md:h-[30px]"
      onClick={pick}
      role="option"
      type="button"
    >
      <span className="min-w-0 flex-1 truncate">{row.task}</span>
      {selected ? <Icon className="size-3.5" name="check" /> : null}
    </button>
  );
});

// A submenu's list beside its row (Move to, a worker, a project): long ones scroll.
function SubMenu({ children }: { children: ReactNode }) {
  return (
    <DropdownMenuContent
      align="start"
      className="max-h-80 max-w-72 overflow-y-auto"
      side="right"
      sideOffset={4}
    >
      {children}
    </DropdownMenuContent>
  );
}
