import { Link } from "@tanstack/react-router";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { bytes, type Followed, type Left, ranFor } from "../lib/details";
import { setDetailsOpen } from "../lib/details-open";
import {
  foldedWords,
  followTitle,
  followUrl,
  type Groups,
  type IssueLinks,
  linkGroups,
  mentionedPR,
  ownLinks,
  shown,
  source,
} from "../lib/follows";
import { boardState, counts, sorted } from "../lib/issues";
import { plain } from "../lib/plain";
import {
  linkOpens,
  linkShown,
  type Server,
  serverDo,
  serverLog,
  serversOf,
  stateLook,
  useServerReads,
  useServers,
} from "../lib/servers";
import {
  type BoardRow,
  type BoardState,
  type Conversation,
  errorText,
  type Issue,
  type Member,
  nameOf,
  teamOf,
  useZero,
  zero,
} from "../lib/zero";
import { useMinute } from "./issue-strip";
import { leftIcons } from "./left-running";
import { usePane } from "./pane";
import { linkLook } from "./server-chip";
import { StateIcon, StatePill } from "./state-icon";
import { Icon } from "./ui/icon";

const urgency: Partial<Record<BoardState, number>> = {
  needsYou: 0,
  trouble: 1,
  blocked: 1,
  working: 2,
  inTerminal: 2,
};
const service: Record<string, string> = {
  github: "GitHub",
  linear: "Linear",
  slack: "Slack",
};
// A section's end action and a row's Stop or Restart (Paper's DetailsPane): words, and a 28 px outlined pill.
const endAction =
  "-mr-1.5 rounded-md px-1.5 text-[14px] font-medium text-muted hover:bg-hover hover:text-ink pointer-coarse:min-h-11";
const pillButton =
  "flex h-7 shrink-0 items-center rounded-full border border-border px-2.5 text-[12px] font-medium text-ink hover:bg-hover disabled:opacity-50 pointer-coarse:h-9";
const SERVER_LINES = 4;
type Fail = (e: unknown) => void;

// Over the page on a phone, a worker's page shows instead of the pane.
const closeOnPhone = () =>
  matchMedia("(max-width: 767px)").matches && setDetailsOpen(false);

// The task's details (Paper's DetailsPane, the Mac's TaskDetails): its state and summary, its issues, workers,
// properties and links (what it follows, unfollowed with ×), what it left running and the dev servers its tree runs,
// each with Stop. A 340 px column at the page's right with a hairline; a page of its own over the task on a phone. A
// section with nothing in it isn't drawn.
export default function DetailsPane({
  id,
  conversation: c,
  row,
  member,
  state,
}: {
  id: string;
  conversation?: Conversation;
  row?: BoardRow;
  member?: Member;
  state?: BoardState;
}) {
  const pane = usePane(() => setDetailsOpen(false));
  useEscape(pane);
  const left = useZero((s) => s.left?.[id]);
  const [failed, setFailed] = useState<string | null>(null);
  const said = useCallback((e: unknown) => setFailed(errorText(e)), []);
  const now = useMinute();
  return (
    <aside
      aria-label="The task's details"
      className="bg-page md:border-border-subtle fixed inset-0 z-30 flex flex-col pt-[env(safe-area-inset-top)] md:static md:z-auto md:w-[340px] md:shrink-0 md:border-l md:pt-0"
      ref={pane.ref}
    >
      <div className="flex h-13 shrink-0 items-center pr-2.5 pl-5">
        <h2 className="text-ink flex-1 text-[15px] font-[510]">Details</h2>
        <button
          aria-label="Close the details"
          className="text-muted hover:bg-hover hover:text-ink flex size-11 items-center justify-center rounded-full md:size-9"
          onClick={pane.close}
          type="button"
        >
          <Icon className="size-5" name="xmark" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto overscroll-contain px-5 pb-6 text-[14px] leading-5">
        {failed ? (
          <p className="text-red mb-2" role="alert">
            Zero couldn't do that: {failed}
          </p>
        ) : null}
        <StateSection
          conversation={c}
          member={member}
          row={row}
          state={state}
        />
        <IssuesSection issues={c?.issues ?? row?.issues ?? []} />
        <WorkersSection id={id} row={row} />
        <LinkSections conversation={c} fail={said} id={id} row={row} />
        {left?.things.length ? (
          <LeftSection fail={said} id={id} left={left} now={now} />
        ) : null}
        <ServersSection fail={said} id={id} now={now} />
      </div>
    </aside>
  );
}

