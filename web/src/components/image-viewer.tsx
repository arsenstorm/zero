import { Dialog } from "@base-ui/react/dialog";
import {
  type KeyboardEvent,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import { pictureSize } from "../lib/picture-size";
import { nameOf } from "../lib/tokens";
import { MESSAGE_SIDE, type PictureSource, zero } from "../lib/zero";

// The largest zerod makes, as the Mac's lightbox asks.
const SIDE = 2400;

// An image opened in Zero, as the Mac's ImageViewer: over the whole page, as large as fits with 48 px around it, until
// Escape or a click outside it. ← ↑ and → ↓ step between its message's images. Instant: no motion in or out. Shows
// the message's tile at once, then zerod's large copy when it comes.
export default function ImageViewer({
  paths,
  index: first,
  from,
  close,
}: {
  paths: string[];
  index: number;
  // The conversation's task and machine (prose.tsx PictureFrom).
  from: PictureSource;
  close: () => void;
}) {
  const [index, setIndex] = useState(first);
  const path = paths[index];
  const [large, setLarge] = useState<Record<string, string>>({});
  useEffect(() => {
    let live = true;
    zero.image(path, SIDE, from).then(
      (url) => live && setLarge((had) => ({ ...had, [path]: url })),
      () => undefined
    );
    return () => {
      live = false;
    };
  }, [path, from]);
  const shown =
    large[path] ??
    zero.seen.get(`${SIDE} ${path}`) ??
    zero.seen.get(`${MESSAGE_SIDE} ${path}`);
  const size = useMemo(() => (shown ? pictureSize(shown) : undefined), [shown]);
  // As large as fits, the tile and the large copy in the same box (one ratio), so nothing moves when it comes.
  const ratio = size ? size.width / size.height : null;
  const step = useCallback(
    (by: number) => setIndex((i) => (i + by + paths.length) % paths.length),
    [paths.length]
  );
  const key = useCallback(
    (e: KeyboardEvent) => {
      const by = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[
        e.key
      ];
      if (by && paths.length > 1) {
        e.preventDefault();
        step(by);
      }
    },
    [step, paths.length]
  );
  const name = nameOf(path);
  const change = useCallback((open: boolean) => !open && close(), [close]);
  return (
    <Dialog.Root onOpenChange={change} open>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-black/55" />
        {/* The popup lets the pointer through around the image: a click there reaches the backdrop and closes it. */}
        <Dialog.Popup
          aria-label={name}
          className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-(--around) outline-none [--around:48px] max-md:[--around:16px]"
          onKeyDown={key}
        >
          <Dialog.Title className="sr-only">{name}</Dialog.Title>
          {shown ? (
            <img
              alt={name}
              className="pointer-events-auto max-h-full max-w-full rounded-[10px] object-cover shadow-[0_8px_24px_rgb(0_0_0/0.35)] ring-1 ring-white/15"
              height={size?.height}
              key={path}
              src={shown}
              style={
                ratio
                  ? {
                      aspectRatio: ratio,
                      width: `min(100%, calc((100dvh - 2 * var(--around)) * ${ratio}))`,
                      height: "auto",
                    }
                  : undefined
              }
              width={size?.width}
            />
          ) : null}
          {paths.length > 1 ? (
            <span className="absolute bottom-[max(18px,env(safe-area-inset-bottom))] left-1/2 -translate-x-1/2 rounded-full bg-black/45 px-2.5 py-[5px] text-[12px] font-medium text-white/85 tabular-nums">
              {index + 1} of {paths.length}
            </span>
          ) : null}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
