import {
  Link,
  useNavigate,
  useRouter,
  useRouterState,
} from "@tanstack/react-router";
import {
  type ComponentProps,
  lazy,
  type ReactNode,
  Suspense,
  type TransitionEvent,
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { agents, startable } from "../lib/agents";
import { haptic } from "../lib/app-shell";
import { shownState, taskGone } from "../lib/board";
import { toggleDetails, useDetailsOpen } from "../lib/details-open";
import { forTask, type Kept } from "../lib/kept";
import { reducedMotion } from "../lib/media";
import {
  held as heldMessage,
  pausedPlaceholder,
  pausedSend,
  sentOn,
  taskDraft,
} from "../lib/message";
import type { Permissions } from "../lib/models";
import {
  away as awayWith,
  machineName,
  openMoved,
  useMacNames,
  useSpaces,
} from "../lib/network";
import { Playback } from "../lib/playback";
import { branched } from "../lib/rewind";
import { workerState } from "../lib/sidebar";
import { fixedPath, taskTo } from "../lib/task-url";
import { taskName } from "../lib/timeline";
import { stamp } from "../lib/words";
import {
  archivedWhileOpen,
  askTask,
  type BoardRow,
  type BoardState,
  inInbox,
  linkFailed,
  linkLost,
  lostWords,
  MESSAGE_SIDE,
  type Member,
  nameOf,
  type Provider,
  placeOf,
  type Queued,
  queueOf,
  type Conversation as TaskConversation,
  teamOf,
  UNANSWERED,
  useZero,
  zero,
} from "../lib/zero";
import { AskCard } from "./ask-card";
import { BrowserStrip } from "./browser-strip";
import { Composer } from "./composer";
import { Conversation, composerGrowth, type Rewinds } from "./conversation";
import { EmptyState, emptyAction } from "./empty-state";
import { InTerminal } from "./in-terminal";
import { IssueStrip, useCrowded } from "./issue-strip";
import { Quoting } from "./message-menu";
import { ModelSelector } from "./model-selector";
import { Notice } from "./notice";
import { PhoneBar } from "./phone-bar";
import { QueueStrip } from "./queue-strip";
import { PermissionsPick } from "./run-as";
import { StateIcon } from "./state-icon";
import { TaskMenu } from "./task-menu";
import { type Crumb, CrumbLink, TopBar, useTaskSteps } from "./top-bar";
import { Icon } from "./ui/icon";
import { fact } from "./ui/look";
import { AtOnce, ChipsSkeleton, fills, Skeleton } from "./ui/skeleton";

// Opened by a send on a paused task: loaded then.
const DetailsPane = lazy(() => import("./details-pane"));
const ResumeDialog = lazy(() =>
  import("../components/resume-dialog").then((m) => ({
    default: m.ResumeDialog,
  }))
);

// Until a task's items come, Skullet draws two turns in its shape: a message of the user's, an answer's lines.
const said = (id: string, text: string): TaskConversation["items"][number] => ({
  id,
  kind: { type: "user", text },
  status: "done",
});
const answer = (
  id: string,
  text: string
): TaskConversation["items"][number] => ({
  id,
  kind: { type: "agent", text, finalAnswer: true },
  status: "done",
});
const sampleConversation: TaskConversation = {
  id: "",
  provider: "claude",
  cwd: "",
  status: "idle",
  approvals: [],
  seq: 0,
  items: [
    said("s1", "A message of the user's, a line or so long."),
    answer(
      "s2",
      "An answer's first line, which runs on for a while.\n\nA second paragraph, about as long as the first one is, with a few more words."
    ),
    said("s3", "A shorter message."),
    answer("s4", "Another answer, a line and a half long, before it ends."),
  ],
};

// The details pane (details-pane.tsx) beside the page when open (lib/details-open). The folder's changes and files
// (src/files, FilesPanel) stay in the tree unmounted, as the user is placing the diff elsewhere soon.

// The address as it should read, once the task's code is known: an old /t/ link or stale words replaced, no new entry.
function usePutBack() {
  const path = useRouterState({ select: (s) => s.location.pathname });
  const fixed = useZero((s) => fixedPath(path, s));
  const router = useRouter();
  useEffect(() => {
    if (fixed) {
      router.history.replace(fixed + location.search + location.hash);
    }
  }, [fixed, router]);
}

export function TaskPage({ id }: { id: string }) {
  usePutBack();
  const status = useZero((s) => s.status);
  const conversation = useZero((s) => s.conversations[id]);
  const row = useZero((s) => s.rows.find((r) => r.session === id));
  const tasks = useZero((s) => s.tasks);
  // A worker: its lead's row, for its name and the worker's own state there.
  const lead = useZero((s) => {
    const at = placeOf(s.tasks, id);
    return at ? s.rows.find((r) => r.session === at.lead) : undefined;
  });
  const asks = useZero((s) => s.asks);
  const ran = useZero((s) => s.ran);
  const sending = useZero((s) => s.sending);
  const { playback, admit } = usePlayback(id);
  // As the Mac's dock, but an approval's copy in the inbox shows here as the approval itself; a provider question's
  // copy stays, as the web draws no card of its own for those.
  const given = conversation?.approvals ?? [];
  const open = asks.filter(
    (a) =>
      askTask(a) === id &&
      inInbox(a, ran) &&
      !given.some((p) => p.id === a.request) &&
      admit(a.id)
  );
  const approvals = given.filter((p) => admit(p.id));
  const mine = sending.filter((s) => s.session === id);
  const rows = useZero((s) => s.rows);
  const queuing = useZero((s) => s.queuing);
  const steering = useZero((s) => s.steering);
  const { queued: inQueue, held } = queueOf(
    { rows, queuing, steering },
    id,
    conversation?.items
  );
  const { queued, next, unqueued } = useNext(
    id,
    inQueue,
    [...steering, ...mine.map((s) => s.id)],
    conversation?.items
  );
  // Said for the task it happened on: the page stays as the task changes (lib/kept.ts).
  const [saidHere, setSaidHere] = useState<Kept<string>>(null);
  const queueError = forTask(saidHere, id);
  // The composer's own refusal (an image not kept, a send refused), said in the same place.
  const [composerProblem, setComposerProblem] = useState<string | null>(null);
  const setQueueError = useCallback(
    (text: string | null) =>
      setSaidHere(text === null ? null : { id, value: text }),
    [id]
  );
  const failed = useCallback(
    (what: string) => (e: unknown) => {
      haptic("error");
      setQueueError(
        `Zero couldn't ${what} it: ${e instanceof Error ? e.message : String(e)}`
      );
    },
    [setQueueError]
  );
  const composer = useRef<{
    put: (text: string, images: { path: string; preview?: string }[]) => void;
    quote: (text: string) => void;
    take: (text: string) => void;
    focus: () => void;
  } | null>(null);
  const back = useCallback(
    (item: { text: string; images?: string[] }) =>
      composer.current?.put(
        item.text,
        (item.images ?? []).map((path) => ({
          path,
          preview: zero.seen.get(`${MESSAGE_SIDE} ${path}`),
        }))
      ),
    []
  );
  // Queued without waiting for zerod's word, as the Mac does: the box is free for the next one at once. Refused, the
  // words come back to the box.
  const queue = useCallback(
    (text: string, images: string[], previews: string[]) => {
      setQueueError(null);
      haptic("light");
      zero.queue(id, text, images, previews).catch((e) => {
        back({ text, images });
        failed("queue")(e);
      });
      return Promise.resolve();
    },
    [id, setQueueError, back, failed]
  );
  // Words and their images into the box, each image's preview fetched when this browser has none.
  const device = conversation?.device;
  const withImages = useCallback(
    async (item: { text: string; images?: string[] }) => {
      const images = await Promise.all(
        (item.images ?? []).map(async (path) => ({
          path,
          preview:
            zero.seen.get(`${MESSAGE_SIDE} ${path}`) ??
            (await zero
              .image(path, MESSAGE_SIDE, { device, session: id })
              .catch(() => undefined)),
        }))
      );
      composer.current?.put(item.text, images);
    },
    [device, id]
  );
  // Its unsent words, kept by task: back in the box after another task was open, or a reload.
  // Typing in it is doing something in it: its reply is seen; and a task whose agent has stopped is started (once a
  // minute at most, never a paused one), so the message goes the moment it's sent. As the Mac's `opened` and `warm`.
  const warmed = useRef<number>(0);
  const typed = useRef<(text: string) => void>(() => undefined);
  const draft = useMemo(() => {
    const kept = taskDraft(id);
    return {
      ...kept,
      set: (text: string) => {
        kept.set(text);
        return typed.current(text);
      },
    };
  }, [id]);
  // A rewind just done, for a few seconds: Undo puts the folder and the conversation back, and takes the message
  // out of the box if it's still as it came back.
  const navigate = useNavigate();
  const [undoable, setUndoable, setHolding] = useUndoable(id);
  const rewinds: Rewinds = {
    rewound(text, choice) {
      const toConversation = choice !== "files";
      // Zero's word gone back to gives back nothing to send again: the box keeps what's in it.
      if (toConversation && (text.text || text.images.length)) {
        withImages(text);
      } else {
        composer.current?.focus();
      }
      setUndoable({
        task: id,
        undo: text.undo,
        conversation: toConversation,
        text: text.text,
      });
    },
    // The bar closed with the focus in it: the composer takes it, not the page.
    cancelled: () => composer.current?.focus(),
    branched(text) {
      if (!text.session) {
        return;
      }
      branched.set(text.session, text);
      navigate(taskTo(text.session));
    },
  };
  const undoRewind = useCallback(() => {
    const done = undoable;
    setUndoable(null);
    if (!done) {
      return;
    }
    zero
      .unrewind(id, done.undo, done.conversation)
      .then(
        () =>
          done.conversation && done.text && composer.current?.take(done.text),
        failed("undo")
      );
  }, [undoable, setUndoable, id, failed]);
  // A branch's message, waiting for its page: in the box to send there.
  const takeBranched = useEffectEvent((task: string) => {
    const kept = branched.get(task);
    if (!kept) {
      return;
    }
    branched.delete(task);
    withImages(kept);
  });
  useEffect(() => takeBranched(id), [id]);
  // Off the queue; false when it isn't. Sent on already is no news (its message is on the page); any other
  // refusal (the link down) is said, as the row comes back.
  const unqueue = useCallback(
    async (item: Queued, what: string) => {
      setQueueError(null);
      unqueued(item.id);
      try {
        await zero.call("unqueue", { session: id, item: item.id });
        return true;
      } catch (e) {
        if (!sentOn(e)) {
          setQueueError(
            `Zero couldn't ${what}: ${e instanceof Error ? e.message : String(e)}`
          );
        }
        return false;
      }
    },
    [id, setQueueError, unqueued]
  );
  // Back into the box, its images with it, once zerod has let it go (it may have sent it on already).
  const edit = useCallback(
    async (item: Queued) => {
      if (await unqueue(item, "take it back")) {
        await withImages(item);
      }
    },
    [unqueue, withImages]
  );
  // Off the queue but not sent: its words back in the box, so none are lost.
  const steer = useCallback(
    async (item: Queued) => {
      setQueueError(null);
      try {
        await zero.steer(id, item);
      } catch (e) {
        back(item);
        failed("send")(e);
      }
    },
    [id, setQueueError, back, failed]
  );
  const remove = useCallback(
    (item: Queued) => unqueue(item, "delete it"),
    [unqueue]
  );
  const release = useCallback(() => {
    setQueueError(null);
    zero.release(id).catch(failed("send"));
  }, [id, setQueueError, failed]);

  // Open while this page shows it: zerod follows it, and leaves it once nothing here holds it (lib/zero.ts openTask).
  useEffect(() => zero.openTask(id), [id]);
  // Opened: its latest items fetched, once connected.
  const { missing, setGone, unanswered, read } = useConversationRead(
    id,
    status,
    !!conversation
  );
  // Archived while open (from the Mac, or another tab): its conversation and its row leave the store, and so does
  // the page. Its conversation alone gone is a kept copy let go as another task was left: it's read again.
  const loaded = useRef<string | null>(null);
  const present = !!conversation;
  const listed = useZero(
    (s) =>
      s.tasks.some((t) => t.id === id) || s.rows.some((r) => r.session === id)
  );
  useEffect(() => {
    if (present) {
      loaded.current = id;
    } else if (
      archivedWhileOpen({
        id,
        listed,
        loaded: loaded.current,
        present,
        ready: status === "ready",
      })
    ) {
      setGone({ id, value: "it was archived." });
    }
  }, [id, status, present, listed, setGone]);

  const own = tasks.find((t) => t.id === id);
  // Another Mac's task: that Mac's name before its own; away, nothing goes to it (zerod's words, federation.rs).
  const devices = useMacNames();
  const machine = own?.device ?? conversation?.device;
  const macName = machine ? machineName(machine, devices) : null;
  const away = awayWith(own);
  // The link to the machine lost a while: off in place, the words typed kept in the box (and its draft).
  const lost = useZero(linkLost);
  // The relay's daily limit, in its words.
  const limited = useZero(lostWords);
  const since = own?.since ? stamp(own.since * 1000) : null;
  const name = taskTitle(row, conversation, own);
  // A worker: its member on its lead's row, with its state and what's kept for its next turn, as a lead's row has them.
  const member = lead?.team?.find((m) => m.session === id);
  const state = taskState(row, lead, member);
  // At work as the page shows it: its answer still read out here after zerod's turn ended is still its turn.
  const busy = playback.atWork(BUSY.has(conversation?.status ?? ""));
  // Paused by the user: the strip says so, and a send asks whether to resume it or let the message wait for Resume.
  const paused = state === "paused";
  typed.current = (text) => {
    zero.markSeen(id);
    if (
      !text ||
      conversation?.status !== "offline" ||
      paused ||
      away ||
      lost ||
      Date.now() - warmed.current < 60_000
    ) {
      return;
    }
    warmed.current = Date.now();
    zero.call("resume", { session: id }).catch(() => undefined);
  };
  // A message of the user's its CLI holds, not yet read by the model: Stop lets it start the next turn.
  const waiting = !!conversation?.items.some((i) =>
    heldMessage(i, conversation.items)
  );
  // The docked ask card lies over the conversation's end: its height is kept under the last row, and it sinks as the
  // page is scrolled up (the foot's `--below`).
  const foot = useRef<HTMLDivElement | null>(null);
  const [dockRoom, setDockRoom] = useState(0);
  const [asking, setAsking] = useState<
    ((choice: "resume" | "queue" | null) => void) | null
  >(null);
  const resuming = useRef<boolean>(false);
  // Asked, unless "Don't ask again" kept a choice.
  const askResume = useCallback(() => {
    const kept = pausedSend();
    if (kept !== "ask") {
      resuming.current = kept === "resume";
      return Promise.resolve(true);
    }
    return new Promise<boolean>((done) =>
      setAsking(() => (choice: "resume" | "queue" | null) => {
        setAsking(null);
        resuming.current = choice === "resume";
        done(!!choice);
      })
    );
  }, []);
  const resume = useCallback(
    () => zero.call("unpause", { sessions: [id] }),
    [id]
  );
  const resumeNow = useCallback(() => {
    setQueueError(null);
    resume().catch(failed("resume"));
  }, [setQueueError, resume, failed]);
  // Queued first: zerod's Resume gives the agent what came meanwhile, then the message.
  const sendPaused = useCallback(
    (text: string, images: string[], previews: string[]) => {
      setQueueError(null);
      zero
        .queue(id, text, images, previews)
        .then(() => resuming.current && resume())
        .catch((e) => {
          back({ text, images });
          failed("queue")(e);
        });
      return Promise.resolve();
    },
    [id, setQueueError, resume, back, failed]
  );
  const quote = useCallback(
    (text: string) => composer.current?.quote(text),
    []
  );
  const below = useCallback((px: number) => {
    foot.current?.style.setProperty("--below", `${px}px`);
    // Scrolled up from the end: a docked ask folds to its title (ask-card.tsx). Past 32 px it folds, under 8 it
    // opens: between, it stays as it was, so a page resting near the line doesn't flicker.
    if (px > 32) {
      foot.current?.setAttribute("data-up", "");
    } else if (px < 8) {
      foot.current?.removeAttribute("data-up");
    }
  }, []);
  const focusComposer = useCallback(() => composer.current?.focus(), []);
  // Drawn with the name: a task the list knows has its ⋯ before its conversation is read, so nothing arrives after.
  const menu = [conversation, own, row].some(Boolean) && (
    <TaskMenu id={id} name={name} workers={teamOf(tasks, id).length} />
  );
  const shows = showsConversation(conversation, away, !!missing);
  // A strip of queued messages, held ones or Resume over the box: the ask card narrows above it.
  const stripped = queued.length > 0 || held || paused;
  const following = (row ?? member)?.next;
  const page = useRef<HTMLDivElement>(null);
  useFootRoom(page, foot, !missing || away);
  useCrowded(page, !!conversation?.issues?.length);
  return (
    <div className="flex h-full">
      <div
        className="group/page relative flex min-w-0 flex-1 flex-col"
        ref={page}
      >
        <TaskBars
          id={id}
          lead={lead}
          macName={macName}
          menu={menu}
          missing={!!missing}
          name={name}
          place={row?.workspace ?? own?.workspace ?? "zero"}
          state={state}
        />
        {shows ? (
          <div className="relative flex min-h-0 flex-1 flex-col">
            {/* One per task: kept across tasks, Skullet measured the last task's whole conversation to draw the next's
              skeleton (264 ms for a day's lead) and faded its words out under the new title. */}
            <AtOnce>
              <Skeleton
                className={fills}
                data={conversation ?? null}
                key={`conversation ${id}`}
                label="Loading the conversation"
                sample={sampleConversation}
              >
                {(shown) => (
                  <Quoting.Provider value={quote}>
                    <Conversation
                      conversation={shown}
                      endRoom={dockRoom}
                      key={shown.id}
                      onBelow={below}
                      // The skeleton's sample, drawn beside it as it fades: a read-out of its own.
                      playback={shown.id === id ? playback : undefined}
                      rewinds={away ? undefined : rewinds}
                      sending={mine}
                    />
                  </Quoting.Provider>
                )}
              </Skeleton>
            </AtOnce>
            <Unanswered onRetry={read} shown={unanswered} />
            {conversation?.issues?.length ? (
              <IssueStrip issues={conversation.issues} key={id} lead={id} />
            ) : null}
          </div>
        ) : (
          // In the conversation's place: its machine offline, or why Zero can't open it.
          <Unopened
            away={away}
            macName={macName}
            missing={missing}
            since={since}
          />
        )}
        {(!missing || away) && (
          // Relative: the browser's strip sits on its top edge, out of the flow, over an ask card too.
          <div
            // Over the page's end, not under it: as it grows it covers more, and the page and its rail stay where
            // they are. Its height is the page's room under its last row (--foot), with the words fading out under it.
            className="group/foot absolute inset-x-0 bottom-0 z-10 mx-auto flex w-full max-w-[832px] flex-col gap-2 px-3 pb-[max(12px,env(safe-area-inset-bottom))] before:pointer-events-none before:absolute before:inset-x-0 before:bottom-0 before:-z-10 before:[background:linear-gradient(to_bottom,transparent,var(--page)_24px)] md:px-9 md:pb-4"
            ref={foot}
            style={{ "--dock": `${dockRoom}px` } as React.CSSProperties}
          >
            {/* Never hidden while it drives: Stop and Hand back are the user's brake (the lead's rule). */}
            {conversation && !away && !conversation.device && (
              <BrowserStrip
                fail={failed("pass that to the browser for")}
                over={dockedOver(open.length + approvals.length)}
                session={id}
              />
            )}
            <div className="relative z-10">
              <Over
                notice={
                  <NoSandbox
                    conversation={conversation}
                    id={id}
                    next={following?.permissions}
                  />
                }
                problem={queueError ?? composerProblem}
                rewound={
                  undoable ? (
                    <Rewound hold={setHolding} undo={undoRewind} />
                  ) : null
                }
              />
              <Leaving shown={stripped}>
                <QueueStrip
                  edit={edit}
                  held={held}
                  next={next}
                  paused={paused}
                  queued={queued}
                  release={release}
                  remove={remove}
                  resume={resumeNow}
                  steer={steer}
                  working={busy}
                />
              </Leaving>
              {/* The docked ask takes the composer's place (Paper AskTray): the composer is kept, hidden, with its draft. */}
              <div className="relative has-[>[data-dock]]:*:first:invisible">
                <div>
                  <TaskComposer
                    away={away}
                    busy={busy}
                    composer={composer}
                    confirm={askResume}
                    conversation={conversation}
                    draft={draft}
                    failed={setQueueError}
                    id={id}
                    key={id}
                    limited={limited}
                    lost={lost}
                    macName={macName}
                    next={following}
                    paused={paused}
                    problem={setComposerProblem}
                    queue={queue}
                    send={sendPaused}
                    since={since}
                    waiting={waiting}
                  />
                </div>
                <AskCard
                  approvals={approvals}
                  asks={open}
                  onRoom={setDockRoom}
                  said={
                    conversation?.items.findLast((i) => i.kind.type === "agent")
                      ?.id
                  }
                  session={id}
                />
              </div>
              {asking ? (
                <Suspense>
                  <ResumeDialog choose={asking} focus={focusComposer} />
                </Suspense>
              ) : null}
            </div>
          </div>
        )}
      </div>
      <Details
        conversation={conversation}
        id={id}
        key={id}
        member={member}
        missing={!!missing}
        row={row}
        state={state}
      />
    </div>
  );
}

// Opens and closes the details pane: a 36 px round button at the header's end (44 px to a finger).
function DetailsToggle() {
  const open = useDetailsOpen();
  return (
    <button
      aria-label="Details"
      aria-pressed={open}
      className="text-muted hover:bg-hover hover:text-ink aria-pressed:text-ink flex size-11 shrink-0 items-center justify-center rounded-full transition-colors duration-150 md:size-9"
      onClick={toggleDetails}
      title="Details"
      type="button"
    >
      <Icon className="size-[18px]" name="sidebar-right" />
    </button>
  );
}

// The details pane, when open (lib/details-open), loaded once first opened: none for a task Zero can't open.
function Details({
  missing,
  ...props
}: Parameters<typeof DetailsPane>[0] & { missing: boolean }) {
  const open = useDetailsOpen();
  if (!open || missing) {
    return null;
  }
  return (
    <Suspense>
      <DetailsPane {...props} />
    </Suspense>
  );
}

const BUSY = new Set(["working", "starting", "waiting"]);

// The conversation's read-out (lib/playback), one task at a time: its answer may still be read out after zerod's turn
// ended, and a card waits for the words before it (the Mac's AskDock). `admit`: whether a card may show; once shown, it
// stays while playback falls behind again, never going and coming back.
function usePlayback(id: string) {
  const held = useRef<{
    id: string;
    playback: Playback;
    docked: Set<string>;
  } | null>(null);
  if (held.current?.id !== id) {
    held.current = { id, playback: new Playback(), docked: new Set() };
  }
  const { playback, docked } = held.current;
  useSyncExternalStore(playback.subscribe, playback.snapshot);
  const seenAt = performance.now() / 1000;
  const admit = (card: string) => {
    const shows =
      docked.has(card) || playback.admits(playback.cardSeen(card, seenAt));
    if (shows) {
      docked.add(card);
    }
    return shows;
  };
  return { playback, admit };
}

// The task's name: its row's, else its conversation's, else its task's own.
function taskTitle(
  row: BoardRow | undefined,
  conversation: TaskConversation | undefined,
  own: Parameters<typeof nameOf>[0] | undefined
) {
  if (row) {
    return row.task;
  }
  if (conversation) {
    return taskName(conversation);
  }
  return own ? nameOf(own) : "";
}

// The conversation drawn, or its place taken by why it can't be: its machine away with nothing of it here, or gone.
const showsConversation = (
  conversation: TaskConversation | undefined,
  away: boolean,
  missing: boolean
) =>
  conversation ? !(away && !conversation.items.length) : !(away || missing);

// What the browser's strip sits over: the docked card (narrowed over a strip of the queue), else the box.
const dockedOver = (cards: number) => (cards ? "card" : "composer");

// The rewind that can be undone, for `id`'s page: gone after 6 s, a wait held while the pointer or the focus is on its
// notice (`setHolding`) and started again as they leave.
function useUndoable(id: string) {
  const [undoable, setUndoable] = useState<{
    task: string;
    undo?: string | null;
    conversation: boolean;
    text: string;
  } | null>(null);
  const [holding, setHolding] = useState(false);
  useEffect(() => {
    if (!undoable || holding) {
      return;
    }
    const gone = setTimeout(() => setUndoable(null), 6000);
    return () => clearTimeout(gone);
  }, [undoable, holding]);
  // Another task opened: the undo was the last one's (dropped before this render shows).
  if (undoable && undoable.task !== id) {
    setUndoable(null);
  }
  return [undoable, setUndoable, setHolding] as const;
}

// The strip's rows: zerod's queue, after those it has sent on whose message isn't on the page yet ("Next", as the Mac's
// `taking`). Gone from the queue not by the user's hand here (`unqueued`: edited back or deleted) nor steered from here
// (`carried`), a row is going to the agent. ponytail: let go after 5 s, in case another client took it out of the queue.
function useNext(
  id: string,
  queued: Queued[],
  carried: string[],
  items: TaskConversation["items"] | undefined
) {
  const [taking, setTaking] = useState<Kept<Queued[]>>(null);
  const before = useRef<{ id: string; ids: string; rows: Queued[] } | null>(
    null
  );
  const mine = useRef(new Set<string>());
  const sent = new Set(
    (items ?? []).map((i) => (i.kind.type === "user" ? i.kind.sent : undefined))
  );
  const shown = (forTask(taking, id) ?? []).filter((q) => !sent.has(q.id));
  const changed = useEffectEvent((key: string) => {
    const last = before.current;
    if (last?.id === id && last.ids === key) {
      return;
    }
    const old = last?.id === id ? last.rows : [];
    before.current = { id, ids: key, rows: queued };
    const gone = old.filter(
      (q) =>
        !(
          queued.some((n) => n.id === q.id) ||
          mine.current.has(q.id) ||
          carried.includes(q.id) ||
          sent.has(q.id) ||
          shown.some((t) => t.id === q.id)
        )
    );
    for (const q of old) {
      mine.current.delete(q.id);
    }
    if (!gone.length) {
      return;
    }
    setTaking({ id, value: [...shown, ...gone] });
    setTimeout(
      () =>
        setTaking((now) =>
          now && now.id === id
            ? { id, value: now.value.filter((q) => !gone.includes(q)) }
            : now
        ),
      5000
    );
  });
  const ids = queued.map((q) => q.id).join(" ");
  useEffect(() => changed(ids), [ids]);
  const unqueued = useCallback((item: string) => mine.current.add(item), []);
  return {
    queued: [
      ...shown,
      ...queued.filter((q) => !shown.some((t) => t.id === q.id)),
    ],
    next: shown.map((q) => q.id),
    unqueued,
  };
}

// A worker: its own state on its lead's row; a lead: its row's.
function taskState(
  row: BoardRow | undefined,
  lead: BoardRow | undefined,
  member: Member | undefined
): BoardState | undefined {
  if (row) {
    return shownState(row);
  }
  return lead && member ? workerState(lead, member) : undefined;
}

// The phone's bar and the wide one: the task's name (held while it loads, said when Zero can't open it), its state
// and menu, and where it sits (`place`: its workspace).
function TaskBars({
  id,
  name,
  missing,
  state,
  menu,
  lead,
  macName,
  place,
}: {
  id: string;
  name: string;
  missing: boolean;
  state: BoardState | undefined;
  menu: ReactNode;
  lead: BoardRow | undefined;
  macName: string | null;
  place: string;
}) {
  // The rail's: one only other machines have by its name too.
  const workspaces = useSpaces();
  // ⌥↓ and ⌥↑ to the next and previous task (no switcher drawn).
  useTaskSteps(id);
  const title = name || (missing ? "No such task" : null);
  const icon = state ? <StateIcon state={state} /> : null;
  return (
    <>
      <PhoneBar
        actions={missing ? undefined : <DetailsToggle />}
        lead={[macName, lead?.task].filter(Boolean).join(" › ") || undefined}
        menu={menu}
        title={title}
      >
        {icon}
      </PhoneBar>
      <TopBar
        crumbs={crumbsFor(
          lead,
          macName,
          workspaces.find((w) => w.id === place)?.name ?? "Zero"
        )}
        heading
        icon={icon}
        menu={menu}
        over
        title={title}
        trail={missing ? undefined : <DetailsToggle />}
      />
    </>
  );
}

// Where it sits, before its name: its lead for a worker; another machine's name for its task; else its workspace.
function crumbsFor(
  lead: BoardRow | undefined,
  macName: string | null,
  space: string
): Crumb[] {
  if (lead) {
    return [
      <CrumbLink key="lead" {...taskTo(lead.session)}>
        {lead.task}
      </CrumbLink>,
    ];
  }
  if (macName) {
    return [macName];
  }
  return [
    <CrumbLink key="space" to="/">
      {space}
    </CrumbLink>,
  ];
}

// A task's latest items read once connected. A refusal counts for the task it was asked for, never for the one opened
// since. `unanswered`: its read never answered while the link still does: the skeleton stays, with Try again over it.
function useConversationRead(id: string, status: string, held: boolean) {
  const [gone, setGone] = useState<Kept<string>>(null);
  const [late, setLate] = useState<Kept<boolean>>(null);
  const navigate = useNavigate();
  const read = useCallback(() => {
    setGone(null);
    setLate(null);
    // zerod's refusal is said; a link that dropped isn't: the link's return changes the status, which reads it again,
    // never the composer gone for good. A task moved to another machine: its link opens it there.
    zero.recent(id).then(
      (moved) =>
        moved &&
        openMoved(
          moved,
          (there) => navigate({ ...taskTo(there), replace: true }),
          () => setGone({ id, value: MOVED_AWAY })
        ),
      (e: Error) => {
        if (e.message === UNANSWERED) {
          setLate({ id, value: true });
        } else if (!linkFailed(e.message)) {
          setGone({ id, value: e.message });
        }
      }
    );
  }, [id, navigate]);
  useEffect(() => {
    if (status === "ready") {
      read();
    } else {
      setGone(null);
      setLate(null);
    }
  }, [status, read]);
  return {
    missing: forTask(gone, id),
    setGone,
    unanswered: !!forTask(late, id) && !held,
    read,
  };
}

const MOVED_AWAY =
  "It moved to another machine, and this page doesn't list that machine's tasks yet.";

// Over the conversation's skeleton, out of the flow: its read went unanswered (the link still answers), and Try again.
function Unanswered({
  onRetry,
  shown,
}: {
  onRetry: () => void;
  shown: boolean;
}) {
  if (!shown) {
    return null;
  }
  return (
    <p
      className="text-muted bg-page absolute inset-x-0 top-1/2 mx-auto flex h-8 w-fit max-w-[calc(100%-40px)] -translate-y-1/2 items-center gap-2 rounded-full px-4 text-sm"
      role="alert"
    >
      <span className="truncate">Zero didn't answer in time.</span>
      <button
        className="text-ink relative shrink-0 font-medium before:absolute before:-inset-2"
        onClick={onRetry}
        type="button"
      >
        Try again
      </button>
    </p>
  );
}

// In the conversation's place: its machine offline, or why Zero can't open it.
function Unopened({
  away,
  missing,
  macName,
  since,
}: {
  away: boolean;
  missing: string | null;
  macName: string | null;
  since: string | null;
}) {
  if (away) {
    return (
      <EmptyState
        detail={`${since ? `Since ${since}. ` : ""}Its tasks open again when it's back.`}
        ghost="conversation"
        title={`${macName} is offline`}
      />
    );
  }
  if (!missing) {
    return null;
  }
  if (taskGone(missing)) {
    return (
      <EmptyState
        detail="It may be in Archived tasks, or saved in Later."
        ghost="conversation"
        role="alert"
        title="This task is gone"
      >
        <Link className={emptyAction} to="/archived">
          Archived tasks
        </Link>
        <Link className={emptyAction} to="/later">
          Later
        </Link>
      </EmptyState>
    );
  }
  return (
    <EmptyState
      detail={missing}
      ghost="conversation"
      role="alert"
      title="Zero can't open this task"
    >
      <Link className={emptyAction} to="/">
        Go to the tasks
      </Link>
    </EmptyState>
  );
}

// Out of the flow, over the conversation's end: a refusal or a rewind's Undo moves nothing.
// No sandbox on Zero's machine (hello's sandbox "none"): a task of its own not at Full access (its next turn's mode
// first) can't start or resume there.
function useUnheld(conversation?: TaskConversation, next?: Permissions) {
  const bare = useZero((z) => z.sandbox === "none");
  return (
    bare &&
    !!conversation &&
    !conversation.device &&
    (next ?? conversation.permissions) !== "full"
  );
}

// A task this machine can't hold at its mode (no sandbox here, hello's sandbox "none"): said in place, with the one
// mode zerod takes (it refuses the others, a resume too).
function NoSandbox({
  id,
  conversation,
  next,
}: {
  id: string;
  conversation?: TaskConversation;
  next?: Permissions;
}) {
  const unheld = useUnheld(conversation, next);
  const [refused, setRefused] = useState<string | null>(null);
  const toFull = useCallback(() => {
    setRefused(null);
    zero
      .setPermissions(id, "full")
      .catch((e: unknown) =>
        setRefused(e instanceof Error ? e.message : String(e))
      );
  }, [id]);
  if (!unheld) {
    return null;
  }
  return (
    <p
      className="border-line bg-composer shadow-card max-w-full rounded-2xl border px-3 py-1 text-[13px] text-pretty"
      role="status"
    >
      {refused ??
        "This machine has no sandbox, so its tasks run at Full access."}{" "}
      <button className="text-ink font-medium" onClick={toFull} type="button">
        Set to Full access
      </button>
    </p>
  );
}

function Over({
  problem,
  rewound,
  notice,
}: {
  problem: string | null;
  rewound: ReactNode;
  notice?: ReactNode;
}) {
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-full mb-2 flex flex-col items-center gap-2 px-4 *:pointer-events-auto">
      {problem ? (
        <p
          className="border-line bg-composer shadow-card text-red max-w-full rounded-2xl border px-3 py-1 text-[13px] text-pretty"
          role="alert"
        >
          {problem}
        </p>
      ) : null}
      {notice}
      {rewound}
    </div>
  );
}

