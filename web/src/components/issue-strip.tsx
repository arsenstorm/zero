import { Link } from "@tanstack/react-router";
import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { age, boardState, counts, kept, sorted } from "../lib/issues";
import { withKeys } from "../lib/with-keys";
import {
  type Ask,
  askTask,
  type Issue,
  type Summary,
  stateTitle,
  useZero,
  waiting,
  zero,
} from "../lib/zero";
import { One } from "./ask-card";
import { StateIcon, StatePill, stateTint } from "./state-icon";
import { Anchor } from "./ui/anchor";
import { Icon } from "./ui/icon";

const PULL = /\/(?<repo>[^/]+)\/pull\/(?<number>\d+)/u;

// A lead's issues (`zero issue`) as one live board over the top of its conversation, as the Mac's IssueStrip. Closed,
// a 36 px strip: a bar of how far they've come and the first that's on the user. Opened, the board drops over the
// page: a row per issue in zerod's order, kept so while open, a changed cell lit a moment; a row opened shows its
// worker's ask (answerable there), the states it went through and the way to its worker. One issue, and the strip is
// its row. `lead`: the task whose issues they are, for each one's worker, open ask and PR.
export function IssueStrip({
  issues,
  lead,
}: {
  issues: Issue[];
  lead: string;
}) {
  const known = useKnown(lead);
  const lit = useLit(issues);
  const [opened, setOpened] = useState(false);
  const [order, setOrder] = useState<string[]>([]);
  const [expanded, setExpanded] = useState<string | null>(null);
  const now = useMinute();
  const strip = useRef<HTMLButtonElement | null>(null);
  const toggle = useCallback(() => {
    if (opened) {
      setExpanded(null);
    } else {
      setOrder(sorted(issues).map((i) => i.ticket));
    }
    setOpened(!opened);
  }, [opened, issues]);
  const expand = useCallback(
    (ticket: string) => setExpanded((was) => (was === ticket ? null : ticket)),
    []
  );
  const key = useCallback(
    (e: KeyboardEvent) => {
      // Closed from the keyboard, the focus goes back to the strip: the row it was on goes with the board.
      if (e.key !== "Escape" || !opened) {
        return;
      }
      toggle();
      strip.current?.focus();
    },
    [opened, toggle]
  );
  const solo = issues.length === 1 ? issues[0] : null;
  const names = [
    ...new Set(issues.flatMap((i) => (i.fields ?? []).map((f) => f.name))),
  ];

  return (
    // Level with the task's title in the top bar on a wide page, unless the title reaches it (useCrowded); under it else.
    <div className="pointer-events-none absolute inset-x-0 top-0 z-10 px-3 pt-2 md:top-[42px] md:px-[22px] xl:top-0 xl:pt-[5px] xl:group-data-crowded/page:top-[42px] xl:group-data-crowded/page:pt-2">
      {/* biome-ignore lint/a11y/noNoninteractiveElementInteractions: Escape from any row inside closes the panel, as it bubbles here (allowed by the user, 2026-12-04) */}
      <section
        aria-label="Issues"
        className={`border-stroke bg-composer pointer-events-auto mx-auto max-w-[796px] overflow-hidden rounded-xl border ${opened || expanded ? "shadow-card" : ""}`}
        onKeyDown={key}
      >
        {solo ? (
          <Row
            expand={expand}
            issue={solo}
            known={known}
            lit={lit[solo.ticket]}
            now={now}
            open={expanded === solo.ticket}
            solo
          />
        ) : (
          <>
            <Strip
              button={strip}
              issues={issues}
              known={known}
              opened={opened}
              toggle={toggle}
            />
            {opened ? (
              // Opening, it eases down 180 ms, as the Mac's (none under reduced motion).
              <div className="border-stroke grid max-h-[calc(60vh-36px)] grid-rows-[1fr] overflow-y-auto border-t transition-[grid-template-rows] duration-[180ms] ease-out motion-reduce:transition-none starting:grid-rows-[0fr]">
                <div className="min-h-0">
                  <div
                    aria-hidden
                    className="bg-hover hidden px-4 py-[7px] text-xs font-medium md:grid"
                    style={columns(names)}
                  >
                    <span>State</span>
                    <span>Issue</span>
                    <span>PR</span>
                    <span>Where it stands</span>
                    <span>Needs you</span>
                    {names.map((name) => (
                      <span className="truncate" key={name}>
                        {name}
                      </span>
                    ))}
                    <span />
                  </div>
                  {kept(issues, order).map((issue) => (
                    <Row
                      expand={expand}
                      issue={issue}
                      key={issue.ticket}
                      known={known}
                      lit={lit[issue.ticket]}
                      names={names}
                      now={now}
                      open={expanded === issue.ticket}
                    />
                  ))}
                </div>
              </div>
            ) : null}
          </>
        )}
      </section>
    </div>
  );
}

