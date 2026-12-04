import { type RefObject, useRef, useState } from "react";
import { bytes, type Left, ranFor } from "../lib/details";
import { errorText, zero } from "../lib/zero";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import { Icon } from "./ui/icon";
import { primary, textAction } from "./ui/look";

// What settled tasks (done, archived, quiet half an hour) left running, by task, the heaviest first, with Stop for each
// and for all of a task's (the Mac's LeftRunningDialog). Zero stops nothing unasked.
export default function LeftRunning({
  finalFocus,
  onClose,
  tasks,
}: {
  finalFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
  tasks: [string, Left][];
}) {
  const [failed, setFailed] = useState<string | null>(null);
  // Opened on Done, not on the first Stop all: Return closes it rather than stopping something.
  const done = useRef<HTMLButtonElement>(null);
  const memory = (l: Left) => l.things.reduce((n, t) => n + t.memory, 0);
  const sorted = [...tasks].sort(([, a], [, b]) => memory(b) - memory(a));
  const count = tasks.reduce((n, [, l]) => n + l.things.length, 0);
  const now = Date.now();
  const stop = (session: string, things?: string[]) =>
    zero
      .call("stopLeft", { session, ...(things && { args: { things } }) })
      .catch((e) => setFailed(errorText(e)));
  return (
    <Dialog onOpenChange={(o) => !o && onClose()} open>
      <DialogContent
        className="w-[min(440px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
        initialFocus={done}
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle>
            {count
              ? `${count} left running · ${bytes(tasks.reduce((n, [, l]) => n + memory(l), 0))}`
              : "Nothing left running"}
          </DialogTitle>
          <DialogDescription>
            Started by tasks that are done, archived or quiet. Some may be meant
            to stay, such as a dev server you're using.
          </DialogDescription>
        </div>
        <div className="-mx-1 flex max-h-[360px] flex-col gap-4 overflow-y-auto px-1 text-[13px]">
          {sorted.map(([session, l]) => (
            <section
              aria-label={l.task}
              className="flex flex-col gap-1.5"
              key={session}
            >
              <div className="flex items-center gap-2">
                <h3 className="truncate font-medium">{l.task}</h3>
                {l.archived ? (
                  <span className="text-muted">Archived</span>
                ) : null}
                <button
                  className={`${textAction} ml-auto shrink-0`}
                  onClick={() => stop(session)}
                  type="button"
                >
                  Stop all
                </button>
              </div>
              <ul className="flex flex-col gap-1.5">
                {l.things.map((t) => (
                  <LeftRow
                    key={t.id}
                    now={now}
                    stop={() => stop(session, [t.id])}
                    thing={t}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>
        {failed ? (
          <p className="text-red text-sm" role="alert">
            Zero couldn't stop it: {failed}
          </p>
        ) : null}
        <div className="flex justify-end">
          <DialogClose className={primary} ref={done}>
            Done
          </DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// One thing left running: what it is, how long it has run and its memory, and Stop (here and in the task's details).
export function LeftRow({
  thing: t,
  now,
  stop,
}: {
  thing: Left["things"][number];
  now: number;
  stop: () => void;
}) {
  return (
    <li className="flex items-start gap-2">
      <Icon
        className="text-muted mt-0.5 size-3.5 shrink-0"
        name={
          t.kind === "process"
            ? "terminal"
            : t.kind === "simulator"
              ? "mobile"
              : "layers"
        }
      />
      <span className="min-w-0 flex-1">
        <span className="block truncate" title={t.name}>
          {t.name || "A process"}
        </span>
        <span className="text-muted tabular-nums">
          {ranFor(t.since, now)} · {t.memory > 0 ? bytes(t.memory) : "–"}
        </span>
      </span>
      <button
        className={`${textAction} shrink-0`}
        onClick={stop}
        title={
          t.kind === "process"
            ? "Stop it and what it started"
            : t.kind === "simulator"
              ? "Shut the simulator down"
              : "Stop it (nothing is removed)"
        }
        type="button"
      >
        Stop
      </button>
    </li>
  );
}