// The queue's strip going (its last row sent): its room given back on an ease, the card moving down with it, not in a
// frame (the Mac's stripEase). At once under reduced motion. Coming, it's there at once, as the Mac's.
function Leaving({ shown, children }: { shown: boolean; children: ReactNode }) {
  const last = useRef<ReactNode>(null);
  const [was, setWas] = useState(shown);
  const [going, setGoing] = useState(false);
  if (was !== shown) {
    setWas(shown);
    setGoing(!(shown || reducedMotion()));
  }
  // Its own ease's end, not a row's hover fading inside it.
  const ended = useCallback(
    (e: TransitionEvent) => e.target === e.currentTarget && setGoing(false),
    []
  );
  if (shown) {
    last.current = children;
  } else if (!going) {
    return null;
  }
  return (
    <div
      className={`grid transition-[grid-template-rows] duration-200 ease-out ${shown ? "grid-rows-[1fr]" : "grid-rows-[0fr] overflow-hidden"}`}
      onTransitionEnd={ended}
    >
      {/* min-w-0: a grid item is as wide as its content otherwise, and a long queued line would widen the strip. */}
      <div className="min-h-0 min-w-0">{shown ? children : last.current}</div>
    </div>
  );
}

// A rewind just done: Undo, its wait held while the pointer or the focus is on it.
function Rewound({
  hold,
  undo,
}: {
  hold: (holding: boolean) => void;
  undo: () => void;
}) {
  const held = useCallback(() => hold(true), [hold]);
  const letGo = useCallback(() => hold(false), [hold]);
  return (
    // biome-ignore lint/a11y/noNoninteractiveElementInteractions: the Undo notice pauses its countdown while pointer or focus is on it (WCAG 2.2.1; allowed by the user, 2026-12-04)
    // biome-ignore lint/a11y/noStaticElementInteractions: the same pause, on the notice's wrapper (allowed by the user, 2026-12-04)
    <div
      onBlur={letGo}
      onFocus={held}
      onPointerEnter={held}
      onPointerLeave={letGo}
    >
      <Notice action="Undo" onAction={undo} text="Rewound" />
    </div>
  );
}