// Escape inside it closes it (pane.ts), listened for on the pane itself: it bubbles there from what has the focus.
function useEscape(pane: ReturnType<typeof usePane>) {
  const latest = useRef(pane.onKeyDown);
  latest.current = pane.onKeyDown;
  useEffect(() => {
    const el = pane.ref.current;
    const on = (e: KeyboardEvent) =>
      latest.current(e as unknown as Parameters<typeof latest.current>[0]);
    el?.addEventListener("keydown", on);
    return () => el?.removeEventListener("keydown", on);
  }, [pane.ref]);
}

// Its state, when it wakes, and what it's on or needs in a line or three.
function StateSection({
  conversation: c,
  row,
  member,
  state,
}: {
  conversation?: Conversation;
  row?: BoardRow;
  member?: Member;
  state?: BoardState;
}) {
  if (!state) {
    return null;
  }
  const answer = c?.items.findLast((i) => i.kind.type === "agent");
  const firstLine =
    answer && "text" in answer.kind
      ? answer.kind.text.trim().split("\n")[0]
      : "";
  const note = (row ?? member)?.now;
  const words =
    row?.trouble ??
    (row ?? member)?.needs ??
    (note && note !== firstLine ? note : null);
  return (
    <div className="flex flex-col gap-2 pt-1 pb-3.5">
      <div className="flex items-center gap-2">
        <StatePill state={state} />
        {row?.wakes ? (
          <span className="text-faint">
            Wakes at{" "}
            {new Date(row.wakes * 1000).toLocaleTimeString([], {
              hour: "numeric",
              minute: "2-digit",
            })}
          </span>
        ) : null}
      </div>
      {words ? (
        <p className="text-muted line-clamp-3 text-pretty">{plain(words)}</p>
      ) : null}
    </div>
  );
}

function IssuesSection({ issues }: { issues: Issue[] }) {
  if (!issues.length) {
    return null;
  }
  return (
    <Section title="Issues">
      <div className="flex flex-wrap gap-2 pt-0.5">
        {counts(issues).map(({ state, count }) => (
          <span className="flex items-center gap-1.5" key={state}>
            <StatePill state={boardState(state)} />
            <span className="text-faint text-[12px] tabular-nums">{count}</span>
          </span>
        ))}
      </div>
    </Section>
  );
}

// The few that matter (needing the user, in trouble, at work) first, the rest behind their count.
function WorkersSection({ id, row }: { id: string; row?: BoardRow }) {
  const tasks = useZero((s) => s.tasks);
  const [all, setAll] = useState(false);
  const flip = useCallback(() => setAll((a) => !a), []);
  const team = [...(row?.team ?? [])]
    .filter((m) => m.session !== id)
    .sort((a, b) => (urgency[a.state] ?? 9) - (urgency[b.state] ?? 9));
  if (!team.length) {
    return null;
  }
  const pressing = team.filter((m) => (urgency[m.state] ?? 9) <= 2);
  const workers = all ? team : (pressing.length ? pressing : team).slice(0, 8);
  const more = team.length > workers.length || all;
  return (
    <Section
      action={
        more
          ? { label: all ? "Fewer" : `All ${team.length}`, run: flip }
          : undefined
      }
      title="Workers"
    >
      <ul className="-mx-2 flex flex-col">
        {workers.map((m) => {
          const task = tasks.find((t) => t.id === m.session);
          const quiet = ["done", "idle", "offline"].includes(m.state);
          return (
            <li className={quiet ? "opacity-60" : ""} key={m.session}>
              <Link
                className="hover:bg-hover flex min-h-8 items-center gap-2 rounded-lg px-2 pointer-coarse:min-h-11"
                onClick={closeOnPhone}
                params={{ id: m.session }}
                title={plain(m.needs ?? m.now ?? "")}
                to="/t/$id"
              >
                <span className="text-ink min-w-0 flex-1 truncate">
                  {task ? nameOf(task) : (m.place ?? "A worker")}
                </span>
                <StateIcon state={m.state} />
              </Link>
            </li>
          );
        })}
      </ul>
    </Section>
  );
}

