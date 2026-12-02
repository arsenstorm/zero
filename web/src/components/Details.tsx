import { Link } from "@tanstack/react-router";
import { type ReactNode, useEffect, useState } from "react";
import { defaultBrowser, extensions, takesPicks } from "../lib/browsers";
import { bytes, type Followed, type Groups, followTitle, followUrl, type IssueLinks, linkGroups, mentionedPR, ownLinks, shown, source, usesTotal } from "../lib/details";
import { boardState, counts, sorted } from "../lib/issues";
import { capital, listed, modelName, providerName, readable, rowOf, startAdvisor, withAdded } from "../lib/models";
import { windowUsed } from "../lib/rail";
import { type BoardRow, type BoardState, type Conversation, type Member, errorText, nameOf, useZero, zero } from "../lib/zero";
import { useMinute } from "./IssueStrip";
import { LeftRow } from "./LeftRunning";
import { usePane } from "./pane";
import { plain } from "../lib/plain";
import { StateIcon, StatePill } from "./StateIcon";
import { Icon } from "./ui/icon";
import { textAction } from "./ui/look";
import { picked, Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./ui/select";

const link = "font-medium underline decoration-dashed decoration-faint underline-offset-4 transition-colors duration-150 hover:decoration-muted";
const urgency: Partial<Record<BoardState, number>> = { needsYou: 0, trouble: 1, blocked: 1, working: 2, inTerminal: 2 };
const service: Record<string, string> = { github: "GitHub", linear: "Linear", slack: "Slack" };

// The task's details, as the Mac's TaskDetails: its status in words and when it wakes, its issues and workers, its
// properties and links (what it follows, unfollowed with ×), what it left running (Stop, Stop all), the agent on it
// and where it works. Beside the conversation on a wide screen, over it on a phone; nothing hides behind a hover there.
export default function Details({
  conversation: c,
  row,
  member,
  onClose,
}: { conversation: Conversation; row?: BoardRow; member?: Member; onClose: () => void }) {
  const id = c.id;
  const pane = usePane(onClose);
  const follows = useFollowing(id);
  const left = useZero((s) => s.left?.[id]);
  const uses = useZero((s) => s.uses?.[id]);
  const tasks = useZero((s) => s.tasks);
  const teams = useZero((s) => s.integrations?.linearTeams) as Record<string, string> | undefined;
  const [failed, setFailed] = useState<string | null>(null);
  const said = (e: unknown) => setFailed(errorText(e));
  const now = useMinute();

  const state = row ? (row.own ?? row.state) : member?.state;
  const answer = c.items.findLast((i) => i.kind.type === "agent");
  const firstLine = answer && "text" in answer.kind ? answer.kind.text.trim().split("\n")[0] : "";
  const note = (row ?? member)?.now;
  const words = row?.trouble ?? (row ?? member)?.needs ?? (note && note !== firstLine ? note : null);
  const team = [...(row?.team ?? [])].filter((m) => m.session !== id).sort((a, b) => (urgency[a.state] ?? 9) - (urgency[b.state] ?? 9));
  // The few that matter (needing the user, in trouble, at work) first, the rest behind their count.
  const [allWorkers, setAllWorkers] = useState(false);
  const pressing = team.filter((m) => (urgency[m.state] ?? 9) <= 2);
  const workers = allWorkers ? team : (pressing.length ? pressing : team).slice(0, 8);
  const issues = c.issues ?? row?.issues ?? [];

  const texts = [row?.needs, row?.now, ...c.items.toReversed().map((i) => ("text" in i.kind ? i.kind.text : null))];
  const own = ownLinks(c.attributes ?? {}, c.ticket, follows, mentionedPR(texts), teams);
  const tickets: { ticket: string; done?: boolean }[] = sorted(issues).map((i) => ({ ticket: i.ticket, done: i.state === "done" }));
  if (c.ticket && !tickets.some((t) => t.ticket === c.ticket)) tickets.push({ ticket: c.ticket });
  const groups = linkGroups(follows, tickets);
  const unfollow = (f: Followed) => zero.call("unfollow", { session: id, topics: [f.topic] }).catch(said);
  const stop = (things?: string[]) => zero.call("stopLeft", { session: id, ...(things && { args: { things } }) }).catch(said);

  return (
    <aside
      ref={pane.ref}
      onKeyDown={pane.onKeyDown}
      aria-label="The task's details"
      className="fixed inset-0 z-30 flex flex-col bg-page pt-[env(safe-area-inset-top)] md:static md:z-auto md:w-[360px] md:shrink-0 md:border-l md:border-line md:pt-0"
    >
      <div className="flex h-12 shrink-0 items-center gap-1 border-b border-line pr-2 pl-4 md:h-[38px]">
        <h2 className="flex-1 text-[13px] font-medium">Details</h2>
        <button type="button" onClick={pane.close} aria-label="Close the details" className="flex size-11 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-7">
          <Icon name="xmark" className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto overscroll-contain px-5 pt-4 pb-6 text-[13px]">
        {failed && (
          <p role="alert" className="mb-2 text-red">
            Zero couldn't do that: {failed}
          </p>
        )}
        {state && (
          <div className="flex flex-col gap-2">
            <div className="flex items-center gap-2">
              <StatePill state={state} />
              {row?.wakes ? <span className="text-muted">Wakes at {new Date(row.wakes * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}</span> : null}
            </div>
            {words && <p className="line-clamp-3 text-pretty text-muted">{plain(words)}</p>}
          </div>
        )}
        {issues.length > 0 && (
          <Section title="Issues">
            <div className="flex flex-wrap gap-1.5">
              {counts(issues).map(({ state, count }) => (
                <span key={state} className="flex items-center gap-1">
                  <StatePill state={boardState(state)} />
                  <span className="text-muted tabular-nums">{count}</span>
                </span>
              ))}
            </div>
          </Section>
        )}
        {team.length > 0 && (
          <Section
            title="Workers"
            action={team.length > workers.length || allWorkers ? { label: allWorkers ? "Fewer" : `All ${team.length}`, run: () => setAllWorkers(!allWorkers) } : undefined}
          >
            <ul className="-mx-2 flex flex-col">
              {workers.map((m) => {
                const task = tasks.find((t) => t.id === m.session);
                const latest = m.needs ?? m.now;
                return (
                  <li key={m.session} className={["done", "idle", "offline"].includes(m.state) ? "opacity-60" : ""}>
                    <Link
                      to="/t/$id"
                      params={{ id: m.session }}
                      // Over the page on a phone: the worker's page shows instead.
                      onClick={() => matchMedia("(max-width: 767px)").matches && onClose()}
                      className="flex items-start gap-2 rounded-lg px-2 py-1 transition-colors duration-150 hover:bg-hover"
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-medium">{task ? nameOf(task) : (m.place ?? "A worker")}</span>
                        {latest && <span className="line-clamp-2 text-muted">{plain(latest)}</span>}
                      </span>
                      <StateIcon state={m.state} />
                    </Link>
                  </li>
                );
              })}
            </ul>
          </Section>
        )}
        {own.facts.length > 0 && (
          <Section title="Properties">
            <dl className="grid grid-cols-[88px_1fr] gap-x-3 gap-y-2">
              {own.facts.map((f) => (
                <Property key={f.label} name={f.label}>
                  <span className="block truncate" title={f.value}>
                    {f.value}
                  </span>
                </Property>
              ))}
            </dl>
          </Section>
        )}
        <Links own={own.links} groups={groups} unfollow={unfollow} />
        {left && left.things.length > 0 && (
          <Section title="Left running" action={left.things.length > 1 ? { label: "Stop all", run: () => stop() } : undefined}>
            <ul className="flex flex-col gap-1.5">
              {left.things.map((t) => (
                <LeftRow key={t.id} thing={t} now={now} stop={() => stop([t.id])} />
              ))}
            </ul>
          </Section>
        )}
        <Section title="Agent">
          <dl className="grid grid-cols-[88px_1fr] gap-x-3 gap-y-2">
            <Property name="Model">
              <ModelName conversation={c} />
            </Property>
            <Property name="Permissions">
              {c.permissions === "unrestricted" ? (
                <span className="flex items-center gap-1.5" title="Anything, without asking">
                  <Icon name="bolt-lightning" fill="glyph" className="size-3 text-orange" />
                  Unrestricted
                </span>
              ) : (
                <span className="flex items-center gap-1.5" title={`${providerName[c.provider] ?? c.provider} decides what's safe, and asks you the rest`}>
                  <Icon name="wand-sparkle" className="size-3 text-muted" />
                  Auto
                </span>
              )}
            </Property>
            <Account conversation={c} now={now} />
            {!row?.device && <TaskBrowser session={id} fail={said} />}
            <Property name="Uses">
              {uses ? (
                <span
                  className="tabular-nums"
                  title={[
                    [providerName[c.provider] ?? c.provider, uses.cli],
                    ["MCP servers", uses.mcp],
                    ["commands", uses.commands],
                  ]
                    .filter(([, p]) => (p as typeof uses.cli).memory > 0)
                    .map(([name, p]) => `${name} ${bytes((p as typeof uses.cli).memory)}`)
                    .join(" · ")}
                >
                  {bytes(usesTotal(uses).memory)} · {Math.round(usesTotal(uses).cpu)}% CPU
                </span>
              ) : (
                <span className="text-muted" title="Its agent is parked until there's work">
                  Nothing running
                </span>
              )}
            </Property>
          </dl>
        </Section>
        <Section title="Folder">
          <dl className="grid grid-cols-[88px_1fr] gap-x-3 gap-y-2">
            <Property name="Where">
              <span className="block truncate" title={row?.path ?? c.cwd}>
                {row?.place || c.place || c.cwd.replace(/^\/Users\/[^/]+/, "~")}
              </span>
            </Property>
            {c.branch && (
              <Property name="Branch">
                <span className="block truncate" title={c.branch}>
                  {c.branch}
                </span>
              </Property>
            )}
          </dl>
        </Section>
      </div>
    </aside>
  );
}

// What it follows: as last read (none before the first read), read again when the pane opens and on each `following`
// event.
function useFollowing(session: string) {
  const seen = useZero((s) => s.followingSeen ?? 0);
  const follows = useZero((s) => s.follows?.[session]);
  useEffect(() => {
    zero.loadFollowing(session).catch(() => {});
  }, [session, seen]);
  return follows ?? none;
}
const none: Followed[] = [];

function Section({ title, action, children }: { title: string; action?: { label: string; run: () => void }; children: ReactNode }) {
  return (
    <section className="pt-5">
      <div className="mb-2 flex items-center">
        <h3 className="flex-1 font-semibold">{title}</h3>
        {action && (
          <button type="button" onClick={action.run} className={`${textAction} text-[12px]`}>
            {action.label}
          </button>
        )}
      </div>
      {children}
    </section>
  );
}

function Property({ name, children }: { name: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted">{name}</dt>
      <dd className="min-w-0">{children}</dd>
    </>
  );
}

function ModelName({ conversation: c }: { conversation: Conversation }) {
  const own = useZero((s) => s.models[c.provider]);
  const added = useZero((s) => s.settings?.models);
  const models = withAdded(c.provider, own ?? [], added);
  const advising = startAdvisor(c.provider, models, c.model, c.advisor ?? "");
  const advisor = advising ? capital(advising) : null;
  // As the composer's chip (ModelSelector): "Default" isn't a row of its own; a row by what it runs now, when said.
  const row = rowOf(listed(models), c.model === "default" ? null : c.model);
  const name = [row ? (row.resolved ? readable(row.resolved) : row.name) : modelName(c.provider, models, c.model), c.effort && capital(c.effort)].filter(Boolean).join(" · ") + (advisor ? ` + ${advisor}` : "");
  return (
    <span className="block truncate" title={[providerName[c.provider] ?? c.provider, c.model].filter(Boolean).join(" · ")}>
      {name}
    </span>
  );
}

// The browser its agent's calls go to (zero-beta's paired extensions), and with two or more paired, another picked for
// it (browserPick, as the agent's browser_select). Which one zerod uses is read while the pane is open, as connections
// come and go.
function TaskBrowser({ session, fail }: { session: string; fail: (e: unknown) => void }) {
  const devices = useZero((s) => s.devices);
  const status = useZero((s) => s.status);
  // zerod's list: the connected browsers and, asleep, the task's own pick (`connected: false`); `used` on the one its
  // next call goes to. null until first read: nothing is said before.
  const [rows, setRows] = useState<{ id: string; used: boolean; connected?: boolean }[] | null>(null);
  // The user's order (Settings › Browsers), read once: with no row used, its default sleeps, and is named from it.
  const [order, setOrder] = useState<string[] | undefined>();
  useEffect(() => {
    if (status !== "ready") return;
    if (!devices) zero.loadDevices().catch(() => {});
    zero.call("browserSettings").then((k) => setOrder((k as { order?: string[] }).order), () => {});
    const read = () => zero.call("browsers", { session }).then((list) => setRows(list as typeof rows), () => {});
    read();
    const every = setInterval(read, 3000);
    return () => clearInterval(every);
  }, [session, status]);
  const browsers = extensions(devices ?? [], order);
  if (!browsers.length) return null;
  if (!rows) return <Property name="Browser">{"\u00a0"}</Property>;
  const on = (key: string) => rows.some((b) => b.id === key && b.connected !== false);
  const shown =
    rows.find((b) => b.used)?.id ?? defaultBrowser(browsers, order, rows.filter((b) => b.connected !== false).map((b) => b.id))?.key ?? null;
  // As Settings › Browsers says it: a dot, the name, and after it, muted, whether it's connected.
  const label = (key: string) => (
    <span className="flex min-w-0 items-center gap-1.5">
      <span aria-hidden className={`size-1.5 shrink-0 rounded-full ${on(key) ? "bg-green" : "bg-ink/20"}`} />
      {/* The name first: in a narrow pane the state is cut before it (the dot still says it). */}
      <span className="max-w-full shrink-0 truncate">{browsers.find((d) => d.key === key)?.name ?? "A browser"}</span>
      {/* The space isn't drawn between flex items (the gap is), but it's read: "Chrome on M1 · not connected". */}
      {!on(key) && " "}
      {!on(key) && <span className="min-w-0 truncate text-muted">· not connected</span>}
    </span>
  );
  if (browsers.length === 1 || !takesPicks(rows))
    return <Property name="Browser">{shown ? label(shown) : <span className="text-muted">None connected</span>}</Property>;
  return (
    <Property name="Browser">
      <Select
        items={Object.fromEntries(browsers.map((d) => [d.key, d.name + (on(d.key) ? "" : " · not connected")]))}
        value={shown}
        onValueChange={picked((key: string) => {
          setRows([...rows.filter((b) => b.id !== key).map((b) => ({ ...b, used: false })), { id: key, used: true, connected: on(key) }]);
          zero.call("browserPick", { session, browser: key }).catch(fail);
        })}
      >
        <SelectTrigger
          aria-label="Browser"
          title={shown ? browsers.find((d) => d.key === shown)?.name + (on(shown) ? "" : " · not connected") : undefined}
          className="-my-2 -ml-3 h-9 max-w-full text-[length:inherit] text-ink md:h-9"
        >
          <SelectValue placeholder="None connected" className={shown ? "" : "text-muted"}>
            {(key: string | null) => (key ? label(key) : "None connected")}
          </SelectValue>
        </SelectTrigger>
        <SelectContent>
          {browsers.map((d) => (
            <SelectItem key={d.key} value={d.key}>
              {d.name + (on(d.key) ? "" : " · not connected")}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Property>
  );
}

// The account it runs as, and how much of its five hours is used (its first window that isn't the week's).
function Account({ conversation: c, now }: { conversation: Conversation; now: number }) {
  const accounts = useZero((s) => s.accounts);
  useEffect(() => {
    if (!accounts) zero.signIns().catch(() => {});
  }, [!accounts]);
  const signin = accounts?.signins.find((s) => s.id === c.signin);
  // A line kept while they load, so Uses and Folder under it don't move when it comes.
  if (!accounts && c.signin) return <Property name="Account">{"\u00a0"}</Property>;
  if (!signin) return null;
  const window = accounts?.usage[signin.id]?.windows.find((w) => w.name !== "7 days");
  const used = window ? windowUsed(window, now / 1000) : null;
  return (
    <Property name="Account">
      <span className="flex min-w-0 items-center gap-2">
        <span className="truncate">{[signin.label, signin.plan].filter(Boolean).join(" · ")}</span>
        {used !== null && (
          <>
            <span aria-hidden className="h-1 w-11 shrink-0 overflow-hidden rounded-full bg-hover">
              <span className="block h-full rounded-full bg-muted" style={{ width: `${Math.min(1, used) * 100}%` }} />
            </span>
            <span className="shrink-0 text-muted tabular-nums">{Math.round(used * 100)}% of 5 hours</span>
          </>
        )}
      </span>
    </Property>
  );
}

// Its own links, then what it follows by issue, what's about none and its channels; done or closed behind a count.
function Links({ own, groups, unfollow }: { own: { title: string; url: string }[]; groups: Groups; unfollow: (f: Followed) => void }) {
  const [unfolded, setUnfolded] = useState<Set<string>>(new Set());
  const toggle = (key: string) => setUnfolded((s) => (s.has(key) ? new Set([...s].filter((k) => k !== key)) : new Set([...s, key])));
  const live = groups.issues.filter((g) => !g.folded);
  const folded = groups.issues.filter((g) => g.folded);
  const other = groups.other.filter((f) => !f.closed);
  const closed = groups.other.filter((f) => f.closed);
  const hidden = folded.reduce((n, g) => n + (g.issue ? 1 : 0) + g.changes.reduce((m, c) => m + c.follows.length, 0), 0) + closed.length;
  if (!own.length && !groups.issues.length && !groups.other.length && !groups.channels.length) return null;
  const issue = (g: IssueLinks) => <IssueRows key={g.ticket} group={g} unfolded={unfolded.has(g.ticket)} toggle={() => toggle(g.ticket)} unfollow={unfollow} />;
  return (
    <Section title="Links">
      {/* On touch the lines are 44 px tall: no gaps between them, as a menu's rows. */}
      <div className="flex flex-col gap-3 pointer-coarse:gap-0">
        {own.map((l) => (
          <Row key={l.url}>
            <a href={l.url} target="_blank" rel="noreferrer" title={l.url} className={`${link} truncate`}>
              {l.title}
            </a>
          </Row>
        ))}
        {live.map(issue)}
        {(other.length > 0 || groups.channels.length > 0) && (
          <div className="flex flex-col gap-1 pointer-coarse:gap-0">
            {other.map((f) => (
              <FollowRow key={f.topic} follow={f} unfollow={unfollow} />
            ))}
            {groups.channels.length > 0 && (
              <div className="flex flex-wrap gap-x-3 gap-y-1 pointer-coarse:gap-y-0">
                {groups.channels.map((f) => (
                  <span key={f.topic} className="group/chip flex items-center gap-0.5 pointer-coarse:min-h-11">
                    <a href={followUrl(f) || undefined} target="_blank" rel="noreferrer" className={link}>
                      {followTitle(f)}
                    </a>
                    <Unfollow follow={f} unfollow={unfollow} />
                  </span>
                ))}
              </div>
            )}
          </div>
        )}
        {hidden > 0 && (
          <>
            <Fold open={unfolded.has("more")} toggle={() => toggle("more")} words={`${hidden} more, done or closed`} />
            {unfolded.has("more") && (
              <>
                {folded.map(issue)}
                {closed.map((f) => (
                  <FollowRow key={f.topic} follow={f} unfollow={unfollow} />
                ))}
              </>
            )}
          </>
        )}
      </div>
    </Section>
  );
}

function IssueRows({ group: g, unfolded, toggle, unfollow }: { group: IssueLinks; unfolded: boolean; toggle: () => void; unfollow: (f: Followed) => void }) {
  const live = g.changes.filter((c) => !c.closed);
  const closed = g.changes.filter((c) => c.closed);
  const url = g.issue ? followUrl(g.issue) : "";
  return (
    <div className="flex flex-col gap-1 pointer-coarse:gap-0">
      <Row pill={g.issue?.state} follow={g.issue} unfollow={unfollow}>
        {url ? (
          <a href={url} target="_blank" rel="noreferrer" title={url} className={`${link} shrink-0`}>
            {g.ticket}
          </a>
        ) : (
          <span className="shrink-0">{g.ticket}</span>
        )}
        {g.issue && <Name follow={g.issue} text={g.issue.name || followTitle(g.issue)} />}
      </Row>
      {[...live, ...(unfolded ? closed : [])].map((c) => (
        <Row key={c.follows[0].topic} pill={c.state} gone={() => c.follows.forEach(unfollow)}>
          <span className="flex shrink-0 gap-1.5">
            {c.follows.map((f) => (
              <a key={f.topic} href={followUrl(f) || undefined} target="_blank" rel="noreferrer" title={followUrl(f)} className={link}>
                {shown(followUrl(f) || f.topic)}
              </a>
            ))}
          </span>
          <Name follow={c.follows.find((f) => f.error)} text={c.name} />
        </Row>
      ))}
      {closed.length > 0 && !unfolded && (
        <Fold open={false} toggle={toggle} words={`${closed.reduce((n, c) => n + c.follows.length, 0)} ${closed.every((c) => c.state === "merged") ? "merged" : "closed"}`} />
      )}
    </div>
  );
}

// A followed thing about no issue: a pull request or issue by its number and name, a thread by its line.
function FollowRow({ follow: f, unfollow }: { follow: Followed; unfollow: (f: Followed) => void }) {
  const url = followUrl(f);
  return (
    <Row pill={f.state} follow={f} unfollow={unfollow}>
      {f.name ? (
        <>
          <a href={url || undefined} target="_blank" rel="noreferrer" title={url} className={`${link} shrink-0`}>
            {source(f) === "github" ? shown(url) : f.topic.split("/").at(-1)}
          </a>
          <Name follow={f} text={f.name} />
        </>
      ) : (
        <a href={url || undefined} target="_blank" rel="noreferrer" title={url} className={`${link} truncate`}>
          {followTitle(f)}
        </a>
      )}
    </Row>
  );
}

// A line: its words, its state as a pill (GitHub's colours for a pull request's), and × to unfollow. With a pointer the
// × shows on hover or focus, over the pill's end, the pill's room kept, so nothing moves; on a touch screen both show,
// the line 44 px tall and the × 44 px to hit.
function Row({ pill, follow, unfollow, gone, children }: { pill?: string; follow?: Followed; unfollow?: (f: Followed) => void; gone?: () => void; children: ReactNode }) {
  const remove = gone ?? (follow && unfollow ? () => unfollow(follow) : undefined);
  return (
    <div className="group/link flex min-h-5 items-center gap-2 pointer-coarse:min-h-11">
      <span className="flex min-w-0 flex-1 items-baseline gap-2">{children}</span>
      <span className="relative flex shrink-0 items-center gap-1">
        {pill && (
          <span className={remove ? "group-hover/link:invisible group-focus-within/link:invisible pointer-coarse:visible" : ""}>
            <Pill state={pill} />
          </span>
        )}
        {remove && (
          <button
            type="button"
            onClick={remove}
            aria-label="Unfollow"
            title="Unfollow"
            className={`size-[18px] items-center justify-center rounded-md text-muted hover:bg-hover hover:text-ink ${pill ? "absolute inset-y-0 right-0 my-auto flex opacity-0 group-hover/link:opacity-100 focus-visible:opacity-100 pointer-coarse:static pointer-coarse:size-11 pointer-coarse:-mr-[13px] pointer-coarse:opacity-100" : "flex opacity-0 group-hover/link:opacity-100 focus-visible:opacity-100 pointer-coarse:size-11 pointer-coarse:-mr-[13px] pointer-coarse:opacity-100"}`}
          >
            <Icon name="xmark" className="size-3" />
          </button>
        )}
      </span>
    </div>
  );
}

function Unfollow({ follow, unfollow }: { follow: Followed; unfollow: (f: Followed) => void }) {
  return (
    <button
      type="button"
      onClick={() => unfollow(follow)}
      aria-label={`Unfollow ${followTitle(follow)}`}
      title="Unfollow"
      className="flex size-4 items-center justify-center rounded text-muted opacity-0 group-hover/chip:opacity-100 focus-visible:opacity-100 pointer-coarse:size-11 pointer-coarse:-mr-3 pointer-coarse:opacity-100"
    >
      <Icon name="xmark" className="size-2.5" />
    </button>
  );
}

// A thing's name, cut at its end; while reading it fails, that.
function Name({ follow, text }: { follow?: Followed; text: string }) {
  if (follow?.error)
    return (
      <span className="truncate text-faint" title={follow.error}>
        Can't reach {service[source(follow)] ?? source(follow)} · retrying
      </span>
    );
  return <span className="truncate text-muted">{text}</span>;
}

// GitHub's states in GitHub's colours; an issue's status grey, as each team names its own.
function Pill({ state }: { state: string }) {
  const tint = ({ merged: "text-purple", open: "text-green", closed: "text-red" } as Record<string, string>)[state] ?? "text-muted";
  return <span className={`inline-flex h-5 items-center rounded-full bg-current/12 px-2 text-[12px] font-medium ${tint}`}><span className="text-ink">{capital(state)}</span></span>;
}

function Fold({ open, toggle, words }: { open: boolean; toggle: () => void; words: string }) {
  return (
    <button type="button" onClick={toggle} aria-expanded={open} className="flex min-h-5 items-center gap-2 self-start text-muted pointer-coarse:min-h-11 transition-colors duration-150 hover:text-ink">
      <Icon name="chevron-right" className={`size-2.5 transition-transform duration-150 ${open ? "rotate-90" : ""}`} />
      {words}
    </button>
  );
}
