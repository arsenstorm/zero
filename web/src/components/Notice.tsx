import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";

declare module "@tanstack/react-router" {
  interface HistoryState {
    // The Later item a task was just saved as (TaskMenu's Save for later), and when: the page it went to says so, for
    // what is left of its 6 s (a reload or Back keeps the state). `id` is "" until zerod has answered.
    savedForLater?: { id: string; at: number };
  }
}

// What just happened and its one way on, in a pill ("Rewound · Undo"): placed by the caller.
export function Notice({
  text,
  action,
  onAction,
  waiting,
  className = "",
}: {
  text: string;
  action: string;
  onAction: () => void;
  waiting?: boolean;
  className?: string;
}) {
  return (
    <p
      className={`border-line bg-composer shadow-card flex h-7 items-center gap-1.5 rounded-full border px-3 text-[13px] ${className}`}
      role="status"
    >
      <span className="text-muted">{text}</span>
      <span className="text-faint">·</span>
      {/* A finger's 44 px: the pill's 28 and 8 above and below. */}
      <button
        className="disabled:text-faint relative font-medium hover:underline disabled:no-underline pointer-coarse:after:absolute pointer-coarse:after:-inset-x-3 pointer-coarse:after:-inset-y-2"
        disabled={waiting}
        onClick={onAction}
        type="button"
      >
        {action}
      </button>
    </p>
  );
}

// "Saved to Later · Open" for 6 s after Save for later, which goes home: the task leaves the list, and this says where
// it went. Placed twice: at the foot of New task beside the list, and on a phone (home is the list) at the window's.
export function SavedForLater({ className }: { className: string }) {
  const navigate = useNavigate();
  const saved = useRouterState({
    select: (s) => s.location.state.savedForLater,
  });
  // Read as it renders, so it shows in the frame Save for later went home in; the timer only takes it down.
  const [, expire] = useState(0);
  const until = saved ? saved.at + 6000 : 0;
  const left = until - Date.now();
  useEffect(() => {
    const wait = until - Date.now();
    if (wait <= 0) {
      return;
    }
    const gone = setTimeout(() => expire((n) => n + 1), wait);
    return () => clearTimeout(gone);
  }, [until]);
  const id = saved?.id;
  const open = useCallback(
    () => id && navigate({ to: "/later/$id", params: { id } }),
    [id, navigate]
  );
  if (!saved || left <= 0) {
    return null;
  }
  return (
    <Notice
      action="Open"
      className={className}
      onAction={open}
      text="Saved to Later"
      waiting={!saved.id}
    />
  );
}