// Properties (its facts) and Links (its own links and what it follows).
function LinkSections({
  id,
  conversation: c,
  row,
  fail,
}: {
  id: string;
  conversation?: Conversation;
  row?: BoardRow;
  fail: Fail;
}) {
  const { follows, read } = useFollowing(id);
  const teams = useZero((s) => s.integrations?.linearTeams) as
    | Record<string, string>
    | undefined;
  const unfollow = useCallback(
    (f: Followed) =>
      zero.call("unfollow", { session: id, topics: [f.topic] }).catch(fail),
    [id, fail]
  );
  const texts = [
    row?.needs,
    row?.now,
    ...(c?.items ?? [])
      .toReversed()
      .map((i) => ("text" in i.kind ? i.kind.text : null)),
  ];
  const own = ownLinks(
    c?.attributes ?? {},
    c?.ticket,
    follows,
    mentionedPR(texts),
    teams
  );
  const tickets: { ticket: string; done?: boolean }[] = sorted(
    c?.issues ?? row?.issues ?? []
  ).map((i) => ({ ticket: i.ticket, done: i.state === "done" }));
  if (c?.ticket && !tickets.some((t) => t.ticket === c.ticket)) {
    tickets.push({ ticket: c.ticket });
  }
  return (
    <>
      {own.facts.length ? (
        <Section title="Properties">
          <dl className="flex flex-col">
            {own.facts.map((f) => (
              <div className="flex min-h-8 items-center gap-2" key={f.label}>
                <dt className="text-faint w-24 shrink-0 truncate">{f.label}</dt>
                <dd className="text-ink min-w-0 truncate" title={f.value}>
                  {f.value}
                </dd>
              </div>
            ))}
          </dl>
        </Section>
      ) : null}
      {read ? (
        <Links
          groups={linkGroups(follows, tickets)}
          own={own.links}
          unfollow={unfollow}
        />
      ) : null}
    </>
  );
}

function LeftSection({
  id,
  left,
  now,
  fail,
}: {
  id: string;
  left: Left;
  now: number;
  fail: Fail;
}) {
  const stop = useCallback(
    (things?: string[]) =>
      zero
        .call("stopLeft", { session: id, ...(things && { args: { things } }) })
        .catch(fail),
    [id, fail]
  );
  const stopAll = useCallback(() => stop(), [stop]);
  return (
    <Section
      action={
        left.things.length > 1 ? { label: "Stop all", run: stopAll } : undefined
      }
      title="Left running"
    >
      <ul className="flex flex-col">
        {left.things.map((t) => (
          <LeftLine key={t.id} now={now} stop={stop} thing={t} />
        ))}
      </ul>
    </Section>
  );
}

function LeftLine({
  thing: t,
  now,
  stop,
}: {
  thing: Left["things"][number];
  now: number;
  stop: (things?: string[]) => void;
}) {
  const stopIt = useCallback(() => stop([t.id]), [stop, t.id]);
  return (
    <li className="flex min-h-11 items-center gap-2.5">
      <Icon
        className="text-muted size-[18px] shrink-0"
        name={leftIcons[t.kind]}
      />
      <span className="flex min-w-0 flex-1 flex-col">
        <span
          className="text-ink truncate font-mono text-[13px]"
          title={t.name}
        >
          {t.name || "A process"}
        </span>
        <span className="text-faint text-[12px] leading-4 tabular-nums">
          {ranFor(t.since, now)} · {t.memory > 0 ? bytes(t.memory) : "–"}
        </span>
      </span>
      <button className={pillButton} onClick={stopIt} type="button">
        Stop
      </button>
    </li>
  );
}

// The dev servers of its tree: its own and its workers'.
function ServersSection({
  id,
  now,
  fail,
}: {
  id: string;
  now: number;
  fail: Fail;
}) {
  const all = useServers();
  const tasks = useZero((s) => s.tasks);
  const servers = serversOf(all, [id, ...teamOf(tasks, id).map((t) => t.id)]);
  if (!servers.length) {
    return null;
  }
  return (
    <Section title="Servers">
      <ul className="flex flex-col gap-3">
        {servers.map((s) => (
          <ServerRow fail={fail} key={s.id} now={now} server={s} />
        ))}
      </ul>
    </Section>
  );
}

// What it follows, as last read: read again when the pane opens and on each `following` event. `read` once the first
// read answered or was refused: until then a link it follows would show as its own, then fold away.
function useFollowing(session: string) {
  const seen = useZero((s) => s.followingSeen ?? 0);
  const follows = useZero((s) => s.follows?.[session]);
  const [refused, setRefused] = useState<string | null>(null);
  useEffect(() => {
    // `seen` is the read's cue: each `following` event reads again.
    if (seen >= 0) {
      zero.loadFollowing(session).catch(() => setRefused(session));
    }
  }, [session, seen]);
  return { follows: follows ?? none, read: !!follows || refused === session };
}
const none: Followed[] = [];

