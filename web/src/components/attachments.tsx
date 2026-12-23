import {
  type DragEvent,
  type MouseEvent,
  type SyntheticEvent,
  useCallback,
  useState,
} from "react";
import { kindOf, LARGEST, nameOf, takes, typeOf } from "../lib/tokens";
import type { UploadWatch } from "../lib/zero";
import { FileTile, PlayMark } from "./file-tile";

import { Icon } from "./ui/icon";
import { Spinner } from "./ui/spinner";

// What attaches files to words, wherever they are written: the composer, and an ask's box for words. One look.

// What keeps a file on the machine (zero.upload, for the box's task): how far it got told, Remove its signal.
export type Upload = (file: File, sending?: UploadWatch) => Promise<string>;
type Settle = (id: string, change: Partial<Attached>) => void;

// A file taken: an image's or video's preview at once, its path once kept on the machine. `progress`: the share sent
// so far, 0 to 1; `stop`: Remove's, which stops its upload.
export interface Attached {
  error?: string;
  file: File;
  id: string;
  kept: Promise<string>;
  path?: string;
  preview: string;
  progress?: number;
  stop?: AbortController;
}

export const kindOfPath = (path: string) => kindOf(typeOf(nameOf(path)));
// One already kept on the machine, known by its path: given back to the box, or a draft's.
export const byPath = (path: string, preview?: string): Attached => {
  const name = nameOf(path);
  return {
    id: crypto.randomUUID(),
    file: new File([], name, { type: typeOf(name) }),
    preview: preview ?? "",
    kept: Promise.resolve(path),
    path,
  };
};

const ONLY = "Only images and videos";
const tooLarge = (name: string) =>
  `${name} is over 1 GB: it goes to the Mac in parts, and that would take 15 minutes or more.`;

// A file's upload started: `settle` told how far it got, then its path or its failure. Sent again (Retry), the same
// file sends only the parts not yet kept (zero.upload).
export function uploading(
  file: File,
  id: string,
  upload: Upload,
  settle: Settle
) {
  const stop = new AbortController();
  const kept = upload(file, {
    progress: (progress) => settle(id, { progress }),
    signal: stop.signal,
  });
  kept.then(
    (path) => settle(id, { path }),
    (e) => settle(id, { error: e instanceof Error ? e.message : String(e) })
  );
  return { kept, stop, error: undefined };
}

// The files taken, each uploading from now (`settle` told its path or its failure), and why any was left out: too
// large, or not a kind taken.
export function takeFiles(
  list: Iterable<File>,
  upload: Upload,
  settle: Settle
) {
  const all = [...list];
  const large = all.find((file) => file.size > LARGEST);
  const refused = all.some((file) => !takes(file.type))
    ? ONLY
    : large && tooLarge(large.name);
  const added = all
    .filter((file) => file.size <= LARGEST && takes(file.type))
    .map((file): Attached => {
      const id = crypto.randomUUID();
      return {
        id,
        file,
        preview: kindOf(file.type) === "File" ? "" : URL.createObjectURL(file),
        ...uploading(file, id, upload, settle),
      };
    });
  return { added, refused: all.length ? refused || null : null };
}

// The first attachment that couldn't be kept on the machine, said.
export const keepFailure = (files: Attached[]) => {
  const failed = files.find((a) => a.error);
  return failed
    ? `Zero couldn't keep ${failed.file.name}: ${failed.error}`
    : null;
};

// Files dragged over a box (enters less leaves, as children fire both): its handlers, and whether files are over it.
const hasFiles = (e: DragEvent) => e.dataTransfer.types.includes("Files");
export function useFileDrop(on: boolean, attach: (files: FileList) => unknown) {
  const [over, setOver] = useState(0);
  const onDragEnter = useCallback(
    (e: DragEvent) => on && hasFiles(e) && setOver((n) => n + 1),
    [on]
  );
  const onDragLeave = useCallback(() => setOver((n) => Math.max(0, n - 1)), []);
  const onDragOver = useCallback(
    (e: DragEvent) => on && hasFiles(e) && e.preventDefault(),
    [on]
  );
  const onDrop = useCallback(
    (e: DragEvent) => {
      setOver(0);
      if (on && hasFiles(e)) {
        e.preventDefault();
        attach(e.dataTransfer.files);
      }
    },
    [on, attach]
  );
  return {
    dropping: over > 0,
    handlers: { onDragEnter, onDragLeave, onDragOver, onDrop },
  };
}

// Over the box while files are over it: the Mac's edge and "Drop to attach". `round`: the box's corners.
export function DropCover({ round }: { round: string }) {
  return (
    <span
      className={`bg-composer/90 text-blue ring-blue dark:text-ink dark:ring-ink pointer-events-none absolute inset-0 flex items-center justify-center text-[13px] font-medium ring-[1.5px] ring-inset ${round}`}
    >
      Drop to attach
    </span>
  );
}

// Files dropped in or pasted, as the Mac takes them: files copied attach (their names come as words too), but an
// image beside other words, as a spreadsheet's cells copy, pastes the words. The files to attach, or none.
export function pastedFiles(data: DataTransfer) {
  const pasted = [...data.files];
  const words = data.getData("text/plain");
  return words && !pasted.every((file) => words.includes(file.name))
    ? []
    : pasted;
}

