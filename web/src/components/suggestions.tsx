import { type MouseEvent, useCallback, useEffect, useRef } from "react";
import type { Suggestion } from "../lib/suggest";
import { Icon } from "./ui/icon";

// A row's press never takes the focus from the box.
function keepFocus(e: MouseEvent) {
  e.preventDefault();
}

// The "/" and "@" list over the composer, as the Mac's MentionList: drawn in place 6 px above the box, 32 px rows (an
// icon, the name, what it does; a file's name and its folder), eight showing at most, then it scrolls. The box keeps the focus and the keys
// (composer.tsx); a row's press never takes the focus from it. `data-popup-open`: the page's Escape keys (take back,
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
  const list = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    list.current
      ?.querySelector(`#${CSS.escape(`${id}-${selected}`)}`)
      ?.scrollIntoView({ block: "nearest" });
  }, [id, selected]);
  return (
    <div
      aria-busy={loading || undefined}
      aria-label={loading ? "Loading loops" : "Suggestions"}
      className={`${tray} absolute inset-x-0 bottom-full z-50 mb-1.5 flex max-h-[min(281px,40dvh)] flex-col gap-px overflow-y-auto overscroll-contain p-2`}
      data-popup-open
      id={id}
      onMouseDown={keepFocus}
      ref={list}
      role="listbox"
    >
      {loading
        ? [0, 1, 2].map((i) => (
            <div
              className="flex h-9 shrink-0 items-center gap-2.5 px-2.5 pointer-coarse:h-11"
              key={i}
            >
              <span className="bg-menu-hover size-[18px] rounded-[4px]" />
              <span className="bg-menu-hover h-2.5 w-28 rounded-full" />
            </div>
          ))
        : items.map((item, i) => (
            <SuggestionRow
              hover={hover}
              i={i}
              id={id}
              item={item}
              key={`${item.kind} ${item.insert}`}
              pick={pick}
              selected={selected}
            />
          ))}
    </div>
  );
}

function SuggestionRow({
  id,
  item,
  i,
  selected,
  pick,
  hover,
}: {
  id: string;
  item: Suggestion;
  i: number;
  selected: number;
  pick: (i: number) => void;
  hover: (i: number) => void;
}) {
  const click = useCallback(() => pick(i), [pick, i]);
  const move = useCallback(
    () => i !== selected && hover(i),
    [i, selected, hover]
  );
  return (
    // Out of the tab order: the field keeps the focus and points at the option it has (aria-activedescendant).
    <button
      aria-selected={i === selected}
      className="aria-selected:bg-menu-hover aria-selected:text-menu-hot flex h-9 shrink-0 cursor-default items-center gap-2.5 rounded-xl px-2.5 text-left text-sm whitespace-nowrap select-none pointer-coarse:h-11 pointer-coarse:text-[15px]"
      id={`${id}-${i}`}
      onClick={click}
      onPointerMove={move}
      role="option"
      tabIndex={-1}
      type="button"
    >
      <Icon
        className="text-menu-icon size-[18px] shrink-0"
        name={icons[item.kind]}
      />
      {item.kind === "file" ? (
        <FileName path={item.insert.slice(1)} />
      ) : (
        <>
          <span className="shrink-0">{item.insert}</span>
          {item.detail ? <span className={detail}>{item.detail}</span> : null}
        </>
      )}
    </button>
  );
}

// A card that grows out of the composer (Paper's ComposerTray): radius 20, a 1 px border, the elevated fill and the
// composer's shadow: these suggestions and the + menu. The docked ask and the rewind bar, in chunks loaded later, write
// it out: a module shared with them would be a first-load file of its own.
export const tray =
  "rounded-[20px] border border-border bg-elevated shadow-[0_0_0_1px_#0000000a,0_2px_8px_#0000000a,0_4px_80px_8px_#00000006] dark:shadow-none";

const icons = {
  command: "command",
  file: "file-content",
  loop: "repeat",
} as const;
const detail = "text-faint min-w-0 truncate text-sm";

// "@name", then its folder cut from the start, as the Mac's (the end of a path tells it apart).
function FileName({ path }: { path: string }) {
  const cut = path.lastIndexOf("/");
  return (
    <>
      <span className="min-w-0 shrink truncate">@{path.slice(cut + 1)}</span>
      {cut > 0 ? (
        <span className={`${detail} shrink-[2]`} dir="rtl">
          <bdi dir="ltr">{path.slice(0, cut)}</bdi>
        </span>
      ) : null}
    </>
  );
}
