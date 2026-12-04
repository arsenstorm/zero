import { Icon } from "./ui/icon";
import type { ReactNode } from "react";
import type { Queued } from "../lib/zero";

// The user's messages waiting for after the agent's turn, as the Mac's tab behind the composer's top edge: each goes
// back into the box on a click (or Edit), Delete takes it back, Steer sends it now, mid-turn (Send between turns).
// Held since the user stopped the agent, the tab says so, with Send to let the queue go on. Paused by the user, it
// says so with Resume, rows or none: nothing steers then, the queue waits for Resume.
export function QueueStrip({
  queued,
  held,
  paused,
  working,
  steer,
  edit,
  remove,
  release,
  resume,
}: {
  queued: Queued[];
  held: boolean;
  paused?: boolean;
  working: boolean;
  steer: (item: Queued) => void;
  edit: (item: Queued) => void;
  remove: (item: Queued) => void;
  release: () => void;
  resume?: () => void;
}) {
  const title = paused ? "Paused" : held ? "Held" : "Queued";
  const action = paused
    ? {
        name: "Resume",
        title:
          "What came meanwhile goes to the agent first, then your messages",
        run: resume,
      }
    : held
      ? {
          name: "Send",
          title: "You stopped the agent; let the queue go on",
          run: release,
        }
      : null;
  return (
    <section
      aria-label={title}
      className="relative -mb-3 mx-[13px] rounded-t-[18px] bg-well px-0.5"
    >
      <div
        className={`flex ${action ? "h-11" : "h-7"} items-center gap-1.5 px-3.5 text-[12px] font-medium text-muted md:h-7 ${queued.length ? "" : "box-content pb-3"}`}
      >
        <Icon
          name={paused ? "circle-pause" : held ? "media-stop" : "clock"}
          className="size-[13px]"
        />
        <h2>{title}</h2>
        {action && (
          <button
            type="button"
            onClick={action.run}
            title={action.title}
            className="relative -mr-1.5 ml-auto h-11 rounded-md px-2.5 text-ink transition-colors duration-150 hover:bg-hover md:h-6 md:px-1.5 md:before:absolute md:before:-inset-y-0.5"
          >
            {action.name}
          </button>
        )}
      </div>
      {queued.length > 0 && (
        <ul className="overflow-hidden rounded-t-2xl bg-raised pb-3">
          {queued.map((item) => (
            <li
              key={item.id}
              className="group/row flex h-11 items-center gap-0.5 pr-1 pl-3.5 transition-colors duration-150 hover:bg-well has-[[data-control]:hover]:bg-transparent md:h-8"
            >
              <button
                type="button"
                onClick={() => edit(item)}
                title="Back into the composer"
                className="min-w-0 flex-1 self-stretch truncate text-left text-[15px] md:text-[13px]"
              >
                {gist(item)}
              </button>
              <span
                data-control
                className="flex items-center gap-0.5 self-stretch"
              >
                <RowButton
                  label={`Edit “${gist(item)}”`}
                  title="Edit in the composer"
                  onClick={() => edit(item)}
                >
                  <Icon name="pen" className="size-3.5" />
                </RowButton>
                <RowButton
                  label={`Delete “${gist(item)}”`}
                  title="Delete"
                  onClick={() => remove(item)}
                >
                  <Icon name="trash" className="size-3.5" />
                </RowButton>
                {!paused && (
                  <button
                    type="button"
                    onClick={() => steer(item)}
                    aria-label={`${working ? "Steer" : "Send"} “${gist(item)}”`}
                    title={working ? "Send it now, mid-turn" : "Send it now"}
                    className="relative ml-1 flex h-8 items-center gap-1 rounded-full border border-stroke bg-chip pr-2 pl-2.5 text-[13px] font-medium transition-[scale,background-color,color] duration-150 ease-out before:absolute before:-inset-y-[7px] hover:border-transparent hover:bg-knob hover:text-on-knob active:scale-[0.96] md:h-6 md:text-[12px] md:before:-inset-y-[5px]"
                  >
                    {working ? "Steer" : "Send"}
                    <Icon name="arrow-turn-up-2" className="size-3" />
                  </button>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function RowButton({
  label,
  title,
  onClick,
  children,
}: {
  label: string;
  title: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={title}
      onClick={onClick}
      className="relative flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-well hover:text-ink md:size-6 md:rounded-md md:before:absolute md:before:-inset-1"
    >
      {children}
    </button>
  );
}

// The message as one line, all of it (cut at the row's end), its images counted after it (the Mac's `gist`).
export function gist(item: Queued) {
  const line = item.text
    .replace(/\s*\[Image #\d+\]/g, "")
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .join(" ");
  const count = item.images?.length ?? 0;
  const pictures =
    count === 0 ? "" : count === 1 ? "an image" : `${count} images`;
  if (!line) {
    return pictures ? pictures[0].toUpperCase() + pictures.slice(1) : item.text;
  }
  return pictures ? `${line} · ${pictures}` : line;
}
