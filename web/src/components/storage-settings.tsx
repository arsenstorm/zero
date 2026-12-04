import { memo, useCallback, useEffect, useRef, useState } from "react";
import { bytes } from "../lib/details";
import { fenced } from "../lib/parity";
import { useShape } from "../lib/shape";
import {
  amount,
  byProject,
  type Clearable,
  clearable,
  clearConfirm,
  kindNames,
  removeConfirm,
  type Storage,
  type Worktree,
  type Worktrees,
} from "../lib/storage";
import { errorText, useZero, zero } from "../lib/zero";
import { Confirm } from "./confirm";
import { Frame, Row, Section } from "./settings";
import { control } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// A walk's read, asked again every 0.75 s while zerod walks (it answers at once with the last walk). A change shows at
// once (its guess over each read) until the walk it starts ends; refused, the truth comes back and the Rail says why.
function useWalk<T extends { walking: boolean }>(op: string) {
  const [data, setData] = useState<T | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const over = useRef<((d: T) => T) | null>(null);
  // The last change sent: read again once it lands.
  const [changing, setChanging] = useState<Promise<unknown>>(() =>
    Promise.resolve()
  );
  // Not before Zero is ready: a read sent then is refused, and said in red until the next one.
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (!ready) {
      return;
    }
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () =>
      zero.call(op).then(
        (answer) => {
          if (!live) {
            return;
          }
          const d = answer as T;
          setError(null);
          if (!d.walking) {
            over.current = null;
          }
          setData(over.current ? over.current(d) : d);
          if (d.walking) {
            timer = setTimeout(read, 750);
          }
        },
        (e) => {
          if (!live) {
            return;
          }
          setError(`Zero couldn't read it: ${errorText(e)}`);
          timer = setTimeout(read, 3000);
        }
      );
    changing.finally(read);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [op, changing, ready]);
  const change = useCallback(
    (guess: (d: T) => T, run: Promise<unknown>, failed: string) => {
      // Over any change still landing, so a second one doesn't bring the first back.
      const before = over.current;
      over.current = before ? (d) => guess(before(d)) : guess;
      setData((d) => d && guess(d));
      setChanging(
        run.catch((e) => {
          over.current = null;
          zero.fail(`${failed}: ${errorText(e)}`);
        })
      );
    },
    []
  );
  return { data, error, change };
}

// While zerod walks, the last numbers stay and this says so; a walk out of time says its sizes are short.
function Walking({
  walking,
  partial,
}: {
  walking: boolean;
  partial?: boolean;
}) {
  if (walking) {
    return <span className="text-muted text-[13px]">Counting…</span>;
  }
  return partial ? (
    <span className="text-muted text-[13px]">
      Some sizes weren't counted in time
    </span>
  ) : null;
}

// Through the relay, the clears are refused (devices::PAGE_CLEARS): the rows to read, and why there's no button.
function OnlyThere({ what }: { what: string }) {
  return <p className="text-muted text-[13px]">{what}</p>;
}

// The bones in the rows' own shape: each kind's line as zerod says it (storage.rs), and a Clear where it has one, so a
// narrow page wraps the sample as it wraps what lands.
const sampleWhy: Record<string, string> = {
  transcripts: "Active tasks use them",
  archived: "You delete an archived task from the archive",
  snapshots:
    "Active tasks rewind with them, or another Zero on this machine made them",
  uploads: "An active task uses them, or they are less than one hour old",
  media: "An active task uses them, or they are less than one hour old",
  logs: "Active tasks write them, or Zero wrote them in the last week",
};
const sampleStorage: Storage = {
  walking: false,
  kinds: Object.keys(kindNames).map((kind) => ({
    kind,
    count: 1,
    size: 100 * 2 ** 20,
    clear:
      kind === "transcripts" || kind === "archived"
        ? null
        : { count: 1, size: 2 ** 20 },
    keeps: { count: 1, size: 2 ** 20, why: sampleWhy[kind] },
  })),
};