// The board's columns, as the Mac's: state, issue, PR, where it stands, needs you, the lead's own, its age.
const columns = (names: string[]) =>
  ({
    gridTemplateColumns: `96px 70px 126px 1fr 140px ${names.map(() => "80px ").join("")}28px`,
    columnGap: 12,
  }) as CSSProperties;

function Strip({
  issues,
  opened,
  toggle,
  button,
  known,
}: {
  issues: Issue[];
  opened: boolean;
  toggle: () => void;
  button: RefObject<HTMLButtonElement | null>;
  known: Known;
}) {
  // What's on the user: one with an ask to answer first.
  const theirs = sorted(issues).filter(
    (i) => i.state === "you" || i.state === "over"
  );
  const first = theirs.find((i) => known.ask(i)) ?? theirs[0];
  const all = counts(issues);
  const done = all.find((c) => c.state === "done")?.count ?? 0;
  return (
    <button
      aria-expanded={opened}
      className="hover:bg-hover active:bg-hover flex h-11 w-full items-center gap-2.5 px-3.5 text-left text-[12.5px] transition-colors duration-150 md:h-9"
      onClick={toggle}
      ref={button}
      type="button"
    >
      {/* How far they've come: a segment per state, done first, each as wide as its share. */}
      <span
        aria-hidden
        className="flex h-[5px] w-[120px] shrink-0 gap-[1.5px] overflow-hidden rounded-full max-md:hidden"
        title={all
          .map(
            (c) => `${c.count} ${stateTitle(boardState(c.state)).toLowerCase()}`
          )
          .join(" · ")}
      >
        {[...all].reverse().map((c) => (
          <span
            className={`min-w-[3px] ${segment(c.state)}`}
            key={c.state}
            style={{ flexGrow: c.count }}
          />
        ))}
      </span>
      <span className="text-muted shrink-0 tabular-nums">
        {done} of {issues.length} done
      </span>
      {first ? (
        <>
          <span aria-hidden className="bg-stroke mx-0.5 h-4 w-px shrink-0" />
          {first.state === "you" ? (
            <Icon
              className="text-blue size-3 shrink-0"
              name="circle-question"
            />
          ) : null}
          <span className="text-muted shrink-0">{first.ticket}</span>
          <span className="min-w-0 truncate font-medium">
            {known.needs(first) || first.text}
          </span>
        </>
      ) : null}
      <Icon
        className={`text-muted ml-auto size-3.5 shrink-0 transition-transform duration-150 ${opened ? "rotate-180" : ""}`}
        name="chevron-down"
      />
      <span className="sr-only">
        {opened ? "Hide the issues" : "Show the issues"}
      </span>
    </button>
  );
}

const segment = (state: Issue["state"]) => {
  const tint = stateTint(boardState(state));
  return tint === "text-faint" || tint === "text-muted"
    ? "bg-muted/30"
    : `${tint} bg-current/70`;
};