// A flat section under a hairline: its 14/500 label, and an action at its end.
function Section({
  title,
  action,
  children,
}: {
  title: string;
  action?: { label: string; run: () => void };
  children: ReactNode;
}) {
  return (
    <section className="border-border-subtle flex flex-col gap-1 border-t py-3.5">
      <div className="flex h-6 items-center">
        <h3 className="text-muted flex-1 font-medium">{title}</h3>
        {action ? (
          <button className={endAction} onClick={action.run} type="button">
            {action.label}
          </button>
        ) : null}
      </div>
      {children}
    </section>
  );
}

// A server's log's last lines, read again with each read of the list; none for a port it only names.
function useServerLog(server: Server) {
  const reads = useServerReads();
  const [log, setLog] = useState("");
  const exposed = server.state === "exposed";
  useEffect(() => {
    if (exposed || reads < 0) {
      return;
    }
    let live = true;
    serverLog(server, SERVER_LINES).then(
      (text) => live && setLog(text),
      () => undefined
    );
    return () => {
      live = false;
    };
  }, [server, exposed, reads]);
  return exposed ? "" : log;
}

const serverFacts = (s: Server, now: number) =>
  [
    `Port ${s.port}`,
    s.state === "exposed"
      ? "Not started by Zero"
      : s.command.replace("{port}", String(s.port)),
    s.since && s.state !== "asleep" ? ranFor(s.since, now) : "",
    s.restarts ? `${s.restarts} restart${s.restarts === 1 ? "" : "s"}` : "",
  ]
    .filter(Boolean)
    .join(" · ");

// A dev server: its state, name and link; its port, command and how long it has run; its log's last lines; Restart
// (Wake for one asleep; not for a port it only names) and Stop.
function ServerRow({
  server: s,
  now,
  fail,
}: {
  server: Server;
  now: number;
  fail: Fail;
}) {
  const look = stateLook(s.state);
  const log = useServerLog(s);
  const [busy, setBusy] = useState(false);
  const act = useCallback(
    (op: "serverRestart" | "serverStop") => {
      setBusy(true);
      serverDo(op, s)
        .catch(fail)
        .finally(() => setBusy(false));
    },
    [s, fail]
  );
  const restart = useCallback(() => act("serverRestart"), [act]);
  const stop = useCallback(() => act("serverStop"), [act]);
  const exposed = s.state === "exposed";
  return (
    <li className="flex flex-col gap-1.5">
      <div className="flex min-h-8 items-center gap-2">
        <span
          className={`inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full bg-current/12 pr-2 pl-1.5 text-[12px] font-medium ${look.tint}`}
        >
          <span
            aria-hidden
            className="size-1.5 shrink-0 rounded-full bg-current"
          />
          <span className={look.text}>{look.word}</span>
        </span>
        <span className="text-ink min-w-0 truncate" title={s.cwd}>
          {s.name}
        </span>
        {linkOpens(s) || s.state === "stopping" ? (
          <a
            className={`${linkLook} text-ink ml-auto min-w-0 truncate`}
            href={s.link}
            rel="noreferrer"
            target="_blank"
            title={s.link}
          >
            {linkShown(s.link)}
          </a>
        ) : null}
      </div>
      <span className="text-faint truncate text-[12px] leading-4 tabular-nums">
        {serverFacts(s, now)}
      </span>
      {log ? (
        <pre
          className={`bg-code overflow-hidden rounded-lg px-2.5 py-2 font-mono text-[12px] leading-4 break-all whitespace-pre-wrap ${s.state === "failed" ? "text-state-red-text" : "text-muted"}`}
        >
          {log}
        </pre>
      ) : null}
      <div className="flex gap-2">
        {exposed ? null : (
          <button
            className={pillButton}
            disabled={busy}
            onClick={restart}
            type="button"
          >
            {s.state === "asleep" ? "Wake" : "Restart"}
          </button>
        )}
        <button
          className={pillButton}
          disabled={busy}
          onClick={stop}
          title={
            exposed
              ? "Forget it: its process isn't Zero's"
              : "Stop it and what it started"
          }
          type="button"
        >
          Stop
        </button>
      </div>
    </li>
  );
}

