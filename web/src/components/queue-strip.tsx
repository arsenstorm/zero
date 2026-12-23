import { type ReactNode, useCallback } from "react";
import type { Queued } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";
import { stripAction } from "./ui/look";

// The user's messages waiting for after the agent's turn, as the Mac's tab behind the composer (the tray's top): each goes
// back into the box on a click (or Edit), Delete takes it back, Steer sends it now, mid-turn (Send between turns).
// Held since the user stopped the agent, the tab says so, with Send to let the queue go on. Paused by the user, it
// says so with Resume, rows or none: nothing steers then, the queue waits for Resume. One zerod has sent on (`next`)
// stays as "Next", with no buttons, until its message is on the page. Never the user's answers to its asks: an answer
// stays on its card in the chat.
export function QueueStrip({
  queued,
  next = [],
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
  next?: string[];
  held: boolean;
  paused?: boolean;
  working: boolean;
  steer: (item: Queued) => void;
  edit: (item: Queued) => void;
  remove: (item: Queued) => void;
  release: () => void;
  resume?: () => void;
}) {
  // Paused by the user, held by a stop, else only queued: its name, its mark and the action that lets it go.
  let title = "Queued";
  let icon: IconName = "clock";
  let action: { name: string; title: string; run?: () => void } | null = null;
  if (paused) {
    title = "Paused";
    icon = "circle-pause";
    action = {
      name: "Resume",
      title: "What came meanwhile goes to the agent first, then your messages",
      run: resume,
    };
  } else if (held) {
    title = "Held";
    icon = "media-stop";
    action = {
      name: "Send",
      title: "You stopped the agent; let the queue go on",
      run: release,
    };
  }
  return (
    <section
      aria-label={title}
      // Paper ComposerStrip: a tab behind the composer's top edge, 16 px in from its sides, its top corners 20, the 5 %
      // fill over the page (opaque: the conversation runs under it); its foot runs 26 px under the composer.
      className="relative mx-4 -mb-[26px] flex flex-col gap-0.5 rounded-t-[20px] px-1.5 pt-1 pb-8 [background:linear-gradient(var(--hover),var(--hover)),var(--page)]"
    >
      <div
        className={`flex ${action ? "h-11" : "h-8"} text-muted items-center gap-1.5 pr-1 pl-2.5 text-[12px] font-medium md:h-8`}
      >
        <Icon className="size-3.5" name={icon} />
        <h2>{title}</h2>
        {action ? (
          <button
            className={`${stripAction} -mr-1.5 ml-auto`}
            onClick={action.run}
            title={action.title}
            type="button"
          >
            {action.name}
          </button>
        ) : null}
      </div>
      {queued.length > 0 && (
        <ul className="flex flex-col gap-0.5">
          {queued.map((item) => (
            <QueueRow
              edit={edit}
              item={item}
              key={item.id}
              paused={paused}
              remove={remove}
              sent={next.includes(item.id)}
              steer={steer}
              working={working}
            />
          ))}
        </ul>
      )}
    </section>
  );
}

function QueueRow({
  item,
  sent,
  paused,
  working,
  steer,
  edit,
  remove,
}: {
  item: Queued;
  sent: boolean;
  paused?: boolean;
  working: boolean;
  steer: (item: Queued) => void;
  edit: (item: Queued) => void;
  remove: (item: Queued) => void;
}) {
  const back = useCallback(() => edit(item), [edit, item]);
  const drop = useCallback(() => remove(item), [remove, item]);
  const send = useCallback(() => steer(item), [steer, item]);
  return (
    <li className="bg-elevated flex h-11 items-center gap-1.5 rounded-[14px] pr-1.5 pl-3 md:h-10">
      <button
        className="min-w-0 flex-1 self-stretch truncate text-left text-[15px] md:text-sm"
        disabled={sent}
        onClick={back}
        title={sent ? undefined : "Back into the composer"}
        type="button"
      >
        {gist(item)}
      </button>
      {sent ? (
        // Sent on, its turn under way: said in its buttons' place (a row with none reads as broken).
        <span className="text-faint pr-2.5 text-[12px] font-medium">Next</span>
      ) : (
        <Controls
          back={back}
          drop={drop}
          item={item}
          paused={paused}
          send={send}
          working={working}
        />
      )}
    </li>
  );
}

function Controls({
  item,
  paused,
  working,
  back,
  drop,
  send,
}: {
  item: Queued;
  paused?: boolean;
  working: boolean;
  back: () => void;
  drop: () => void;
  send: () => void;
}) {
  return (
    <span className="flex items-center gap-0.5 self-stretch" data-control>
      <RowButton
        label={`Edit “${gist(item)}”`}
        onClick={back}
        title="Edit in the composer"
      >
        <Icon className="size-4" name="pen" />
      </RowButton>
      <RowButton label={`Delete “${gist(item)}”`} onClick={drop} title="Delete">
        <Icon className="size-4" name="trash" />
      </RowButton>
      {!paused && (
        <button
          aria-label={`${working ? "Steer" : "Send"} “${gist(item)}”`}
          className="bg-chip hover:bg-primary hover:text-on-primary relative flex h-8 items-center gap-1 rounded-full pr-2 pl-2.5 text-[13px] font-medium transition-[background-color,color] duration-150 ease-out before:absolute before:-inset-y-[7px] md:h-7 md:text-[12px] md:before:-inset-y-[6px]"
          onClick={send}
          title={working ? "Send it now, mid-turn" : "Send it now"}
          type="button"
        >
          {working ? "Steer" : "Send"}
          <Icon className="size-3.5" name="arrow-up" />
        </button>
      )}
    </span>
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
      aria-label={label}
      className="text-faint hover:bg-hover hover:text-ink relative flex size-11 shrink-0 items-center justify-center rounded-lg transition-colors duration-150 md:size-7"
      onClick={onClick}
      title={title}
      type="button"
    >
      {children}
    </button>
  );
}

// The message as one line, all of it (cut at the row's end), its images counted after it (the Mac's `gist`).
export function gist(item: Queued) {
  const line = item.text
    .replace(/\s*\[Image #\d+\]/gu, "")
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .join(" ");
  const count = item.images?.length ?? 0;
  let pictures = "";
  if (count === 1) {
    pictures = "an image";
  } else if (count > 1) {
    pictures = `${count} images`;
  }
  if (!line) {
    return pictures ? pictures[0].toUpperCase() + pictures.slice(1) : item.text;
  }
  return pictures ? `${line} · ${pictures}` : line;
}
