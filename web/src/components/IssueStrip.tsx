import { Anchor } from "./ui/anchor";
import { Icon } from "./ui/icon";
import {
  type CSSProperties,
  type ReactNode,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";
import { age, boardState, counts, kept, sorted } from "../lib/issues";
import { type Issue, stateTitle } from "../lib/zero";
import { StateIcon, StatePill, stateTint } from "./StateIcon";

// A lead's issues (`zero issue`) as one live board over the top of its conversation, as the Mac's IssueStrip. Closed,
// a 36 px strip: a bar of how far they've come and the first that's on the user. Opened, the board drops over the
// page: a row per issue in zerod's order, kept so while open; a row opened shows the states it went through. One
// issue, and the strip is its row.
export function IssueStrip({ issues }: { issues: Issue[] }) {
  const [opened, setOpened] = useState(false);
  const [order, setOrder] = useState<string[]>([]);
  const [expanded, setExpanded] = useState<string | null>(null);
  const now = useMinute();
  const strip = useRef<HTMLButtonElement>(null);
  const toggle = () => {
    if (!opened) {
      setOrder(sorted(issues).map((i) => i.ticket));
    } else {
      setExpanded(null);
    }
    setOpened(!opened);
  };
  const expand = (ticket: string) =>
    setExpanded(expanded === ticket ? null : ticket);
  const solo = issues.length === 1 ? issues[0] : null;
  const names = [
    ...new Set(issues.flatMap((i) => (i.fields ?? []).map((f) => f.name))),
  ];

  return (
    <div className="pointer-events-none absolute inset-x-0 top-0 z-10 px-3 pt-2 md:px-[22px]">
      <section
        aria-label="Issues"
        onKeyDown={(e) => {
          // Closed from the keyboard, the focus goes back to the strip: the row it was on goes with the board.
          if (e.key !== "Escape" || !opened) {
            return;
          }
          toggle();
          strip.current?.focus();
        }}
        className={`pointer-events-auto mx-auto max-w-[796px] overflow-hidden rounded-xl border border-stroke bg-composer ${opened || expanded ? "shadow-card" : ""}`}
      >
        {solo ? (
          <Row
            issue={solo}
            now={now}
            open={expanded === solo.ticket}
            expand={() => expand(solo.ticket)}
            solo
          />
        ) : (
          <>
            <Strip
              issues={issues}
              opened={opened}
              toggle={toggle}
              button={strip}
            />
            {opened && (
              <div className="max-h-[calc(60vh-36px)] overflow-y-auto border-t border-stroke">
                <div
                  aria-hidden
                  style={columns(names)}
                  className="hidden bg-hover px-4 py-[7px] text-xs font-medium md:grid"
                >
                  <span>State</span>
                  <span>Issue</span>
                  <span>PR</span>
                  <span>Where it stands</span>
                  <span>Needs you</span>
                  {names.map((name) => (
                    <span key={name} className="truncate">
                      {name}
                    </span>
                  ))}
                  <span />
                </div>
                {kept(issues, order).map((issue) => (
                  <Row
                    key={issue.ticket}
                    issue={issue}
                    now={now}
                    names={names}
                    open={expanded === issue.ticket}
                    expand={() => expand(issue.ticket)}
                  />
                ))}
              </div>
            )}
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
      ref={button}
      type="button"
      aria-expanded={opened}
      onClick={toggle}
      className="flex h-11 w-full items-center gap-2.5 px-3.5 md:h-9 text-left text-[13px] transition-colors duration-150 hover:bg-hover active:bg-hover"
    >
      {/* How far they've come: a segment per state, done first, each as wide as its share. */}
      <span
        aria-hidden
        title={all
          .map(
            (c) => `${c.count} ${stateTitle(boardState(c.state)).toLowerCase()}`
          )
          .join(" · ")}
        className="flex h-[5px] w-[120px] shrink-0 gap-[1.5px] overflow-hidden rounded-full max-md:hidden"
      >
        {[...all].reverse().map((c) => (
          <span
            key={c.state}
            style={{ flexGrow: c.count }}
            className={`min-w-[3px] ${segment(c.state)}`}
          />
        ))}
      </span>
      <span className="shrink-0 text-muted tabular-nums">
        {done} of {issues.length} done
      </span>
      {first && (
        <>
          <span aria-hidden className="mx-0.5 h-4 w-px shrink-0 bg-stroke" />
          {first.state === "you" && (
            <Icon
              name="circle-question"
              className="size-3.5 shrink-0 text-blue"
            />
          )}
          <span className="shrink-0 text-muted">{first.ticket}</span>
          <span className="min-w-0 truncate font-medium">
            {first.needs || first.text}
          </span>
        </>
      )}
      <Icon
        name="chevron-down"
        className={`ml-auto size-3.5 shrink-0 text-muted transition-transform duration-150 ${opened ? "rotate-180" : ""}`}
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
  expand: () => void;
  solo?: boolean;
}) {
  const quiet = (issue.state === "done" || issue.state === "parked") && !open;
  const fields = solo
    ? (issue.fields ?? []).filter((f) => f.value)
    : names.map((name) => ({
        name,
        value: issue.fields?.find((f) => f.name === name)?.value,
      }));
  return (
    <div className={solo ? "" : "border-t border-stroke first:border-t-0"}>
      <div
        onClick={expand}
        style={solo ? undefined : columns(names)}
        className={`flex cursor-default flex-wrap items-baseline gap-x-3 gap-y-1 text-[13px] transition-colors duration-150 hover:bg-hover ${quiet ? "opacity-60" : ""} ${
          solo
            ? "h-11 flex-nowrap items-center pr-4 pl-2 md:h-9"
            : "px-4 py-[11px] md:grid"
        }`}
      >
        {/* Its own width in the grid's cell, not the cell's. */}
        <span className="justify-self-start">
          <StatePill state={boardState(issue.state)} />
        </span>
        <button
          type="button"
          aria-expanded={open}
          onClick={(e) => (e.stopPropagation(), expand())}
          className="shrink-0 truncate text-left font-medium"
        >
          {issue.ticket}
        </button>
        {solo ? (
          <>
            {/* One line on a phone too: what it needs there, else where it stands. */}
            <Words
              text={issue.text}
              lines={1}
              className={`min-w-0 flex-1 ${issue.needs ? "max-md:hidden" : ""}`}
            />
            {issue.needs && (
              <span className="min-w-0 flex-1 truncate font-medium md:hidden">
                {issue.needs}
              </span>
            )}
            {issue.pr && (
              <span className="max-md:hidden">
                <Pr url={issue.pr} />
              </span>
            )}
            {issue.needs && (
              <span className="flex max-w-[220px] min-w-0 items-baseline gap-1.5 max-md:hidden">
                <span className="shrink-0 text-muted">Needs you</span>
                <span className="truncate font-medium">{issue.needs}</span>
              </span>
            )}
            {fields.map((f) => (
              <span
                key={f.name}
                title={f.name}
                className="shrink-0 max-md:hidden"
              >
                <Field value={f.value} />
              </span>
            ))}
          </>
        ) : (
          <>
            <span className="max-md:hidden">
              {issue.pr ? <Pr url={issue.pr} /> : <None />}
            </span>
            <Words
              text={issue.text}
              lines={3}
              className="max-md:order-last max-md:basis-full"
            >
              {issue.needs && (
                <span className="block font-medium md:hidden">
                  Needs you: {issue.needs}
                </span>
              )}
            </Words>
            <span className="line-clamp-3 font-medium max-md:hidden">
              {issue.needs || <None />}
            </span>
            {fields.map((f) => (
              <span key={f.name} className="max-md:hidden">
                <Field value={f.value} />
              </span>
            ))}
          </>
        )}
        <span className="ml-auto w-7 shrink-0 text-right text-faint tabular-nums">
          {age(issue.since, now)}
        </span>
      </div>
      {open && <Steps issue={issue} solo={solo} />}
    </div>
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
      {steps.map((step, n) => (
        <li key={n} className="flex items-center gap-2">
          <time
            dateTime={new Date(step.at).toISOString()}
            className="w-[52px] shrink-0 text-faint tabular-nums"
          >
            {when(step.at)}
          </time>
          <span className="flex size-3.5 shrink-0 scale-[0.82] items-center justify-center">
            <StateIcon state={boardState(step.state)} />
          </span>
          <span className="line-clamp-2 text-muted">{step.text || "–"}</span>
        </li>
      ))}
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
  const [, repo, number] = url.match(/\/([^/]+)\/pull\/(\d+)/) ?? [];
  return (
    <Anchor
      href={url}
      title={url}
      onClick={(e) => e.stopPropagation()}
      className="shrink-0 truncate font-medium underline decoration-muted decoration-dashed underline-offset-[3px]"
    >
      {repo ? `${repo}#${number}` : url}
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
