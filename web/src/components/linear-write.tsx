import { useCallback, useLayoutEffect, useRef, useState } from "react";
import {
  type Change,
  changeRows,
  changeWords,
  str,
  type Value,
} from "../lib/linear-call";
import { hasFolds, linearFolds, linearTitle } from "../lib/linear-write";
import type { LinearState, LinearWrite } from "../lib/zero";
import { Prose } from "./prose";
import { Anchor } from "./ui/anchor";
import { Icon } from "./ui/icon";
import { propertyLink } from "./ui/look";

// A workflow state's icon as Linear draws it, by its type, in its colour: backlog a dashed ring, unstarted a ring,
// started a ring half filled, completed a check, canceled a cross, triage two arrows; any other type a ring.
export function LinearStateIcon({ state }: { state: LinearState }) {
  const mark =
    "stroke-composer fill-none [stroke-linecap:round] [stroke-linejoin:round]";
  let inner = <circle cx="7" cy="7" fill="none" r="5.5" strokeWidth="1.5" />;
  switch (state.type) {
    case "backlog":
      inner = (
        <circle
          cx="7"
          cy="7"
          fill="none"
          r="5.5"
          strokeDasharray="1.45 1.43"
          strokeWidth="1.5"
        />
      );
      break;
    case "started":
      inner = (
        <>
          {inner}
          <path d="M7 4a3 3 0 0 1 0 6z" stroke="none" />
        </>
      );
      break;
    case "completed":
      inner = (
        <>
          <circle cx="7" cy="7" r="6.5" stroke="none" />
          <path
            className={mark}
            d="m4.4 7.2 1.8 1.8 3.4-3.6"
            strokeWidth="1.4"
          />
        </>
      );
      break;
    case "canceled":
      inner = (
        <>
          <circle cx="7" cy="7" r="6.5" stroke="none" />
          <path
            className={mark}
            d="m4.9 4.9 4.2 4.2m0-4.2-4.2 4.2"
            strokeWidth="1.4"
          />
        </>
      );
      break;
    case "triage":
      inner = (
        <>
          <circle cx="7" cy="7" r="6.5" stroke="none" />
          <path
            className={mark}
            d="M4 5.6h6M8.6 4.2 10 5.6M10 8.4H4m1.4 1.4L4 8.4"
            strokeWidth="1.3"
          />
        </>
      );
      break;
    default:
  }
  return (
    <svg
      aria-hidden
      className="size-3.5 shrink-0"
      fill={state.color}
      stroke={state.color}
      viewBox="0 0 14 14"
    >
      {inner}
    </svg>
  );
}

// A state: its icon in its colour, its name.
function StatePill({ state }: { state: LinearState }) {
  return (
    <span className="inline-flex min-w-0 items-center gap-1.5 text-[13px] font-medium">
      <LinearStateIcon state={state} />
      <span className="truncate">{state.name}</span>
    </span>
  );
}

// The card's title: what the write does, its issue's id a link.
export function LinearTitle({ write }: { write: LinearWrite }) {
  const title = linearTitle(write);
  if (!write.issue) {
    return <>{title}</>;
  }
  const { id, url } = write.issue;
  const at = title.indexOf(id);
  return (
    <>
      {title.slice(0, at)}
      <Anchor className={`${propertyLink} whitespace-nowrap`} href={url}>
        {id}
      </Anchor>
      {title.slice(at + id.length)}
    </>
  );
}

// What it changes: the issue's name, quiet on one line; the move, from one state to the other; the comment as it will post.
export function LinearChange({ write }: { write: LinearWrite }) {
  const { issue, state, comment } = write;
  return (
    <>
      {/* Its id is the title's link already: here its name alone (none for a new issue). */}
      {issue ? (
        <p
          className="text-muted shrink-0 truncate text-[13px]"
          title={issue.title}
        >
          {issue.title}
        </p>
      ) : null}
      {state ? (
        <p className="flex min-w-0 items-center gap-1.5">
          <StatePill state={state.from} />
          <Icon
            className="text-muted size-3.5 shrink-0 rotate-180"
            name="arrow-left"
          />
          <span className="sr-only">to</span>
          <StatePill state={state.to} />
        </p>
      ) : null}
      {write.fields?.length ? <Fields fields={write.fields} /> : null}
      {comment ? <Comment text={comment} /> : null}
    </>
  );
}

type Field = NonNullable<LinearWrite["fields"]>[number];
const long = (text: string | null) =>
  !!text && (text.includes("\n") || text.length > 120);