// One issue: on the board, under its headings; alone, as the strip (only the cells it has). A click opens its steps.
function Row({
  issue,
  now,
  names = [],
  open,
  expand,
  solo,
  known,
  lit,
}: {
  issue: Issue;
  now: number;
  names?: string[];
  open: boolean;
  expand: (ticket: string) => void;
  solo?: boolean;
  known: Known;
  lit?: Set<Cell>;
}) {
  const { ticket } = issue;
  const toggle = useCallback(() => expand(ticket), [expand, ticket]);
  const quiet = (issue.state === "done" || issue.state === "parked") && !open;
  const fields = solo
    ? (issue.fields ?? []).filter((f) => f.value)
    : names.map((name) => ({
        name,
        value: issue.fields?.find((f) => f.name === name)?.value,
      }));
  return (
    <div className={solo ? "" : "border-stroke border-t first:border-t-0"}>
      {/* The whole row opens it: its ticket's button stretched over the row, its links and named fields above that. */}
      <div
        className={`hover:bg-hover relative flex cursor-default flex-wrap items-baseline gap-x-3 gap-y-1 text-[12.5px] transition-colors duration-150 ${quiet ? "opacity-60" : ""} ${
          solo
            ? "h-11 flex-nowrap items-center pr-4 pl-2 md:h-9"
            : "px-4 py-[11px] md:grid"
        }`}
        style={solo ? undefined : columns(names)}
      >
        {/* Its own width in the grid's cell, not the cell's. */}
        <button
          aria-expanded={open}
          aria-label={`${open ? "Hide" : "Show"} ${issue.ticket}'s steps`}
          className="absolute inset-0"
          onClick={toggle}
          type="button"
        />
        <span className="pointer-events-none justify-self-start">
          <Wash on={lit?.has("state")}>
            <StatePill state={boardState(issue.state)} />
          </Wash>
        </span>
        <Ticket ticket={issue.ticket} url={known.url(issue.ticket)} />
        {solo ? (
          <SoloCells fields={fields} issue={issue} known={known} lit={lit} />
        ) : (
          <GridCells fields={fields} issue={issue} known={known} lit={lit} />
        )}
        <span className="text-faint pointer-events-none ml-auto w-7 shrink-0 text-right tabular-nums">
          {age(issue.since, now)}
        </span>
      </div>
      {open ? <Steps issue={issue} known={known} solo={solo} /> : null}
    </div>
  );
}

type Cells = { name: string; value?: string }[];

// The one issue's row, on one line: where it stands or what it needs, its pull request and its fields.
function SoloCells({
  issue,
  fields,
  known,
  lit,
}: {
  issue: Issue;
  fields: Cells;
  known: Known;
  lit?: Set<Cell>;
}) {
  const needs = known.needs(issue);
  const pr = known.pr(issue);
  return (
    <>
      {/* One line on a phone too: what it needs there, else where it stands. */}
      <Words
        className={`pointer-events-none min-w-0 flex-1 ${needs ? "max-md:hidden" : ""}`}
        lines={1}
        lit={lit?.has("text")}
        text={issue.text}
      />
      {needs ? (
        <span className="pointer-events-none min-w-0 flex-1 truncate font-medium md:hidden">
          {needs}
        </span>
      ) : null}
      {pr ? (
        <span className="max-md:hidden">
          <Pr url={pr} />
        </span>
      ) : null}
      {needs ? (
        <span className="pointer-events-none flex max-w-[220px] min-w-0 items-baseline gap-1.5 max-md:hidden">
          <span className="text-muted shrink-0">Needs you</span>
          <span className="truncate font-medium">{needs}</span>
        </span>
      ) : null}
      {fields.map((f) => (
        <span
          className="relative shrink-0 max-md:hidden"
          key={f.name}
          title={f.name}
        >
          <Field value={f.value} />
        </span>
      ))}
    </>
  );
}

// An issue's cells in the table's grid: its pull request, where it stands, what it needs, and its fields.
function GridCells({
  issue,
  fields,
  known,
  lit,
}: {
  issue: Issue;
  fields: Cells;
  known: Known;
  lit?: Set<Cell>;
}) {
  const needs = known.needs(issue);
  const pr = known.pr(issue);
  return (
    <>
      <span className="max-md:hidden">{pr ? <Pr url={pr} /> : <None />}</span>
      <Words
        className="pointer-events-none max-md:order-last max-md:basis-full"
        lines={3}
        lit={lit?.has("text")}
        text={issue.text}
      >
        {needs ? (
          <span className="block font-medium md:hidden">
            Needs you: {needs}
          </span>
        ) : null}
      </Words>
      <span className="pointer-events-none line-clamp-3 font-medium max-md:hidden">
        {needs || <None />}
      </span>
      {fields.map((f) => (
        <span className="max-md:hidden" key={f.name}>
          <Field value={f.value} />
        </span>
      ))}
    </>
  );
}

