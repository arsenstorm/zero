import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { age, boardState, counts, kept, sorted } from "../lib/issues";
import { withKeys } from "../lib/with-keys";
import { type Issue, stateTitle } from "../lib/zero";
import { StateIcon, StatePill, stateTint } from "./state-icon";
import { Anchor } from "./ui/anchor";
import { Icon } from "./ui/icon";

const PULL = /\/(?<repo>[^/]+)\/pull\/(?<number>\d+)/u;

// A lead's issues (`zero issue`) as one live board over the top of its conversation, as the Mac's IssueStrip. Closed,
// a 36 px strip: a bar of how far they've come and the first that's on the user. Opened, the board drops over the
// page: a row per issue in zerod's order, kept so while open; a row opened shows the states it went through. One
// issue, and the strip is its row.
export function IssueStrip({ issues }: { issues: Issue[] }) {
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
    <div className="pointer-events-none absolute inset-x-0 top-0 z-10 px-3 pt-2 md:top-[42px] md:px-[22px]">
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
            now={now}
            open={expanded === solo.ticket}
            solo
          />
        ) : (
          <>
            <Strip
              button={strip}
              issues={issues}
              opened={opened}
              toggle={toggle}
            />
            {opened ? (
              <div className="border-stroke max-h-[calc(60vh-36px)] overflow-y-auto border-t">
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
                    names={names}
                    now={now}
                    open={expanded === issue.ticket}
                  />
                ))}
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
}: {
  issues: Issue[];
  opened: boolean;
  toggle: () => void;
  button: RefObject<HTMLButtonElement | null>;
}) {
  const first = sorted(issues).find(
    (i) => i.state === "you" || i.state === "over"
  );
  const all = counts(issues);
  const done = all.find((c) => c.state === "done")?.count ?? 0;
  return (
    <button
      aria-expanded={opened}
      className="hover:bg-hover active:bg-hover flex h-11 w-full items-center gap-2.5 px-3.5 text-left text-[13px] transition-colors duration-150 md:h-9"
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
      {first && (
        <>
          <span aria-hidden className="bg-stroke mx-0.5 h-4 w-px shrink-0" />
          {first.state === "you" && (
            <Icon
              className="text-blue size-3.5 shrink-0"
              name="circle-question"
            />
          )}
          <span className="text-muted shrink-0">{first.ticket}</span>
          <span className="min-w-0 truncate font-medium">
            {first.needs || first.text}
          </span>
        </>
      )}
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
}: {
  issue: Issue;
  now: number;
  names?: string[];
  open: boolean;
  expand: (ticket: string) => void;
  solo?: boolean;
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
        className={`hover:bg-hover relative flex cursor-default flex-wrap items-baseline gap-x-3 gap-y-1 text-[13px] transition-colors duration-150 ${quiet ? "opacity-60" : ""} ${
          solo
            ? "h-11 flex-nowrap items-center pr-4 pl-2 md:h-9"
            : "px-4 py-[11px] md:grid"
        }`}
        style={solo ? undefined : columns(names)}
      >
        {/* Its own width in the grid's cell, not the cell's. */}
        <span className="justify-self-start">
          <StatePill state={boardState(issue.state)} />
        </span>
        <button
          aria-expanded={open}
          className="shrink-0 truncate text-left font-medium after:absolute after:inset-0"
          onClick={toggle}
          type="button"
        >
          {issue.ticket}
        </button>
        {solo ? (
          <SoloCells fields={fields} issue={issue} />
        ) : (
          <GridCells fields={fields} issue={issue} />
        )}
        <span className="text-faint ml-auto w-7 shrink-0 text-right tabular-nums">
          {age(issue.since, now)}
        </span>
      </div>
      {open ? <Steps issue={issue} solo={solo} /> : null}
    </div>
  );
}

type Cells = { name: string; value?: string }[];

// The one issue's row, on one line: where it stands or what it needs, its pull request and its fields.
function SoloCells({ issue, fields }: { issue: Issue; fields: Cells }) {
  return (
    <>
      {/* One line on a phone too: what it needs there, else where it stands. */}
      <Words
        className={`min-w-0 flex-1 ${issue.needs ? "max-md:hidden" : ""}`}
        lines={1}
        text={issue.text}
      />
      {issue.needs ? (
        <span className="min-w-0 flex-1 truncate font-medium md:hidden">
          {issue.needs}
        </span>
      ) : null}
      {issue.pr ? (
        <span className="max-md:hidden">
          <Pr url={issue.pr} />
        </span>
      ) : null}
      {issue.needs ? (
        <span className="flex max-w-[220px] min-w-0 items-baseline gap-1.5 max-md:hidden">
          <span className="text-muted shrink-0">Needs you</span>
          <span className="truncate font-medium">{issue.needs}</span>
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
function GridCells({ issue, fields }: { issue: Issue; fields: Cells }) {
  return (
    <>
      <span className="max-md:hidden">
        {issue.pr ? <Pr url={issue.pr} /> : <None />}
      </span>
      <Words
        className="max-md:order-last max-md:basis-full"
        lines={3}
        text={issue.text}
      >
        {issue.needs ? (
          <span className="block font-medium md:hidden">
            Needs you: {issue.needs}
          </span>
        ) : null}
      </Words>
      <span className="line-clamp-3 font-medium max-md:hidden">
        {issue.needs || <None />}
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
function Steps({ issue, solo }: { issue: Issue; solo?: boolean }) {
  const steps = issue.history?.length
    ? issue.history
    : [{ state: issue.state, text: issue.text, at: issue.since }];
  return (
    <ol
      className={`flex flex-col gap-[7px] pt-1 pr-4 pb-3.5 pl-4 text-[13px] ${solo ? "md:pl-[116px]" : "md:pl-[262px]"}`}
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
            <span className="text-muted line-clamp-2">{step.text || "–"}</span>
          </li>
        )
      )}
    </ol>
  );
}

// Where it stands, in the lead's words (a dash for none), then what follows them on a phone.
function Words({
  text,
  lines,
  className,
  children,
}: {
  text: string;
  lines: 1 | 3;
  className: string;
  children?: ReactNode;
}) {
  return (
    <span
      className={`${lines === 1 ? "truncate" : "line-clamp-3"} ${className}`}
    >
      {text ? (
        <span className="text-ink/85">{text}</span>
      ) : (
        <span className="text-faint">–</span>
      )}
      {children}
    </span>
  );
}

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