// What a change sets, as zerod names it: short fields as rows, from → to (to alone for a new one); long text, as a
// description, in a well as it will show.
function Fields({ fields }: { fields: Field[] }) {
  const rows = fields.filter((f) => !(long(f.to) || long(f.from)));
  return (
    <>
      {rows.length ? (
        <dl className="grid shrink-0 grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-[13px]">
          {rows.map((f) => (
            <div className="contents" key={f.name}>
              <dt className="text-muted">{f.name}</dt>
              <dd className="wrap-anywhere">
                {f.from === null || long(f.from) ? null : (
                  <>
                    <span className="text-muted">{f.from}</span>
                    <span aria-hidden className="text-muted">
                      {" → "}
                    </span>
                    <span className="sr-only"> to </span>
                  </>
                )}
                {f.to ?? "None"}
              </dd>
            </div>
          ))}
        </dl>
      ) : null}
      {fields
        .filter((f) => long(f.to))
        .map((f) => (
          <div className="flex shrink-0 flex-col gap-1" key={f.name}>
            <p className="text-muted text-[13px]">{f.name}</p>
            <Comment name={f.name} text={f.to ?? ""} />
          </div>
        ))}
    </>
  );
}

// The comment in a quiet well, its first six lines until "Show all".
function Comment({ text, name = "Comment" }: { text: string; name?: string }) {
  const [all, setAll] = useState(false);
  const [cut, setCut] = useState(false);
  const box = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) {
      return;
    }
    const measure = () => setCut(el.scrollHeight > el.clientHeight + 1);
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  const toggle = useCallback(() => setAll((a) => !a), []);
  return (
    <figure
      aria-label={name}
      className="bg-well flex shrink-0 flex-col gap-1.5 rounded-xl px-3 py-2.5"
    >
      <div
        className={`prose-zero text-[13.5px] leading-relaxed wrap-anywhere ${all ? "" : "max-h-[6lh] overflow-hidden"} ${cut && !all ? "[mask-image:linear-gradient(to_bottom,black_calc(100%-1lh),transparent)]" : ""}`}
        ref={box}
      >
        <Prose text={linearFolds(text, all)} />
      </div>
      {cut || all || hasFolds(text) ? (
        <button
          aria-expanded={all}
          className="text-muted hover:text-ink relative shrink-0 self-start text-xs font-medium transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-2 pointer-coarse:before:-inset-y-3.5"
          onClick={toggle}
          type="button"
        >
          {all ? "Show less" : "Show all"}
        </button>
      ) : null}
    </figure>
  );
}

const WRITTEN = new Set(["body", "description", "content"]);
const written = ({ key, value }: { key: string; value: Value }) =>
  typeof value === "string" &&
  (WRITTEN.has(key) || value.includes("\n") || value.length > 120);
// "stateId" as "State id", "labelIds" as "Label ids".
const label = (key: string) => {
  const words = key
    .replace(/(?<lower>[a-z])(?<upper>[A-Z])/gu, "$1 $2")
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
};
const shown = (value: Value): string => {
  if (Array.isArray(value)) {
    return value.map(shown).join(", ") || "none";
  }
  return value === null ? "none" : String(value);
};

// Linear's priorities by number, as it names them.
const PRIORITY = ["No priority", "Urgent", "High", "Medium", "Low"];
const priority = (value: Value) =>
  (typeof value === "number" && PRIORITY[value]) || shown(value);

// A call zerod couldn't name, read back (lib/linear-call.ts): each change in words, its fields as rows, written text as
// it will show in Linear.
export function LinearCall({ changes }: { changes: Change[] }) {
  return (
    <>
      {changes.map((change) => {
        const rows = changeRows(change);
        const plain = rows.filter((r) => !written(r));
        return (
          <section
            className="flex shrink-0 flex-col gap-1.5"
            key={`${change.field} ${JSON.stringify(change.args)}`}
          >
            <p className="text-[13px] font-medium">{changeWords(change)}</p>
            {plain.length ? (
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-[13px]">
                {plain.map((r) => (
                  <div className="contents" key={r.key}>
                    <dt className="text-muted">{label(r.key)}</dt>
                    <dd className="wrap-anywhere">
                      {r.key === "priority"
                        ? priority(r.value)
                        : shown(r.value)}
                    </dd>
                  </div>
                ))}
              </dl>
            ) : null}
            {rows.filter(written).map((r) => (
              <div className="flex shrink-0 flex-col gap-1" key={r.key}>
                <p className="text-muted text-[13px]">{label(r.key)}</p>
                <Comment name={label(r.key)} text={str(r.value)} />
              </div>
            ))}
          </section>
        );
      })}
    </>
  );
}