// Its own links, then what it follows by issue, what's about none and its channels; done or closed behind a count.
function Links({
  own,
  groups,
  unfollow,
}: {
  own: { title: string; url: string }[];
  groups: Groups;
  unfollow: (f: Followed) => void;
}) {
  const [more, setMore] = useState(false);
  const flip = useCallback(() => setMore((m) => !m), []);
  const live = groups.issues.filter((g) => !g.folded);
  const folded = groups.issues.filter((g) => g.folded);
  const other = groups.other.filter((f) => !f.closed);
  const closed = groups.other.filter((f) => f.closed);
  const hidden =
    folded.reduce(
      (n, g) =>
        n +
        (g.issue ? 1 : 0) +
        g.changes.reduce((m, ch) => m + ch.follows.length, 0),
      0
    ) + closed.length;
  const any =
    own.length ||
    groups.issues.length ||
    groups.other.length ||
    groups.channels.length;
  if (!any) {
    return null;
  }
  return (
    <Section title="Links">
      <div className="flex flex-col">
        {own.map((l) => (
          <Row key={l.url}>
            <a
              className={`${linkLook} text-ink truncate`}
              href={l.url}
              rel="noreferrer"
              target="_blank"
              title={l.url}
            >
              {l.title}
            </a>
          </Row>
        ))}
        {live.map((g) => (
          <IssueRows group={g} key={g.ticket} unfollow={unfollow} />
        ))}
        {other.map((f) => (
          <FollowRow follow={f} key={f.topic} unfollow={unfollow} />
        ))}
        {groups.channels.map((f) => (
          <Row follows={[f]} key={f.topic} unfollow={unfollow}>
            <a
              className={`${linkLook} text-ink truncate`}
              href={followUrl(f) || undefined}
              rel="noreferrer"
              target="_blank"
            >
              {followTitle(f)}
            </a>
          </Row>
        ))}
        {hidden > 0 && (
          <Fold
            open={more}
            toggle={flip}
            words={foldedWords(
              hidden,
              [own, live, other, groups.channels].some((l) => l.length)
            )}
          />
        )}
        {hidden > 0 && more ? (
          <>
            {folded.map((g) => (
              <IssueRows group={g} key={g.ticket} unfollow={unfollow} />
            ))}
            {closed.map((f) => (
              <FollowRow follow={f} key={f.topic} unfollow={unfollow} />
            ))}
          </>
        ) : null}
      </div>
    </Section>
  );
}

function IssueRows({
  group: g,
  unfollow,
}: {
  group: IssueLinks;
  unfollow: (f: Followed) => void;
}) {
  const [unfolded, setUnfolded] = useState(false);
  const unfold = useCallback(() => setUnfolded(true), []);
  const live = g.changes.filter((ch) => !ch.closed);
  const closed = g.changes.filter((ch) => ch.closed);
  const url = g.issue ? followUrl(g.issue) : "";
  return (
    <>
      <Row
        follows={g.issue ? [g.issue] : undefined}
        pill={g.issue?.state}
        unfollow={unfollow}
      >
        {url ? (
          <a
            className={`${linkLook} text-ink shrink-0`}
            href={url}
            rel="noreferrer"
            target="_blank"
            title={url}
          >
            {g.ticket}
          </a>
        ) : (
          <span className="text-ink shrink-0">{g.ticket}</span>
        )}
        {g.issue ? (
          <Name follow={g.issue} text={g.issue.name || followTitle(g.issue)} />
        ) : null}
      </Row>
      {[...live, ...(unfolded ? closed : [])].map((ch) => (
        <Row
          follows={ch.follows}
          key={ch.follows[0].topic}
          pill={ch.state}
          unfollow={unfollow}
        >
          <span className="flex shrink-0 gap-2">
            {ch.follows.map((f) => (
              <a
                className={`${linkLook} text-ink`}
                href={followUrl(f) || undefined}
                key={f.topic}
                rel="noreferrer"
                target="_blank"
                title={followUrl(f)}
              >
                {shown(followUrl(f) || f.topic)}
              </a>
            ))}
          </span>
          <Name follow={ch.follows.find((f) => f.error)} text={ch.name} />
        </Row>
      ))}
      {closed.length > 0 && !unfolded && (
        <Fold
          open={false}
          toggle={unfold}
          words={`${closed.reduce((n, ch) => n + ch.follows.length, 0)} ${closed.every((ch) => ch.state === "merged") ? "merged" : "closed"}`}
        />
      )}
    </>
  );
}

