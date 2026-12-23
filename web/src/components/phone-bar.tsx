import { Link, useRouterState } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { inApp } from "../lib/app-shell";
import { spacesOf } from "../lib/network";
import { plain } from "../lib/plain";
import { backPressed, listTitles, parentOf } from "../lib/stack";
import {
  joinAgain,
  linkLost,
  linkWord,
  lostLine,
  lostTip,
  useZero,
  zero,
} from "../lib/zero";
import { Icon } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";

function retry() {
  zero.retryNow();
}

// A page's top line on a phone: back to the list, the title and its state. A wider screen has TopBar instead.
// `title` null: still loading, its place held. `lead`: on a worker's page, its lead's name before its own, quieter,
// whole up to 40% of the line (as TopBar's places), so the name is cut first. `actions`: at its end.
// `back`: where the phone's back arrow goes, when not to the tasks.
export function PhoneBar({
  title,
  lead,
  children,
  actions,
  back,
}: {
  title: string | null;
  lead?: string;
  children?: ReactNode;
  actions?: ReactNode;
  back?: { to: string; label: string };
}) {
  // The machine out of reach a while (the list's line, hidden here): said, with a Retry, in the bar's own height.
  const lost = useZero(linkLost);
  const join = useZero(joinAgain);
  const limited = useZero(lostLine);
  const lostWhole = useZero(lostTip);
  // Its short line keeps its width: the workspace's name gives way, not the word.
  const damaged = useZero((s) => !!s.damaged);
  const word = useZero(linkWord);
  // Its tip: the whole of it, the lead's name first; none while it loads.
  let whole: string | undefined;
  if (title !== null) {
    whole = lead ? `${lead} › ${title}` : title;
  }
  // Its start: in the app, up the app's hierarchy; else back where the page says, or the round button to the list.
  let start: ReactNode;
  if (inApp) {
    start = <AppBack />;
  } else if (back) {
    start = (
      <Link
        aria-label={back.label}
        className="hover:bg-hover mr-1.5 flex size-11 shrink-0 items-center justify-center rounded-lg transition-colors duration-150"
        to={back.to}
      >
        <Icon className="size-5 rotate-180" name="chevron-right" />
      </Link>
    );
  } else {
    start = (
      // To the list (the phone's sidebar, a screen of its own): a round button, as a menu's.
      <Link
        aria-label="Tasks"
        className="bg-well hover:bg-hover relative mr-[3px] ml-[7px] flex size-10 shrink-0 items-center justify-center rounded-full transition-[background-color] duration-150 after:absolute after:-inset-0.5"
        to="/"
      >
        <Icon className="size-5" name="menu-2" />
      </Link>
    );
  }
  return (
    <header className="flex h-[calc(56px+env(safe-area-inset-top))] shrink-0 items-center gap-1 px-2 pt-[env(safe-area-inset-top)] md:hidden">
      {start}
      <h1
        className="flex min-w-0 flex-1 text-[15px] font-semibold"
        title={whole}
      >
        {lead ? (
          <span className="text-muted flex max-w-[40%] shrink-0 font-normal">
            <span className="min-w-0 truncate">{plain(lead)}</span>
            {"\u00a0›\u00a0"}
          </span>
        ) : null}
        <Skeleton
          className="min-w-0"
          data={title}
          label="Loading the name"
          sample="A task's name"
        >
          {(name) => <span className="block truncate">{plain(name)}</span>}
        </Skeleton>
      </h1>
      {!lost && word && (
        <span
          className="text-muted flex h-11 shrink-0 items-center px-2 text-[13px] whitespace-nowrap"
          role="status"
        >
          {word}
        </span>
      )}
      {lost && (
        <span
          className={`text-muted flex h-11 items-center px-2 text-[13px] whitespace-nowrap ${limited && !damaged ? "min-w-0 flex-1 justify-end" : "shrink-0"}`}
          title={lostWhole}
        >
          {limited ? (
            <span className="min-w-0 truncate">{limited}</span>
          ) : (
            "Can't reach"
          )}
          &nbsp;·&nbsp;
          <button
            className="text-ink h-11 font-medium"
            onClick={retry}
            type="button"
          >
            Retry
          </button>
          {join && (
            <>
              &nbsp;·&nbsp;
              <Link
                className="text-ink flex h-11 items-center font-medium"
                to="/account"
              >
                Join again
              </Link>
            </>
          )}
        </span>
      )}
      {actions}
      {/* A 44 px slot, as the back button's at the other end, so its icon sits as far in. */}
      {children ? (
        <span className="flex size-11 shrink-0 items-center justify-center">
          {children}
        </span>
      ) : null}
    </header>
  );
}

// In the iPhone app, an iOS back button: a chevron and the parent's title, up the app's hierarchy (lib/stack.ts) in place
// of this page in history, sliding the page back out.
function AppBack() {
  const path = useRouterState({ select: (s) => s.location.pathname });
  const name = useZero(
    (s) => spacesOf(s).find((w) => w.id === s.workspace)?.name ?? "Zero"
  );
  const up = parentOf(path);
  if (!up) {
    return null;
  }
  const title = listTitles[up] ?? name;
  return (
    <Link
      aria-label={`Back to ${title}`}
      className="-ml-1 flex h-11 max-w-[40%] shrink-0 items-center gap-0.5 rounded-lg pr-2 text-[17px]"
      onClick={backPressed}
      replace
      to={up}
    >
      <Icon className="size-6 shrink-0 rotate-180" name="chevron-right" />
      <span className="truncate">{title}</span>
    </Link>
  );
}
