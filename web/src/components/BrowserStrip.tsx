import { useEffect, useRef, useState } from "react";
import { useZero, zero } from "../lib/zero";
import { Icon } from "./ui/icon";

// `title`: the tab it's on, once zerod reports it.
type Row = { id: string; name: string; title?: string; driving?: boolean; held?: boolean; stopped?: boolean };
// A step in from what it sits on, as the queue's tab from the composer: the composer, or an ask card (itself
// narrower when it sits on the queue's tab).
const insets = { composer: "inset-x-6 md:inset-x-[52px]", card: "inset-x-9 md:inset-x-16", "narrow card": "inset-x-12 md:inset-x-20" };

// While a browser drives the task (job 5): which, and Stop, Take over and Hand back (browserControl, said to the
// browser). A tab behind the composer's top edge, as the queue's, out of the flow and one fixed height: the
// conversation doesn't move as it comes and goes. Read with zerod's list every 3 s, as Details' Browser line.
export function BrowserStrip({ session, fail, over }: { session: string; fail: (e: unknown) => void; over: keyof typeof insets }) {
  const status = useZero((s) => s.status);
  const [rows, setRows] = useState<Row[]>([]);
  // A read sent before the last click answers with the state before it: dropped, so the strip doesn't flip back.
  const clicked = useRef(0);
  useEffect(() => {
    if (status !== "ready") return;
    const read = () => {
      const sent = Date.now();
      zero.call("browsers", { session }).then((list) => sent > clicked.current && setRows(list as Row[]), () => {});
    };
    read();
    const every = setInterval(read, 3000);
    return () => clearInterval(every);
  }, [session, status]);
  const driving = rows.find((b) => b.driving);
  if (!driving) return null;
  function control(action: "stop" | "hold" | "release" | "resume", next: Partial<Row>) {
    clicked.current = Date.now();
    setRows(rows.map((b) => (b === driving ? { ...b, ...next } : b)));
    zero.call("browserControl", { session, action }).catch(fail);
  }
  const words = driving.stopped ? "Stopped. The agent waits for your next message." : driving.held ? "You have the tab" : driving.name;
  const handBack = driving.stopped
    ? () => control("resume", { stopped: false })
    : () => control("release", { held: false });
  return (
    <section aria-label="Browser" className={`absolute bottom-[calc(100%-12px)] rounded-t-[18px] bg-well px-0.5 ${insets[over]}`}>
      <div className="box-content flex h-11 items-center gap-1.5 px-3.5 pb-3 text-[12px] font-medium text-muted md:h-7">
        <Icon name={driving.stopped ? "media-stop" : "globe"} className="size-3 shrink-0" />
        <h2 className="min-w-0 truncate" title={driving.title ? `${words} · ${driving.title}` : words}>
          <span className={driving.stopped || driving.held ? "" : "text-ink"}>{words}</span>
          {!driving.stopped && !driving.held && driving.title && <span className="font-normal"> · {driving.title}</span>}
        </h2>
        <span className="-mr-1.5 ml-auto flex shrink-0">
          {driving.stopped || driving.held ? (
            <Action title="Let the agent use the browser again" onClick={handBack}>
              Hand back
            </Action>
          ) : (
            <Action title="Use the tab yourself: the agent can't act in it until you hand it back" onClick={() => control("hold", { held: true })}>
              Take over
            </Action>
          )}
          {/* The lead's rule: Stop stays while the user holds the tab too, as the user's brake. */}
          {!driving.stopped && (
            <Action title="Stop the agent and its browser until you write" onClick={() => control("stop", { stopped: true })}>
              Stop
            </Action>
          )}
        </span>
      </div>
    </section>
  );
}

function Action({ title, onClick, children }: { title: string; onClick: () => void; children: string }) {
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className="relative h-11 rounded-md px-2.5 text-ink transition-colors duration-150 hover:bg-hover md:h-6 md:px-1.5 md:before:absolute md:before:-inset-y-0.5"
    >
      {children}
    </button>
  );
}
