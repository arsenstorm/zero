import {
  linkShown,
  type Server,
  serversOf,
  stateLook,
  useServers,
} from "../lib/servers";

// Zero's link rule: medium weight on a dashed underline, no icon, no blue.
export const linkLook =
  "font-medium underline decoration-dashed decoration-faint underline-offset-[3px] transition-colors duration-150 hover:decoration-muted";

// A dev server on its task's row: its state as a pill with its name (red when failed), then its link. 22 px tall in
// every state, so a row never moves as a server starts, runs or fails; the words cut before the row's edge.
export function ServerChip({
  server: s,
  machine,
}: {
  server: Server;
  // The machine it runs on, when not the one this page is on.
  machine?: string;
}) {
  const look = stateLook(s.state);
  return (
    <span className="flex h-[22px] min-w-0 items-center gap-1.5 text-[12px] leading-4">
      <span
        className={`inline-flex h-[22px] min-w-0 shrink items-center gap-1 rounded-full bg-current/12 pr-2 pl-1.5 font-medium ${look.tint}`}
        title={`${s.name} · ${look.word}`}
      >
        <span
          aria-hidden
          className="size-1.5 shrink-0 rounded-full bg-current"
        />
        <span className={`truncate ${look.text}`}>{s.name}</span>
        <span className="sr-only">{look.word}</span>
      </span>
      {s.state === "stopping" ? null : (
        <a
          className={`${linkLook} text-ink min-w-0 truncate`}
          href={s.link}
          rel="noreferrer"
          target="_blank"
          title={s.link}
        >
          {linkShown(s.link)}
        </a>
      )}
      {machine ? (
        <span className="text-faint min-w-0 truncate">on {machine}</span>
      ) : null}
    </span>
  );
}

// The chips of the servers these tasks run (a row's task; a lead with its workers folded, theirs too), one under the
// other; nothing when they run none. Polls while drawn. The default export, so the sidebar loads it (and the poll) with
// `lazy(() => import("./server-chip"))`, off the first load.
export default function ServerChips({
  tasks,
  machine,
}: {
  tasks: string[];
  machine?: string;
}) {
  const all = useServers();
  const mine = serversOf(all, tasks);
  if (!mine.length) {
    return null;
  }
  return (
    <span className="flex min-w-0 flex-col gap-1">
      {mine.map((s) => (
        <ServerChip key={s.id} machine={machine} server={s} />
      ))}
    </span>
  );
}
