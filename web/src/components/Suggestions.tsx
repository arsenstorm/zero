import { useEffect, useRef } from "react";
import type { Suggestion } from "../lib/suggest";
import { Icon } from "./ui/icon";

// The "/" and "@" list over the composer, as the Mac's MentionList: drawn in place 6 px above the box, 32 px rows (an
// icon, the name, what it does), eight showing at most, then it scrolls. The box keeps the focus and the keys
// (Composer.tsx); a row's press never takes the focus from it. `data-popup-open`: the page's Escape keys (take back,
// rewind) leave this Escape to the list.
export function Suggestions({
  id,
  items,
  selected,
  loading,
  pick,
  hover,
}: {
  id: string;
  items: Suggestion[];
  selected: number;
  loading: boolean;
  pick: (i: number) => void;
  hover: (i: number) => void;
}) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(
    () =>
      void list.current
        ?.querySelector(`#${CSS.escape(`${id}-${selected}`)}`)
        ?.scrollIntoView({ block: "nearest" }),
    [id, selected]
  );
  return (
    <div
      aria-busy={loading || undefined}
      aria-label={loading ? "Loading loops" : "Suggestions"}
      className="absolute inset-x-0 bottom-full z-50 mb-1.5 flex max-h-[min(281px,40dvh)] flex-col gap-px overflow-y-auto overscroll-contain rounded-[14px] border border-menu-stroke bg-menu p-1.5 text-menu-text shadow-float"
      data-popup-open
      id={id}
      onMouseDown={(e) => e.preventDefault()}
      ref={list}
      role="listbox"
    >
      {loading
        ? [0, 1, 2].map((i) => (
            <div
              className="flex h-8 shrink-0 items-center gap-2 px-2.5 pointer-coarse:h-11"
              key={i}
            >
              <span className="size-[13px] rounded-[3px] bg-menu-hover" />
              <span className="h-2.5 w-28 rounded-full bg-menu-hover" />
            </div>
          ))
        : items.map((item, i) => (
            <div
              aria-selected={i === selected}
              className="flex h-8 shrink-0 cursor-default items-center gap-2 rounded-lg px-2.5 text-[13px] font-[450] whitespace-nowrap select-none aria-selected:bg-menu-hover aria-selected:text-menu-hot pointer-coarse:h-11 pointer-coarse:text-[15px]"
              id={`${id}-${i}`}
              key={item.insert}
              onClick={() => pick(i)}
              onPointerMove={() => i !== selected && hover(i)}
              role="option"
            >
              <Icon
                className="size-[13px] shrink-0 text-menu-icon"
                name={item.kind === "loop" ? "repeat" : "command"}
              />
              <span className="shrink-0">{item.insert}</span>
              {item.detail && (
                <span className="min-w-0 truncate text-[12px] text-muted pointer-coarse:text-[13px]">
                  {item.detail}
                </span>
              )}
            </div>
          ))}
    </div>
  );
}