// The states it went through, oldest first: when, its state's mark, its words under the row's "Where it stands".
function Steps({
  issue,
  solo,
  known,
}: {
  issue: Issue;
  solo?: boolean;
  known: Known;
}) {
  const steps = issue.history?.length
    ? issue.history
    : [{ state: issue.state, text: issue.text, at: issue.since }];
  const worker = known.worker(issue);
  const ask = known.ask(issue);
  const inset = solo ? "md:pl-[116px]" : "md:pl-[262px]";
  return (
    <>
      {/* The worker's ask, answerable here, flat: the lead's own is docked over the composer. */}
      {ask && worker ? (
        <div
          className={`pr-4 pb-1.5 pl-4 ${solo ? "md:pl-[182px]" : "md:pl-[328px]"}`}
        >
          <One ask={ask} digits={false} />
        </div>
      ) : null}
      <ol
        className={`flex flex-col gap-[7px] pt-1 pr-4 pb-3.5 pl-4 text-[12.5px] ${inset}`}
      >
        {withKeys(steps, (s) => `${s.at} ${s.state} ${s.text}`).map(
          ({ key, item: step }) => (
            <li className="flex items-center gap-2" key={key}>
              <time
                className="text-faint w-[52px] shrink-0 tabular-nums"
                dateTime={new Date(step.at).toISOString()}
              >
                {when(step.at)}
              </time>
              <span className="flex size-3.5 shrink-0 scale-[0.82] items-center justify-center">
                <StateIcon state={boardState(step.state)} />
              </span>
              <span className="text-muted line-clamp-2">
                {step.text || "–"}
              </span>
            </li>
          )
        )}
      </ol>
      {worker ? (
        <Link
          className={`text-muted hover:text-ink mb-3.5 ml-4 inline-block text-[12.5px] transition-colors duration-150 ${solo ? "md:ml-[198px]" : "md:ml-[344px]"}`}
          params={{ id: worker }}
          to="/t/$id"
        >
          Open its worker
        </Link>
      ) : null}
    </>
  );
}

// Where it stands, in the lead's words (a dash for none), then what follows them on a phone.
function Words({
  text,
  lines,
  className,
  children,
  lit,
}: {
  text: string;
  lines: 1 | 3;
  className: string;
  children?: ReactNode;
  lit?: boolean;
}) {
  return (
    <span
      className={`${lines === 1 ? "truncate" : "line-clamp-3"} ${className}`}
    >
      {text ? (
        <Wash on={lit}>
          <span className="text-ink/85">{text}</span>
        </Wash>
      ) : (
        <span className="text-faint">–</span>
      )}
      {children}
    </span>
  );
}

// A cell just changed: a grey wash behind it a moment, taking no room (the Mac's Wash), fading out over 0.6 s.
function Wash({ on, children }: { on?: boolean; children: ReactNode }) {
  return (
    <span
      className={`-mx-[5px] -my-[3px] rounded-md px-[5px] py-[3px] transition-colors ease-out ${on ? "bg-selected duration-0" : "duration-[600ms]"}`}
    >
      {children}
    </span>
  );
}

// The ticket: a link where Zero knows its page (Linear's, by its team: zerod's linearTeams), else its name.
function Ticket({ ticket, url }: { ticket: string; url: string | null }) {
  if (!url) {
    return (
      <span className="pointer-events-none shrink-0 truncate font-medium">
        {ticket}
      </span>
    );
  }
  return (
    <Anchor
      className="decoration-muted relative shrink-0 truncate font-medium underline decoration-dashed underline-offset-[3px]"
      href={url}
      title={url}
    >
      {ticket}
    </Anchor>
  );
}

type Cell = "state" | "text";

// The cells each change touched, by ticket, lit 1.4 s (the Mac's IssueBoard.changed).
function useLit(issues: Issue[]) {
  const [lit, setLit] = useState<Record<string, Set<Cell>>>({});
  const before = useRef(issues);
  useEffect(() => {
    const old = before.current;
    before.current = issues;
    const changed: Record<string, Set<Cell>> = {};
    for (const issue of issues) {
      const was = old.find((i) => i.ticket === issue.ticket);
      const cells = new Set<Cell>();
      if (was && was.state !== issue.state) {
        cells.add("state");
      }
      if (was && was.text !== issue.text) {
        cells.add("text");
      }
      if (cells.size) {
        changed[issue.ticket] = cells;
      }
    }
    const tickets = Object.keys(changed);
    if (!tickets.length) {
      return;
    }
    setLit((now) => ({ ...now, ...changed }));
    // Not cleared by the next change: each change's cells go out on their own clock.
    setTimeout(
      () =>
        setLit((now) =>
          Object.fromEntries(
            Object.entries(now).filter(([t]) => !tickets.includes(t))
          )
        ),
      1400
    );
  }, [issues]);
  return lit;
}

