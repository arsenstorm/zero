import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { Icon } from "../components/ui/icon";
import { useEffect, useState } from "react";
import { Skeleton } from "../components/ui/skeleton";
import { NewNote } from "../components/Later";
import { PhoneBar } from "../components/PhoneBar";
import { stamp } from "../lib/timeline";
import { type LaterItem, useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/later/")({ component: LaterPage });

// Later, as the Mac's: what the user saved (notes, and tasks saved whole), open ones first, then the newest; done ones
// struck through and faded; what agents saved unasked folded at the foot, under Suggested by agents.
function LaterPage() {
  const status = useZero((s) => s.status);
  const items = useZero((s) => s.later);
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [unfolded, setUnfolded] = useState(false);
  const [writing, setWriting] = useState(false);
  const navigate = useNavigate();
  useEffect(() => {
    if (status === "ready")
      zero.laterList().then(
        () => setError(null),
        (e: Error) => setError(e.message),
      );
  }, [status]);

  const words = search.trim().toLowerCase();
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        title="Later"
        actions={
          <button
            type="button"
            aria-label="New note"
            title="New note"
            onClick={() => setWriting(true)}
            className="relative flex size-11 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:hidden"
          >
            <Icon name="compose" className="size-[18px]" />
          </button>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[832px] flex-col gap-4 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <div className="flex items-center justify-between max-md:hidden">
            <h1 className="text-[28px] leading-tight font-semibold">Later</h1>
            <button
              type="button"
              onClick={() => setWriting(true)}
              className="flex h-8 items-center gap-1.5 rounded-lg px-3 text-sm font-medium text-muted transition-colors duration-150 hover:bg-hover hover:text-ink"
            >
              <Icon name="compose" className="size-4" />
              New note
            </button>
          </div>
          <input
            type="search"
            aria-label="Search Later"
            placeholder="Search"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            spellCheck={false}
            autoComplete="off"
            className="h-11 rounded-xl border border-stroke bg-composer px-3.5 text-base outline-none placeholder:text-faint focus-visible:border-muted md:h-9 md:text-sm"
          />
          {error ? (
            <p role="alert" className="text-sm text-red">
              Zero couldn't list them: {error}
            </p>
          ) : (
            <Skeleton data={items} sample={sample} label="Loading Later">
              {(list) => <Listed items={list} words={words} unfolded={unfolded} onUnfold={() => setUnfolded(!unfolded)} />}
            </Skeleton>
          )}
        </div>
      </div>
      <NewNote open={writing} onOpenChange={setWriting} onSaved={(item) => navigate({ to: "/later/$id", params: { id: item.id } })} />
    </div>
  );
}

// Until the list comes, Skullet draws three rows' bars in its shape.
const sample: LaterItem[] = [1, 2, 3].map((n) => ({ id: `${n}`, note: "A note saved for later", task: "The task it came from", links: [], files: [], created: 0, done: false, suggested: false, link: "" }));

function Listed({ items, words, unfolded, onUnfold }: { items: LaterItem[]; words: string; unfolded: boolean; onUnfold: () => void }) {
  const found = items.filter((i) => !words || `${i.note}\n${i.task ?? ""}`.toLowerCase().includes(words));
  const suggested = found.filter((i) => i.suggested && !i.done);
  const kept = found.filter((i) => !i.suggested || i.done);
  if (!items.length)
    return (
      <div className="flex flex-col items-center gap-2 pt-10 text-center">
        <Icon name="bookmark" className="size-6 text-faint" />
        <p className="text-[15px] font-medium">No notes yet</p>
        <p className="max-w-[40ch] text-sm text-pretty text-muted">Tasks you save for later wait here, paused, with the notes agents save for you.</p>
      </div>
    );
  if (!found.length) return <p className="pt-6 text-center text-sm text-faint">Nothing in Later matches</p>;
  // Its own gap: inside Skullet's wrapper the page's doesn't reach these.
  return (
    <div className="flex flex-col gap-4">
      {kept.length > 0 && <Items label="Later" items={kept} />}
      {suggested.length > 0 && (
        <section aria-label="Suggested by agents" className="flex flex-col gap-2">
          <button
            type="button"
            aria-expanded={unfolded}
            onClick={onUnfold}
            title="Saved without you asking: keep the ones you want, the rest go a week after they were saved"
            className="flex h-11 items-center gap-2 rounded-lg px-1 text-[13px] text-muted transition-colors duration-150 hover:text-ink md:h-8"
          >
            <Icon name="chevron-down" className={`size-3.5 transition-transform duration-150 ${unfolded ? "" : "-rotate-90"}`} />
            <span className="flex-1 text-left">Suggested by agents</span>
            <span className="tabular-nums">{suggested.length}</span>
          </button>
          {unfolded && <Items label="Suggested by agents" items={suggested} />}
        </section>
      )}
    </div>
  );
}

// Each item a row: its note, then the task it came from (or that it is one, or when it was saved); done ones struck
// through and faded.
function Items({ label, items }: { label: string; items: LaterItem[] }) {
  return (
    <ul aria-label={label} className="divide-y divide-stroke overflow-hidden rounded-2xl border border-stroke">
      {items.map((item) => (
        <li key={item.id}>
          <Link
            to="/later/$id"
            params={{ id: item.id }}
            className={`flex h-[60px] flex-col justify-center gap-0.5 px-4 transition-colors duration-150 hover:bg-hover md:h-[52px] ${item.done ? "opacity-55" : ""}`}
          >
            <span className={`truncate text-[15px] md:text-sm ${item.done ? "line-through decoration-muted" : ""}`}>{item.note}</span>
            <span className="truncate text-[13px] leading-4 text-muted tabular-nums md:text-xs">
              {item.resume && !item.done ? "Task" : (item.task ?? `Saved ${stamp(item.created * 1000)}`)}
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}