// What the box says while empty: the machine away, the task paused, or working (steered, or queued for OpenCode).
function placeholderFor(
  conversation: TaskConversation | undefined,
  {
    away,
    paused,
    busy,
    macName,
    since,
  }: {
    away: boolean;
    paused: boolean;
    busy: boolean;
    macName: string | null;
    since: string | null;
  }
) {
  if (away) {
    return `${macName} is offline${since ? ` since ${since}` : ""}`;
  }
  if (paused) {
    return pausedPlaceholder[pausedSend()];
  }
  if (!busy) {
    return "Reply";
  }
  if (conversation?.status === "starting") {
    return "It's starting: your message goes once it's ready";
  }
  return conversation?.provider === "opencode"
    ? "OpenCode answers one message at a time"
    : "Steer it while it works";
}

type ComposerProps = ComponentProps<typeof Composer>;

// A model or effort picked between turns, as the Mac's: it waits here and goes with the next send (another agent's
// first switched to), dropped if no message follows. `provider` is set only for another agent than the task's.
interface Picked {
  effort?: string | null;
  model?: string | null;
  provider?: Provider;
}

// The task's box: a terminal's task says it is there instead. Away, nothing goes to it; paused, a send asks first
// (`confirm`) and goes by `send`; working, a message queues or steers. `limited`: the relay's daily limit, in its words.
function TaskComposer({
  id,
  conversation,
  composer,
  draft,
  confirm,
  away,
  busy,
  paused,
  waiting,
  macName,
  since,
  lost,
  limited,
  next,
  queue,
  send,
  failed,
  problem,
}: {
  id: string;
  conversation: TaskConversation | undefined;
  composer: ComposerProps["ref"];
  draft: ComposerProps["draft"];
  confirm: ComposerProps["confirm"];
  away: boolean;
  busy: boolean;
  paused: boolean;
  waiting: boolean;
  macName: string | null;
  since: string | null;
  lost: boolean;
  limited: string | undefined;
  next: ComponentProps<typeof RunAs>["next"];
  queue: NonNullable<ComposerProps["onQueue"]>;
  send: NonNullable<ComposerProps["onSend"]>;
  failed: (text: string | null) => void;
  problem: ComposerProps["onProblem"];
}) {
  const [picked, setPicked] = useState<Picked>({});
  const sendNow = useCallback(
    async (
      text: string,
      images: string[],
      previews: string[],
      recorded?: () => void
    ) => {
      const { provider, model, effort } = picked;
      if (provider && provider !== conversation?.provider) {
        await zero.switchModel(id, provider, model ?? null, effort ?? null);
      }
      await zero.send(
        id,
        text,
        images,
        previews,
        undefined,
        { model, effort },
        recorded
      );
      haptic("light");
      setPicked({});
    },
    [id, picked, conversation?.provider]
  );
  if (conversation?.terminal) {
    return <InTerminal conversation={conversation} machine={macName} />;
  }
  const working = busy && !away;
  const chips = away
    ? { start: null, end: null }
    : taskChips(conversation, {
        busy,
        failed,
        next: busy ? next : undefined,
        picked,
        pick: setPicked,
      });
  return (
    <Composer
      band={<Where conversation={conversation} id={id} />}
      confirm={paused ? confirm : undefined}
      disabled={away}
      draft={draft}
      end={chips.end}
      key={id}
      label="Message"
      offline={
        lost && !away
          ? `${limited ?? "Can't reach your machine."} What you type stays here`
          : undefined
      }
      onProblem={problem}
      onQueue={working && !paused ? queue : undefined}
      onSend={paused ? send : sendNow}
      onStop={working ? () => zero.interrupt(id) : undefined}
      placeholder={placeholderFor(conversation, {
        away,
        paused,
        busy,
        macName,
        since,
      })}
      ref={composer}
      session={away || !conversation ? undefined : id}
      stopTip={
        waiting ? "Stop. Your waiting message starts the next turn" : undefined
      }
      takes={id}
      upload={
        away
          ? undefined
          : (file, sending) => zero.upload(file, conversation?.device, sending)
      }
    >
      {chips.start}
    </Composer>
  );
}

