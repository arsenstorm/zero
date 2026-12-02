import { Link } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import { useEffect, useRef, useState } from "react";
import { workerCount } from "../lib/board";
import { type BoardRow, type BoardState, nameOf, useZero } from "../lib/zero";
import { StateIcon } from "./StateIcon";
import { TaskRowMenu } from "./TaskMenu";

// As BoardRow.State.urgency: needing the user, in trouble, at work come first.
const urgency: Partial<Record<BoardState, number>> = { needsYou: 0, trouble: 1, blocked: 1, working: 2, inTerminal: 2 };
const urgent = (state: BoardState) => (urgency[state] ?? 9) <= 2;

// A lead's workers, as the Mac's details pane lists them: from its title bar, a count that opens the list in place.
// The few that matter (needing the user, in trouble, at work) first, the rest behind their count; each with its
// state and its latest words, and opened with a click.
export function Workers({ lead }: { lead: BoardRow }) {
  const tasks = useZero((s) => s.tasks);
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    // A row's menu and the dialogs it opens are the list's own, in portals: the list stays open under them.
    const above = (e: Event) => !!(e.target as Element).closest?.("[role=menu], [role=dialog], [role=alertdialog]");
    const away = (e: PointerEvent) => box.current?.contains(e.target as Node) || above(e) || setOpen(false);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || above(e)) return;
      setOpen(false);
      button.current?.focus();
    };
    addEventListener("pointerdown", away);
    addEventListener("keydown", key);
    return () => {
      removeEventListener("pointerdown", away);
      removeEventListener("keydown", key);
    };
  }, [open]);

  const members = [...(lead.team ?? [])].sort((a, b) => (urgency[a.state] ?? 9) - (urgency[b.state] ?? 9));
  if (!members.length) return null;
  const pressing = members.filter((m) => urgent(m.state));
  const shown = all ? members : (pressing.length ? pressing : members).slice(0, 8);
  const name = (session: string) => {
    const task = tasks.find((t) => t.id === session);
    return task ? nameOf(task) : "A worker";
  };

  const count = workerCount(members.length);
  return (
    <div ref={box} className="relative shrink-0">
      <button
        ref={button}
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        aria-label={count}
        className="flex h-11 items-center gap-1 rounded-lg px-2.5 text-[15px] text-muted tabular-nums transition-colors duration-150 hover:bg-hover hover:text-ink md:h-7 md:px-2 md:text-[13px]"
      >
        {/* On a phone the bar has no room for words: the agents' icon and the count. */}
        <Icon name="robot" className="size-4 md:hidden" />
        <span className="md:hidden">{members.length}</span>
        <span className="max-md:hidden">{count}</span>
        <Icon name="chevron-down" className={`size-3.5 ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <section
          aria-label="Workers"
          className="absolute top-full right-0 z-20 mt-1 w-[min(360px,calc(100vw-16px))] rounded-xl border border-stroke bg-composer p-1 shadow-card"
        >
          <ul>
            {shown.map((member) => (
              <li key={member.session} className={["done", "idle", "offline"].includes(member.state) ? "opacity-60" : ""}>
                <TaskRowMenu id={member.session} name={name(member.session)}>
                  <Link
                    to="/t/$id"
                    params={{ id: member.session }}
                    onClick={() => setOpen(false)}
                    className="flex items-start gap-2 rounded-lg px-2.5 py-2 transition-colors duration-150 hover:bg-hover"
                  >
                    <span className="flex min-w-0 flex-1 flex-col gap-px">
                      <span className="truncate text-[15px] font-medium md:text-sm">{name(member.session)}</span>
                      {(member.needs ?? member.now) && <span className="line-clamp-2 text-[13px] text-muted">{member.needs ?? member.now}</span>}
                    </span>
                    <StateIcon state={member.state} />
                  </Link>
                </TaskRowMenu>
              </li>
            ))}
          </ul>
          {(members.length > shown.length || all) && (
            <button
              type="button"
              onClick={() => setAll(!all)}
              className="flex h-11 w-full items-center rounded-lg px-2.5 text-[13px] text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:h-8"
            >
              {all ? "Fewer" : `All ${members.length}`}
            </button>
          )}
        </section>
      )}
    </div>
  );
}
