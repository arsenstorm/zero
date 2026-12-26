import {
  linkOpens,
  type Server,
  serverNote,
  serversOf,
  serverTip,
  stateLook,
  useServers,
} from "../lib/servers";

// Zero's link rule: medium weight on a dashed underline, no icon, no blue.
export const linkLook =
  "font-medium underline decoration-dashed decoration-faint underline-offset-[3px] hover:decoration-muted";

// A dev server on its task's row: a dot in its state's colour and its name, which opens it. Its link starts with the
// same name, so the row doesn't say it twice: the tip has it whole. A word at the end only for what the dot can't say
// (serverNote). 22 px tall in every state, so a row never moves as a server starts, runs or fails.
export function ServerChip({
  server: s,
  machine,
}: {
  server: Server;
  // The machine it runs on, when not the one this page is on.
  machine?: string;
}) {
  const look = stateLook(s.state);
  const note = serverNote(s, machine);
  return (
    <span
      className="flex h-[22px] min-w-0 items-center gap-2 text-[12px] leading-4"
      title={serverTip(s, machine)}
    >
      <span
        aria-hidden
        className={`size-1.5 shrink-0 rounded-full bg-current ${look.tint}`}
      />
      {/* As tall as the row: the cut would take its underline too, and a finger has more to press. */}
      {linkOpens(s) ? (
        <a
          className={`${linkLook} text-ink min-w-0 truncate leading-[22px]`}
          href={s.link}
          rel="noreferrer"
          target="_blank"
        >
          {s.name}
        </a>
      ) : (
        <span className="text-muted min-w-0 truncate font-medium">
          {s.name}
        </span>
      )}
      {s.state === "running" ? (
        <span className="sr-only">{look.word}</span>
      ) : null}
      {note ? (
        <span
          className={`ml-auto max-w-1/2 shrink-0 truncate ${s.state === "running" ? "text-muted" : look.text}`}
        >
          {note}
        </span>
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