// The agents a task can move to, conversation and all (the Mac's `takeOver`): they read Zero's record natively.
const takeOver = ["claude", "codex"];

// The row's chips: its permissions after +, its model at the end; placeholders where they go until it's read.
function taskChips(
  c: TaskConversation | undefined,
  run: Omit<ComponentProps<typeof RunAs>, "conversation">
) {
  if (!c) {
    return {
      start: (
        <ChipsSkeleton
          label="Loading the task's permissions"
          sample={["Auto"]}
        />
      ),
      end: (
        <ChipsSkeleton label="Loading the task's model" sample={["A model"]} />
      ),
    };
  }
  return {
    start: (
      <TaskPermissions
        busy={run.busy}
        conversation={c}
        failed={run.failed}
        next={run.next}
      />
    ),
    end: <RunAs conversation={c} {...run} />,
  };
}

// The branch each task's folder was on when last read: a task opened again shows it at once.
const branches = new Map<string, string | null>();

// Where it works, in the tray over its box: its folder, and the branch that folder is on (none off a repository),
// read again as each turn ends. Facts, not picks: no chevron (Move to project and Copy branch name are in its menu).
function Where({
  id,
  conversation: c,
}: {
  id: string;
  conversation: TaskConversation | undefined;
}) {
  const [branch, setBranch] = useState(() => branches.get(id) ?? null);
  const idle = !BUSY.has(c?.status ?? "");
  useEffect(() => {
    if (!idle) {
      return;
    }
    let live = true;
    zero.branchNow(id).then((b) => {
      branches.set(id, b);
      if (live) {
        setBranch(b);
      }
    });
    return () => {
      live = false;
    };
  }, [id, idle]);
  const folder = c?.cwd ? c.cwd.slice(c.cwd.lastIndexOf("/") + 1) : "";
  return (
    <>
      {folder ? (
        <span className={fact} title={c?.cwd}>
          <Icon name="folder" />
          <span className="truncate">{folder}</span>
        </span>
      ) : null}
      {branch ? (
        <span className={fact} title={branch}>
          <Icon name="code-branch" />
          <span className="truncate">{branch}</span>
        </span>
      ) : null}
    </>
  );
}