// A followed thing about no issue: a pull request or issue by its number and name, a thread by its line.
function FollowRow({
  follow: f,
  unfollow,
}: {
  follow: Followed;
  unfollow: (f: Followed) => void;
}) {
  const url = followUrl(f);
  return (
    <Row follows={[f]} pill={f.state} unfollow={unfollow}>
      {f.name ? (
        <>
          <a
            className={`${linkLook} text-ink shrink-0`}
            href={url || undefined}
            rel="noreferrer"
            target="_blank"
            title={url}
          >
            {source(f) === "github" ? shown(url) : f.topic.split("/").at(-1)}
          </a>
          <Name follow={f} text={f.name} />
        </>
      ) : (
        <a
          className={`${linkLook} text-ink truncate`}
          href={url || undefined}
          rel="noreferrer"
          target="_blank"
          title={url}
        >
          {followTitle(f)}
        </a>
      )}
    </Row>
  );
}

// A 32 px line (44 to a finger): its words, its state as a tag, and × to unfollow what it shows. With a pointer the ×
// shows on hover or focus over the tag's end, the tag's room kept, so nothing moves; on a touch screen both show.
function Row({
  pill,
  follows,
  unfollow,
  children,
}: {
  pill?: string;
  follows?: Followed[];
  unfollow?: (f: Followed) => void;
  children: ReactNode;
}) {
  const remove = useCallback(() => {
    for (const f of follows ?? []) {
      unfollow?.(f);
    }
  }, [follows, unfollow]);
  const removable = !!(follows?.length && unfollow);
  return (
    <div className="group/link flex min-h-8 items-center gap-2 pointer-coarse:min-h-11">
      <span className="flex min-w-0 flex-1 items-baseline gap-2">
        {children}
      </span>
      <span className="relative flex shrink-0 items-center gap-1">
        {pill ? (
          <span
            className={
              removable
                ? "group-focus-within/link:invisible group-hover/link:invisible pointer-coarse:visible"
                : ""
            }
          >
            <Tag state={pill} />
          </span>
        ) : null}
        {removable ? (
          <button
            aria-label="Unfollow"
            className={`text-muted hover:bg-hover hover:text-ink size-6 items-center justify-center rounded-md group-hover/link:opacity-100 focus-visible:opacity-100 pointer-coarse:static pointer-coarse:-mr-2.5 pointer-coarse:size-11 pointer-coarse:opacity-100 ${pill ? "absolute inset-y-0 right-0 my-auto flex opacity-0" : "flex opacity-0"}`}
            onClick={remove}
            title="Unfollow"
            type="button"
          >
            <Icon className="size-3" name="xmark" />
          </button>
        ) : null}
      </span>
    </div>
  );
}

// A thing's name, cut at its end; while reading it fails, that.
function Name({ follow, text }: { follow?: Followed; text: string }) {
  if (follow?.error) {
    return (
      <span className="text-faint truncate" title={follow.error}>
        Can't reach {service[source(follow)] ?? source(follow)} · retrying
      </span>
    );
  }
  return <span className="text-faint truncate">{text}</span>;
}

// A state as a 22 px tag: GitHub's in GitHub's colours, an issue's status grey, as each team names its own.
const tagTints: Record<string, string> = {
  open: "bg-green/12 text-green",
  merged: "bg-state-purple/12 text-state-purple-text",
  closed: "bg-state-red/12 text-state-red-text",
};
function Tag({ state }: { state: string }) {
  return (
    <span
      className={`inline-flex h-[22px] items-center rounded-full px-2 text-[12px] font-medium ${tagTints[state] ?? "bg-hover text-muted"}`}
    >
      {state.charAt(0).toUpperCase() + state.slice(1)}
    </span>
  );
}

function Fold({
  open,
  toggle,
  words,
}: {
  open: boolean;
  toggle: () => void;
  words: string;
}) {
  return (
    <button
      aria-expanded={open}
      className="text-faint hover:text-ink -mx-2 flex min-h-8 items-center gap-2 self-start rounded-lg px-2 pointer-coarse:min-h-11"
      onClick={toggle}
      type="button"
    >
      <Icon
        className={`size-3 transition-transform duration-150 ${open ? "rotate-90" : ""}`}
        name="chevron-right"
      />
      {words}
    </button>
  );
}
