import { bytes } from "../lib/details";
import { middle } from "../lib/rail";
import { Icon } from "./ui/icon";

// An attached file that isn't an image or a video: no preview, its icon, its name cut in the middle (its extension
// stays), and its size where it's known (one taken here; a draft's comes back by its path alone).
export function FileTile({ name, size }: { name: string; size?: number }) {
  return (
    <span className="flex size-full items-center gap-2.5 rounded-[10px] border border-stroke bg-selected px-3">
      <Icon name="file-content" className="size-5 shrink-0 text-muted" />
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-[13px] leading-tight font-medium whitespace-nowrap">
          {middle(name, 20)}
        </span>
        {size !== undefined && (
          <span className="text-xs leading-tight text-faint tabular-nums">
            {bytes(size)}
          </span>
        )}
      </span>
    </span>
  );
}
