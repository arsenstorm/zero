import { type ReactNode, useCallback } from "react";
import { stagedNotice } from "../lib/answers";
import type { Ask, Queued } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";
import { stripAction } from "./ui/look";

// The user's messages waiting for after the agent's turn, as the Mac's tab behind the composer (the tray's top): each goes
// back into the box on a click (or Edit), Delete takes it back, Steer sends it now, mid-turn (Send between turns).
// Held since the user stopped the agent, the tab says so, with Send to let the queue go on. Paused by the user, it
// says so with Resume, rows or none: nothing steers then, the queue waits for Resume. One zerod has sent on (`next`)
// stays as "Next", with no buttons, until its message is on the page. The user's answers to its asks wait here too
// (`answers`), each as Zero's message will say it, until that message is on the page.
export function QueueStrip({
  queued,
  answers = [],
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
  answers?: Ask[];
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
      // The composer's tray grown upward, one well: its foot runs 30 px behind the tray, filling the tray's top corners.
      className="bg-tray relative -mb-[30px] rounded-t-[30px] px-1 pb-[34px]"
    >
      <div
        className={`flex ${action ? "h-11" : "h-7"} text-muted items-center gap-1.5 px-3 text-[12px] font-medium md:h-7`}
      >
        <Icon className="size-[13px]" name={icon} />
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
      {queued.length + answers.length > 0 && (
        <ul className="border-stroke bg-composer mx-1 overflow-hidden rounded-2xl border">
          {answers.map((ask) => (
            <AnswerRow ask={ask} key={ask.id} />
          ))}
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

// An answer on its way: the ask and what was picked, as Zero's message will say it; nothing to do with it here.
function AnswerRow({ ask }: { ask: Ask }) {
  const notice = stagedNotice(ask);
  if (!notice) {
    return null;
  }
  return (
    <li className="text-muted flex h-11 items-center gap-2 px-3.5 text-[15px] md:h-8 md:text-[13px]">
      <Icon
        className="size-3.5 shrink-0"
        name={notice.command ? "terminal" : "circle-question"}
      />
      <span className="text-ink min-w-0 truncate" title={notice.name}>
        {notice.name}
      </span>
      <span className="min-w-0 flex-1 truncate">· {notice.outcome}</span>
      <span className="text-faint shrink-0 pr-1 text-[12px] font-medium">
        Answer
      </span>
    </li>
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
    <li
      className={`group/row flex h-11 items-center gap-0.5 pr-1 pl-3.5 transition-colors duration-150 has-[[data-control]:hover]:bg-transparent md:h-8 ${sent ? "" : "hover:bg-well"}`}
    >
      <button
        className="min-w-0 flex-1 self-stretch truncate text-left text-[15px] md:text-[13px]"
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
        <Icon className="size-3.5" name="pen" />
      </RowButton>
      <RowButton label={`Delete “${gist(item)}”`} onClick={drop} title="Delete">
        <Icon className="size-3.5" name="trash" />
      </RowButton>
      {!paused && (
        <button
          aria-label={`${working ? "Steer" : "Send"} “${gist(item)}”`}
          className="border-stroke bg-chip hover:bg-knob hover:text-on-knob relative ml-1 flex h-8 items-center gap-1 rounded-full border pr-2 pl-2.5 text-[13px] font-medium transition-[background-color,color] duration-150 ease-out before:absolute before:-inset-y-[7px] hover:border-transparent md:h-6 md:text-[12px] md:before:-inset-y-[5px]"
          onClick={send}
          title={working ? "Send it now, mid-turn" : "Send it now"}
          type="button"
        >
          {working ? "Steer" : "Send"}
          <Icon className="size-3" name="arrow-turn-up-2" />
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
      className="text-muted hover:bg-well hover:text-ink relative flex size-11 shrink-0 items-center justify-center rounded-lg transition-colors duration-150 md:size-6 md:rounded-md md:before:absolute md:before:-inset-1"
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
