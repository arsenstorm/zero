import { useCallback, useRef, useState } from "react";
import { forTask, type Kept } from "../lib/kept";
import { useBrowsersRead } from "../lib/on-browsers";
import { zero } from "../lib/zero";
import { Icon } from "./ui/icon";

// zerod's rows for a task (11745751): held is the tab the user took over; no tab title while it drives.
interface Row {
  driving?: boolean;
  held?: { tab: number; title: string } | null;
  id: string;
  name: string;
  stopped?: boolean;
}
// On the composer: a step in from the tray. On a docked ask: the ask's tab grown upward, its width and corners (the tab
// sits 38 px in from the tray on a phone, 46 from md; the foot's padding is 12 and 36).
// Over a card it reaches 36 px down behind the tab, so its grey fills the tab's round top corners: no notch.
const insets = {
  composer:
    "inset-x-6 bottom-[calc(100%-12px+var(--dock,0px))] rounded-t-[18px] md:inset-x-[52px]",
  card: "ask-strip inset-x-[50px] bottom-[calc(100%-36px+var(--dock,0px))] rounded-t-[30px] pb-6 md:inset-x-[82px]",
};

// While a browser drives the task (job 5): which, and Stop, Take over and Hand back (browserControl, said to the
// browser). A tab behind the composer's top edge, as the queue's, out of the flow and one fixed height: the
// conversation doesn't move as it comes and goes. Read with zerod's list, again when zerod says it changed.
export function BrowserStrip({
  session,
  fail,
  over,
}: {
  session: string;
  fail: (e: unknown) => void;
  over: keyof typeof insets;
}) {
  // Kept with the task they were read for: the strip stays as the task changes, and another task's rows (its Stop
  // too) never show on this one, however late this one's read answers (lib/kept.ts).
  const [seen, setSeen] = useState<Kept<Row[]>>(null);
  const rows = forTask(seen, session) ?? [];
  const setRows = (value: Row[]) => setSeen({ id: session, value });
  // A read sent before the last click answers with the state before it: dropped, so the strip doesn't flip back.
  const clicked = useRef<number>(0);
  useBrowsersRead((of) => {
    const sent = Date.now();
    zero.call("browsers", { session: of }).then(
      (list) => sent > clicked.current && setRows(list as Row[]),
      () => undefined
    );
  }, session);
  const driving = rows.find((b) => b.driving);
  const control = useCallback(
    (action: "stop" | "hold" | "release" | "resume", next: Partial<Row>) => {
      clicked.current = Date.now();
      setSeen({
        id: session,
        value: rows.map((b) => (b === driving ? { ...b, ...next } : b)),
      });
      zero.call("browserControl", { session, action }).catch(fail);
    },
    [rows, driving, session, fail]
  );
  const stopped = driving?.stopped;
  const handBack = useCallback(
    () =>
      stopped
        ? control("resume", { stopped: false })
        : control("release", { held: null }),
    [stopped, control]
  );
  const takeOver = useCallback(
    () => control("hold", { held: { tab: 0, title: "" } }),
    [control]
  );
  const stop = useCallback(() => control("stop", { stopped: true }), [control]);
  if (!driving) {
    return null;
  }
  let words = driving.name;
  if (driving.stopped) {
    words = "Stopped";
  } else if (driving.held) {
    words = "You have the tab";
  }
  return (
    <section
      aria-label="Browser"
      className={`bg-tray absolute px-0.5 ${insets[over]}`}
    >
      <div className="text-muted box-content flex h-11 items-center gap-1.5 px-3.5 pb-3 text-[12px] font-medium md:h-7">
        <Icon
          className="size-3 shrink-0"
          name={driving.stopped ? "media-stop" : "globe"}
        />
        <h2
          className={`min-w-0 truncate ${driving.stopped || driving.held ? "" : "text-ink"}`}
          title={words}
        >
          {words}
        </h2>
        <span className="-mr-1.5 ml-auto flex shrink-0">
          {driving.stopped || driving.held ? (
            <Action
              onClick={handBack}
              title="Let the agent use the browser again"
            >
              Hand back
            </Action>
          ) : (
            <Action
              onClick={takeOver}
              title="Use the tab yourself: the agent can't act in it until you hand it back"
            >
              Take over
            </Action>
          )}
          {/* The lead's rule: Stop stays while the user holds the tab too, as the user's brake. */}
          {!driving.stopped && (
            <Action onClick={stop} title="Stop the agent and its browser">
              Stop
            </Action>
          )}
        </span>
      </div>
    </section>
  );
}

function Action({
  title,
  onClick,
  children,
}: {
  title: string;
  onClick: () => void;
  children: string;
}) {
  return (
    <button
      className="text-ink hover:bg-hover relative h-11 rounded-md px-2.5 transition-colors duration-150 md:h-6 md:px-1.5 md:before:absolute md:before:-inset-y-0.5"
      onClick={onClick}
      title={title}
      type="button"
    >
      {children}
    </button>
  );
}
