import { bytes } from "../lib/details";
import { middle } from "../lib/rail";
import { Icon } from "./ui/icon";

// An attached file that isn't an image or a video: no preview, its icon, its name cut in the middle (its extension
// stays), and its size where it's known (one taken here; a draft's comes back by its path alone).
export function FileTile({ name, size }: { name: string; size?: number }) {
  return (
    <span className="border-stroke bg-selected flex size-full items-center gap-2.5 rounded-[10px] border px-3">
      <Icon className="text-muted size-5 shrink-0" name="file-content" />
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-[13px] leading-tight font-medium whitespace-nowrap">
          {middle(name, 20)}
        </span>
        {size !== undefined && (
          <span className="text-faint text-xs leading-tight tabular-nums">
            {bytes(size)}
          </span>
        )}
      </span>
    </span>
  );
}

// A video's mark over its tile, as the Mac's VideoBadge: a play glyph in a dark circle.
export function PlayMark() {
  return (
    <span className="pointer-events-none absolute inset-0 m-auto flex size-[30px] items-center justify-center rounded-full bg-black/55 text-white">
      <Icon className="size-[13px]" fill="glyph" name="media-play" />
    </span>
  );
}