// One kind's row: its amount, and its Clear where zerod clears it.
function KindLine({
  row,
  relayed,
  onClear,
}: {
  row: Storage["kinds"][number];
  relayed: boolean;
  onClear: (row: Clearable) => void;
}) {
  const ask = useCallback(() => clearable(row) && onClear(row), [row, onClear]);
  return (
    <Row detail={row.keeps.why} title={kindNames[row.kind]?.[0] ?? row.kind}>
      <span className="text-muted shrink-0 text-sm tabular-nums">
        {amount(row, row.kind)}
      </span>
      {clearable(row) && !relayed && (
        <button
          aria-label={`Clear ${(kindNames[row.kind]?.[0] ?? row.kind).toLowerCase()}`}
          className={control}
          disabled={!row.clear.count}
          onClick={ask}
          title={row.clear.count ? undefined : "Nothing to clear now"}
          type="button"
        >
          Clear
        </button>
      )}
    </Row>
  );
}
const KindRow = memo(KindLine);

// Settings › Storage: what Zero keeps on its machine, and a clear for each kind zerod clears.
export function StorageSettings() {
  const relayed = useZero((s) => fenced(s.relayed));
  const { data, error, change } = useWalk<Storage>("storage");
  const [clearing, setClearing] = useState<Clearable | null>(null);
  const clear = useCallback(
    (row: Clearable) => {
      const gone = row.clear;
      const less = (a: number | null, b: number | null) =>
        a === null || b === null ? a : Math.max(0, a - b);
      change(
        (d) => ({
          ...d,
          kinds: d.kinds.map((k) =>
            k.kind === row.kind
              ? {
                  ...k,
                  count: Math.max(0, k.count - gone.count),
                  size: less(k.size, gone.size),
                  clear: { count: 0, size: gone.size === null ? null : 0 },
                }
              : k
          ),
        }),
        zero.call("storageClear", { kind: row.kind }),
        "Zero couldn't clear it"
      );
    },
    [change]
  );
  const stopClearing = useCallback(() => setClearing(null), []);
  const runClear = useCallback(
    () => clearing && clear(clearing),
    [clear, clearing]
  );
  return (
    <Frame error={error} title="Storage">
      {relayed ? (
        <OnlyThere what="Clear these in Zero on the machine itself: they aren't cleared through the relay." />
      ) : null}
      <Skeleton
        data={data?.kinds.length ? data : undefined}
        label="Counting what Zero keeps"
        sample={sampleStorage}
      >
        {(s) => (
          <Section
            accessory={<Walking partial={s.partial} walking={s.walking} />}
            title="What Zero keeps"
          >
            {s.kinds.map((row) => (
              <KindRow
                key={row.kind}
                onClear={setClearing}
                relayed={relayed}
                row={row}
              />
            ))}
          </Section>
        )}
      </Skeleton>
      {clearing ? (
        <Confirm
          {...clearConfirm(clearing)}
          action="Clear"
          onClose={stopClearing}
          run={runClear}
        />
      ) : null}
    </Frame>
  );
}

// The rows of the last read, kept in this browser by their shape: a narrow
// page wraps the bones as it wraps what lands, so what loads lands where the bones were.
// Only their shape: letters and digits as "x", so no path or branch name stays in the browser's storage, and the
// words still break where the real ones do.
const masked = (text: string) => text.replace(/[\p{L}\p{N}]/gu, "x");
// Masked, two projects (or two paths) of one length would be one: each project keeps its number at its end, each path
// its row's, so the bones have a section for each project and a row for each worktree.
const shapeOf = (list: Worktree[]) => {
  const projects = [...new Set(list.map((w) => w.project))];
  return JSON.stringify(
    list.map((w, n) => {
      const project = `${masked(w.project)}${projects.indexOf(w.project)}`;
      const inside = w.path.startsWith(`${w.project}/`)
        ? w.path.slice(w.project.length)
        : `/${w.path}`;
      return {
        ...w,
        path: `${project}${masked(inside)}${n}`,
        project,
        branch:
          w.branch === null || w.branch === undefined
            ? w.branch
            : masked(w.branch),
        tasks: [],
      };
    })
  );
};
const firstShape = shapeOf(
  [1, 2, 3].map((n) => ({
    path: `/repo/.claude/worktrees/fix-${n}`,
    project: "/repo",
    branch: `fix-${n}`,
    tasks: [],
    size: 2 ** 20,
    dirty: false,
    unpushed: 0,
    removable: false,
    force: false,
    why: "An active task uses it",
  }))
);
function sampleWorktrees(shape: string): Worktrees {
  const read = (kept: string) => JSON.parse(kept) as Worktree[];
  let rows: Worktree[];
  try {
    rows = read(shape);
  } catch {
    rows = read(firstShape);
  }
  return { walking: false, worktrees: rows };
}