// What Zero knows of each issue beyond the lead's words: its worker (the lead's worker started on its ticket), the
// open ask about it (its worker's, or one asked about its ticket), what it needs (the lead's `--needs`, else that ask's
// first line), its PR (the lead's `--pr`, else its worker's) and its ticket's page.
interface Known {
  ask: (issue: Issue) => Ask | undefined;
  needs: (issue: Issue) => string | null;
  pr: (issue: Issue) => string | null;
  url: (ticket: string) => string | null;
  worker: (issue: Issue) => string | undefined;
}
function useKnown(lead: string): Known {
  const tasks = useZero((s) => s.tasks);
  const asks = useZero((s) => s.asks);
  const teams = useZero((s) => s.integrations?.linearTeams);
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (ready && !zero.state.integrations) {
      zero.loadIntegrations().catch(() => undefined);
    }
  }, [ready]);
  const workerOf = (issue: Issue): Summary | undefined =>
    tasks.find((t) => t.parent === lead && t.ticket === issue.ticket);
  const ask = (issue: Issue) => {
    const worker = workerOf(issue)?.id;
    return asks.find(
      (a) =>
        waiting(a) &&
        (a.agent.ticket === issue.ticket ||
          (worker !== undefined && askTask(a) === worker))
    );
  };
  const spaces = (teams ?? {}) as Record<string, string>;
  return {
    worker: (issue) => workerOf(issue)?.id,
    ask,
    needs: (issue) => {
      if (issue.needs) {
        return issue.needs;
      }
      const a = ask(issue);
      return a ? firstLine(a.body || a.title) : null;
    },
    pr: (issue) =>
      issue.pr ||
      (Object.values(workerOf(issue)?.attributes ?? {}).find((v) =>
        PULL.test(v)
      ) ??
        null),
    url: (ticket) => {
      const space = spaces[ticket.split("-")[0]];
      return space ? `https://linear.app/${space}/issue/${ticket}` : null;
    },
  };
}

// An ask's first line, plain: its inline code's marks left out.
const firstLine = (text: string) =>
  (text.split("\n")[0] ?? "").replaceAll("`", "");

const None = () => <span className="text-faint">–</span>;

// Its pull request as repo#number: a link in properties, medium on a dashed underline.
function Pr({ url }: { url: string }) {
  const [, repo, number] = url.match(PULL) ?? [];
  const label = repo ? `${repo}#${number}` : url;
  return (
    <Anchor
      className="decoration-muted relative shrink-0 truncate font-medium underline decoration-dashed underline-offset-[3px]"
      href={url}
      title={url}
    >
      {label}
    </Anchor>
  );
}

// A column of the lead's: Low, Medium or High as a risk pill, anything else as words.
function Field({ value }: { value?: string }) {
  const risk = { low: "text-green", medium: "text-orange", high: "text-red" }[
    value?.toLowerCase() ?? ""
  ];
  if (risk) {
    return (
      <span
        className={`inline-flex h-5 items-center rounded-full bg-current/12 px-2 text-[12px] font-medium ${risk}`}
      >
        <span className="text-ink">{value}</span>
      </span>
    );
  }
  return value ? <span className="line-clamp-3">{value}</span> : <None />;
}

// A step's time: today's as a time, an earlier day's as its date.
function when(ms: number) {
  const at = new Date(ms);
  return at.toDateString() === new Date().toDateString()
    ? at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })
    : at.toLocaleDateString([], { month: "short", day: "numeric" });
}

export function useMinute() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

// Wide pages put the strip level with the title (xl). A title long enough to reach it marks the page `data-crowded`,
// and the strip goes back under the bar (the conversation's top room with it), so the two never overlap.
export function useCrowded(
  page: RefObject<HTMLElement | null>,
  shown: boolean
) {
  useLayoutEffect(() => {
    const el = page.current;
    const bar = el?.querySelector("[data-top-bar]");
    if (!(el && bar && shown)) {
      el?.removeAttribute("data-crowded");
      return;
    }
    const sized = new ResizeObserver(() => measure());
    // The name's box: drawn as a skeleton first, so found again whenever the bar's contents change.
    const measure = () => {
      const name = bar.firstElementChild;
      if (!name) {
        return;
      }
      sized.observe(name);
      const box = el.getBoundingClientRect();
      // Where the strip's left edge is when level: its 22 px inset, then centred at up to 796 px.
      const left = 22 + Math.max(0, (box.width - 44 - 796) / 2);
      const end = name.getBoundingClientRect().right - box.left;
      el.toggleAttribute("data-crowded", end + 12 > left);
    };
    const changed = new MutationObserver(measure);
    measure();
    sized.observe(el);
    changed.observe(bar, {
      characterData: true,
      childList: true,
      subtree: true,
    });
    return () => {
      sized.disconnect();
      changed.disconnect();
    };
  }, [page, shown]);
}
