import { Link, useNavigate } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type KeyboardEvent,
  type PointerEvent,
  useCallback,
  useState,
} from "react";
import { shownState } from "../lib/board";
import { everyTask, find, places, type Target } from "../lib/go-to";
import { keys, pressed } from "../lib/keys";
import { useLeads } from "../lib/network";
import { useView } from "../lib/order";
import { plain } from "../lib/plain";
import { why, workerState, workersCalling } from "../lib/sidebar";
import { nameOf, placeOf, useZero } from "../lib/zero";
import { StateIcon } from "./state-icon";
import { Dialog, DialogContent, DialogTitle } from "./ui/dialog";
import { Icon } from "./ui/icon";
import { line } from "./ui/look";

// Go to: one field over every task (the sidebar's order, unfolded) and every place. Type to narrow it as Settings'
// search does; ↑↓ pick, Return opens, Esc closes. Opened by ⌘K (Ctrl+K) and Zero for Mac's View › Go To (the root
// mounts it on the first ask: this file is its own chunk). The menus' card, instant; in the iPhone app, its sheet.
export default function GoTo({ onClose }: { onClose: () => void }) {
  const { leads: rows } = useLeads();
  const tasks = useZero((s) => s.tasks);
  const workspace = useZero((s) => s.workspace);
  const workspaces = useZero((s) => s.workspaces);
  const view = useView();
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const ids = everyTask({
    leads: rows,
    tasks,
    workspace,
    workspaces,
    view,
  });
  const leads = new Map(rows.map((r) => [r.session, r]));
  const summaries = new Map(tasks.map((t) => [t.id, t]));
  const titled = ids.flatMap((id): Target[] => {
    const title = leads.get(id)?.task ?? summaries.get(id);
    const name = typeof title === "object" ? nameOf(title) : title;
    const worker = !leads.has(id);
    return name ? [{ id, kind: "task", title: plain(name), worker }] : [];
  });
  const found = find([...titled, ...places], query);
  const picked = found[Math.min(at, found.length - 1)];
  // A task's state as its sidebar row shows it: a lead's, Needs you for a card under it, a worker's from its lead.
  const state = (id: string) => {
    const lead = leads.get(id);
    if (lead) {
      const called =
        shownState(lead) === "needsYou" ? null : workersCalling(lead);
      return called ? (
        <StateIcon state="needsYou" why={called.words} />
      ) : (
        <StateIcon state={shownState(lead)} why={plain(why(lead))} />
      );
    }
    const above = leads.get(placeOf(tasks, id)?.lead ?? "");
    const member = above?.team?.find((m) => m.session === id);
    return above ? (
      <StateIcon
        state={workerState(above, member, summaries.get(id))}
        why={member && plain(why(above, member))}
      />
    ) : null;
  };
  const go = (t: Target) => {
    onClose();
    if (t.kind === "task") {
      navigate({ to: "/t/$id", params: { id: t.id } });
    } else {
      navigate({ to: t.id });
    }
  };
  const onKeyDown = (e: KeyboardEvent) => {
    let step = 0;
    if (pressed(e, keys.searchAfter.chord)) {
      step = 1;
    } else if (pressed(e, keys.searchBefore.chord)) {
      step = -1;
    }
    if (step) {
      const now = picked ? found.indexOf(picked) : 0;
      setAt(Math.max(0, Math.min(found.length - 1, now + step)));
    } else if (pressed(e, keys.searchOpen.chord) && picked) {
      go(picked);
    } else {
      return;
    }
    e.preventDefault();
  };
  const placesAt = found.findIndex((t) => t.kind === "place");
  const shut = useCallback((open: boolean) => open || onClose(), [onClose]);
  const type = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    setQuery(e.target.value);
    setAt(0);
  }, []);
  // The row under the pointer picked, by its place in the list.
  const hover = useCallback(
    (e: PointerEvent<HTMLElement>) => setAt(Number(e.currentTarget.dataset.at)),
    []
  );
  return (
    <Dialog onOpenChange={shut} open>
      <DialogContent className="bg-menu text-menu-text top-[16dvh] w-[min(34rem,calc(100vw-2rem))] translate-y-0 gap-0 overflow-hidden rounded-[14px] p-1.5">
        <DialogTitle className="sr-only">Go to</DialogTitle>
        <input
          aria-activedescendant={picked ? `go-to-${picked.id}` : undefined}
          aria-autocomplete="list"
          aria-controls="go-to-list"
          aria-expanded
          aria-label="Go to a task or page"
          autoComplete="off"
          className="placeholder:text-faint h-10 w-full shrink-0 bg-transparent px-2.5 text-[14px] outline-none pointer-coarse:h-12 pointer-coarse:text-[16px]"
          onChange={type}
          onKeyDown={onKeyDown}
          placeholder="Go to a task or page"
          role="combobox"
          spellCheck={false}
          value={query}
        />
        <div className={line} />
        {/* Its height fixed: the card never changes size as words are typed. */}
        <div
          className="h-[min(22rem,52dvh)] overflow-y-auto overscroll-contain"
          id="go-to-list"
          role="listbox"
        >
          {found.length ? null : (
            <p className="text-muted px-2 py-2 text-[13px]">
              No task or page by that name
            </p>
          )}
          {found.map((t, i) => (
            <div key={`${t.kind}:${t.id}`}>
              {i === 0 && t.kind === "task" ? <Heading>Tasks</Heading> : null}
              {i === placesAt ? <Heading>Places</Heading> : null}
              {/* A link: a click with ⌘ held opens it in a new tab, as the sidebar's rows. */}
              <Link
                aria-selected={t === picked}
                className={`${row} ${t.worker ? "pl-6" : ""}`}
                data-at={i}
                data-highlighted={t === picked ? "" : undefined}
                draggable={false}
                id={`go-to-${t.id}`}
                onClick={onClose}
                onPointerMove={hover}
                ref={t === picked ? inView : undefined}
                role="option"
                tabIndex={-1}
                {...(t.kind === "task"
                  ? { to: "/t/$id", params: { id: t.id } }
                  : { to: t.id })}
              >
                {t.icon ? (
                  <Icon
                    className="text-menu-icon size-4 shrink-0"
                    name={t.icon}
                  />
                ) : null}
                {t.id.startsWith("/settings/") ? (
                  <span className="text-muted -mr-1 flex shrink-0 items-center gap-1">
                    Settings
                    <Icon
                      className="text-faint size-2.5"
                      name="chevron-right"
                    />
                  </span>
                ) : null}
                <span className="min-w-0 flex-1 truncate">{t.title}</span>
                {t.kind === "task" ? state(t.id) : null}
              </Link>
            </div>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Heading({ children }: { children: string }) {
  return (
    <p className="text-muted px-2 pt-2 pb-1 text-xs font-medium">{children}</p>
  );
}

// The menus' row (ui/look's), its icons left their own sizes and colours: a state icon is the sidebar's.
const row =
  "flex h-8 w-full cursor-default items-center gap-2 rounded-lg px-2 text-[13px] font-[450] whitespace-nowrap select-none data-highlighted:bg-menu-hover data-highlighted:text-menu-hot pointer-coarse:h-11 pointer-coarse:text-[15px]";

// The picked row in view as it's picked.
const inView = (el: HTMLElement | null) => {
  el?.scrollIntoView({ block: "nearest" });
};