// What failed, said; each pick clears what a refused one said.
const tried = (
  failed: (problem: string | null) => void,
  change: Promise<unknown>
) => {
  failed(null);
  change.catch((e: unknown) =>
    failed(
      `Zero couldn't change that: ${e instanceof Error ? e.message : String(e)}`
    )
  );
};

// Its permissions, after + in the row: changed now between turns; during one, kept for the next turn and shown so.
function TaskPermissions({
  conversation: c,
  busy,
  next,
  failed,
}: {
  conversation: TaskConversation;
  busy: boolean;
  next?: BoardRow["next"];
  failed: (problem: string | null) => void;
}) {
  const { id: task } = c;
  const pick = useCallback(
    (p: Permissions) => tried(failed, zero.setPermissions(task, p)),
    [failed, task]
  );
  return (
    <PermissionsPick
      busy={busy}
      onChange={pick}
      pending={next?.permissions !== undefined}
      provider={c.provider}
      value={next?.permissions ?? c.permissions ?? "auto"}
    />
  );
}

// Its model and effort, at the row's end: as its permissions. Its account: between turns only.
function RunAs({
  conversation: c,
  busy,
  next,
  failed,
  picked,
  pick: setPicked,
}: {
  conversation: TaskConversation;
  busy: boolean;
  next?: BoardRow["next"];
  failed: (problem: string | null) => void;
  picked: Picked;
  pick: (picked: Picked) => void;
}) {
  const keptModel =
    next?.provider !== undefined ||
    next?.model !== undefined ||
    next?.effort !== undefined;
  // Mid-turn, what zerod keeps for the next turn; else what was picked here for the next send, else the task's own.
  const { provider, model, effort } = keptModel
    ? nextChoice(next, c)
    : pickedChoice(picked, c);
  // Its own agent, and those of the take-over agents this machine can start (lib/agents.ts): none other, no other group.
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (ready) {
      for (const p of takeOver) {
        zero.models(p);
      }
    }
  }, [ready]);
  const can = useZero((s) => startable(s).join());
  const offered = agents.filter(
    (p) =>
      p === c.provider || (takeOver.includes(p) && can.split(",").includes(p))
  );
  // Kept for the next turn while one runs ("" kept is none).
  const advisor = next?.advisor ?? c.advisor ?? "";
  const pick = useCallback(
    (change: Promise<unknown>) => tried(failed, change),
    [failed]
  );
  const { id: task } = c;
  const pickAdvisor = useCallback(
    (a: string) => pick(zero.setAdvisor(task, a || null)),
    [pick, task]
  );
  // Mid-turn, to zerod at once (kept for the next turn); between turns, kept here for the next send. The effort
  // alone: a model sent with it is a model picked, and a stale one would undo a model kept for the next turn.
  const pickEffort = useCallback(
    (e: string) =>
      busy
        ? pick(zero.switchModel(task, provider, null, e))
        : setPicked({ ...picked, effort: e }),
    [busy, pick, task, provider, picked, setPicked]
  );
  const pickModel = useCallback(
    (p: Provider, m: string | null, e?: string) =>
      busy
        ? pick(zero.switchModel(task, p, m, e ?? null))
        : setPicked({
            provider: p === c.provider ? undefined : p,
            model: m,
            effort: e ?? null,
          }),
    [busy, pick, task, c.provider, setPicked]
  );
  return (
    <ModelSelector
      account={{
        signin: c.signin,
        busy,
        onChange: (id) => pick(zero.switchAccount(c.id, id)),
      }}
      advisor={advisor}
      effort={effort}
      model={model}
      onAdvisor={pickAdvisor}
      onEffort={pickEffort}
      onModel={pickModel}
      pending={keptModel || next?.advisor !== undefined}
      provider={provider}
      providers={offered}
    />
  );
}