// The attachments shown, each with its upload's spinner and how far it got, or its failure and Retry, and its Remove.
export function Attachments({
  shown,
  remove,
  click,
  retry,
}: {
  shown: Attached[];
  remove: (id: string) => void;
  click: (id: string, withAlt: boolean) => void;
  retry: (id: string) => void;
}) {
  if (shown.length === 0) {
    return null;
  }
  return (
    <ul aria-label="Attached" className="flex gap-2 overflow-x-auto">
      {shown.map((a) => (
        <AttachedItem
          attached={a}
          click={click}
          key={a.id}
          remove={remove}
          retry={retry}
        />
      ))}
    </ul>
  );
}

function AttachedItem({
  attached: a,
  remove,
  click,
  retry,
}: {
  attached: Attached;
  remove: (id: string) => void;
  click: (id: string, withAlt: boolean) => void;
  retry: (id: string) => void;
}) {
  const { id } = a;
  const drop = useCallback(() => remove(id), [remove, id]);
  const again = useCallback(() => retry(id), [retry, id]);
  const opened = useCallback(
    (e: MouseEvent<HTMLButtonElement>) => click(id, e.altKey),
    [click, id]
  );
  return (
    <li
      className={`group/tile relative h-[72px] shrink-0 ${kindOf(a.file.type) === "File" ? "w-[184px]" : "w-[72px]"}`}
      key={a.id}
      title={a.error ?? a.file.name}
    >
      <button
        aria-label={`Open ${a.file.name}`}
        className="block size-full rounded-2xl text-left"
        onClick={opened}
        type="button"
      >
        <AttachedTile attached={a} />
      </button>
      {!(a.path || a.error) && (
        <span className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-1 rounded-2xl bg-black/30">
          <Spinner className="text-white" label="Uploading" size={16} />
          <span className="h-[13px] text-[10px] leading-[13px] font-semibold text-white tabular-nums">
            {a.progress ? `${Math.floor(a.progress * 100)}%` : ""}
          </span>
        </span>
      )}
      {a.error ? (
        <button
          aria-label={`Retry ${a.file.name}: ${a.error}`}
          className="ring-red absolute inset-0 flex flex-col items-center justify-center gap-1 rounded-2xl bg-black/45 text-[10px] font-semibold text-white ring-2 ring-inset"
          onClick={again}
          title={a.error}
          type="button"
        >
          <Icon className="size-4" name="arrow-rotate-clockwise" />
          Retry
        </button>
      ) : null}
      <button
        aria-label={`Remove ${a.file.name}`}
        className="bg-knob text-on-knob absolute top-1 right-1 flex size-[18px] items-center justify-center rounded-full opacity-0 transition-opacity duration-150 group-hover/tile:opacity-100 before:absolute before:-inset-[13px] focus-visible:opacity-100 pointer-coarse:opacity-100"
        onClick={drop}
        type="button"
      >
        <Icon className="size-2.5" name="xmark" />
      </button>
    </li>
  );
}

// A video's tile, as the Mac's VideoBadge: a play mark over it, and its length once its metadata is read.
function VideoTile({ src }: { src: string }) {
  const [seconds, setSeconds] = useState<number | null>(null);
  const loaded = useCallback(
    (e: SyntheticEvent<HTMLVideoElement>) =>
      Number.isFinite(e.currentTarget.duration) &&
      setSeconds(e.currentTarget.duration),
    []
  );
  return (
    <>
      <video
        className="border-border-subtle size-full rounded-2xl border object-cover"
        muted
        onLoadedMetadata={loaded}
        playsInline
        preload="metadata"
        src={src}
      />
      <PlayMark />
      {seconds !== null && (
        <span className="pointer-events-none absolute right-[5px] bottom-[5px] rounded-full bg-black/55 px-[5px] py-px text-[10px] font-semibold text-white tabular-nums">
          {Math.floor(seconds / 60)}:
          {String(Math.floor(seconds % 60)).padStart(2, "0")}
        </span>
      )}
    </>
  );
}

// In a tab of its own: a data URL can't be opened there (Chrome refuses it), so it goes as a blob.
export function openPreview(preview: string) {
  if (!preview.startsWith("data:")) {
    open(preview, "_blank", "noopener");
    return;
  }
  fetch(preview)
    .then((r) => r.blob())
    .then((blob) => open(URL.createObjectURL(blob), "_blank", "noopener"))
    .catch(() => undefined);
}

// An attachment's tile: a file's name and size, a video, else its picture. The iPhone app's share sheet's too.
export function AttachedTile({ attached: a }: { attached: Attached }) {
  const kind = kindOf(a.file.type);
  if (kind === "File") {
    // A draft's, by its path: no size to say.
    return <FileTile name={a.file.name} size={a.file.size || undefined} />;
  }
  if (kind === "Video") {
    return <VideoTile src={a.preview} />;
  }
  // Not come yet (a draft's, by its path): its place kept, no broken image.
  return a.preview ? (
    <img
      alt={a.file.name}
      className="border-border-subtle size-full rounded-2xl border object-cover"
      height={72}
      src={a.preview}
      width={72}
    />
  ) : (
    <span
      aria-label={a.file.name}
      className="border-border-subtle bg-selected block size-full rounded-2xl border"
      role="img"
    />
  );
}