const state =
  "shrink-0 rounded-full bg-well px-2 py-0.5 text-xs font-medium text-muted";

// One worktree's row: its folder in its project, its states and size, and Remove where it can go.
function WorktreeLine({
  w,
  project,
  relayed,
  onRemove,
}: {
  w: Worktree;
  project: string;
  relayed: boolean;
  onRemove: (w: Worktree) => void;
}) {
  const ask = useCallback(() => onRemove(w), [w, onRemove]);
  const folder = w.path.startsWith(`${project}/`)
    ? w.path.slice(project.length + 1)
    : w.path;
  return (
    <Row
      detail={w.why ? `${folder} · ${w.why}` : folder}
      title={w.branch ?? "Detached HEAD"}
    >
      {/* Under the row's words on a phone: beside them, the words are squeezed into a few letters a line. */}
      <span className="flex shrink-0 flex-wrap items-center justify-end gap-x-3 gap-y-1 max-md:basis-full max-md:pt-1.5">
        {w.dirty ? <span className={state}>Uncommitted</span> : null}
        {!!w.unpushed && <span className={state}>{w.unpushed} unpushed</span>}
        {w.size !== null && (
          <span className="text-muted shrink-0 text-sm tabular-nums">
            {bytes(w.size)}
          </span>
        )}
        {w.removable && !relayed && (
          <button
            aria-label={`Remove ${w.branch ?? folder}`}
            className={control}
            onClick={ask}
            type="button"
          >
            Remove
          </button>
        )}
      </span>
    </Row>
  );
}
const WorktreeRow = memo(WorktreeLine);

// Settings › Worktrees: the linked worktrees of the repos Zero's tasks ran in, by project; an archived task's alone can go.
export function WorktreesSettings() {
  const relayed = useZero((s) => fenced(s.relayed));
  const { data, error, change } = useWalk<Worktrees>("worktrees");
  const [removing, setRemoving] = useState<Worktree | null>(null);
  const remove = useCallback(
    (w: Worktree) =>
      change(
        (d) => ({
          ...d,
          worktrees: d.worktrees.filter((o) => o.path !== w.path),
        }),
        zero.call("worktreeRemove", {
          path: w.path,
          force: w.force || w.unpushed === null,
        }),
        "Zero couldn't remove it"
      ),
    [change]
  );
  const stopRemoving = useCallback(() => setRemoving(null), []);
  const runRemove = useCallback(() => {
    if (!removing) {
      return;
    }
    remove(removing);
    // Its row and its button go, and focus with them: on to the next worktree's Remove.
    requestAnimationFrame(() =>
      document
        .querySelector<HTMLElement>("button[aria-label^='Remove ']")
        ?.focus()
    );
  }, [remove, removing]);
  const shown =
    data && (data.worktrees.length || !data.walking) ? data : undefined;
  const shape = useShape(
    "worktrees",
    shown?.worktrees.length ? shapeOf(shown.worktrees) : null,
    firstShape
  );
  return (
    <Frame error={error} title="Worktrees">
      {relayed ? (
        <OnlyThere what="Remove worktrees in Zero on the machine itself: they aren't removed through the relay." />
      ) : null}
      <Skeleton
        data={shown}
        label="Finding the worktrees"
        sample={sampleWorktrees(shape)}
      >
        {(d) =>
          d.worktrees.length ? (
            <div className="flex flex-col gap-8">
              {byProject(d.worktrees).map(([project, list], i) => (
                <Section
                  accessory={
                    i === 0 && (
                      <Walking partial={d.partial} walking={d.walking} />
                    )
                  }
                  key={project}
                  title={project.split("/").pop() || project}
                >
                  {list.map((w) => (
                    <WorktreeRow
                      key={w.path}
                      onRemove={setRemoving}
                      project={project}
                      relayed={relayed}
                      w={w}
                    />
                  ))}
                </Section>
              ))}
            </div>
          ) : (
            <p className="text-muted text-sm">
              No worktrees: the projects Zero's tasks ran in have only their
              main checkout.
            </p>
          )
        }
      </Skeleton>
      {removing ? (
        <Confirm
          {...removeConfirm(removing)}
          action="Remove"
          onClose={stopRemoving}
          run={runRemove}
        />
      ) : null}
    </Frame>
  );
}