type Choice = Pick<TaskConversation, "provider" | "model" | "effort">;

// Kept for the next turn by zerod: another agent's model, not this one's.
const nextChoice = (next: BoardRow["next"], c: TaskConversation): Choice => ({
  provider: next?.provider ?? c.provider,
  model: next?.model ?? (next?.provider === undefined ? c.model : undefined),
  effort:
    next?.effort ??
    (next?.provider === undefined && next?.model === undefined
      ? c.effort
      : undefined),
});

// Picked here for the next send: a model picked brings its own effort (none for the model's default).
const pickedChoice = (p: Picked, c: TaskConversation): Choice => {
  const modelPicked = p.provider !== undefined || p.model !== undefined;
  return {
    provider: p.provider ?? c.provider,
    model: modelPicked ? (p.model ?? undefined) : c.model,
    effort: p.effort ?? (modelPicked ? undefined : c.effort),
  };
};

// The composer's height, on the page as --foot: the room the conversation keeps under its last row. Its last height
// is the first guess, so a task opened draws its end above the composer from its first frame.
let lastFoot = 120;
function useFootRoom(
  page: React.RefObject<HTMLDivElement | null>,
  foot: React.RefObject<HTMLDivElement | null>,
  shown: boolean
) {
  useLayoutEffect(() => {
    const at = page.current;
    const el = foot.current;
    if (!at) {
      return;
    }
    at.style.setProperty("--foot", `${shown ? lastFoot : 0}px`);
    if (!(el && shown)) {
      return;
    }
    const tell = () => {
      // Read each time: a task's composer is its own, made anew as another task opens.
      const box = el.querySelector("textarea");
      lastFoot = el.offsetHeight;
      at.style.setProperty("--foot", `${lastFoot}px`);
      // Its words past two lines: room it covers the page's end with, the end kept in view above it unmoved.
      composerGrowth.px = box
        ? Math.max(
            0,
            box.offsetHeight -
              (Number.parseFloat(getComputedStyle(box).minHeight) ||
                box.offsetHeight)
          )
        : 0;
    };
    tell();
    const seen = new ResizeObserver(tell);
    seen.observe(el);
    return () => {
      seen.disconnect();
      composerGrowth.px = 0;
    };
  }, [page, foot, shown]);
}
