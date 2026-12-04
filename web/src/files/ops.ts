// zerod's read-only ops on a task's folder (PROTOCOL.md: taskChanges, fileDiff, folder, file) and its `files` event.
// Every path is relative to the task's folder.
import { useEffect, useRef } from "react";
import { mirrored } from "../lib/network";
import { useZero, zero } from "../lib/zero";

export type Status =
  | "added"
  | "modified"
  | "deleted"
  | "renamed"
  | "copied"
  | "typechange";
export interface ChangeRow {
  binary: boolean;
  deletions: number;
  from?: string;
  insertions: number;
  path: string;
  status: Status;
}
export type Changes =
  | {
      repo: true;
      folder: string;
      head: string | null;
      files: ChangeRow[];
      turn: { item: string; files: ChangeRow[] } | null;
      more?: boolean;
    }
  | { repo: false; folder: string };
export type Base = "head" | "turn";
export interface FileDiff {
  binary?: true;
  from?: string;
  newText?: string;
  oldText?: string;
  patch?: string;
  path: string;
  status: Status;
  tooLarge?: true;
}
export interface Entry {
  ignored?: true;
  kind: "dir" | "file" | "link";
  name: string;
  size: number;
  status?: Status;
}
export interface Folder {
  entries: Entry[];
  more?: number;
  path: string;
}
export interface FileText {
  at: number;
  binary?: true;
  more?: number;
  path: string;
  size: number;
  text?: string;
}

export const taskChanges = (session: string) =>
  zero.call("taskChanges", { session }) as Promise<Changes>;
export const fileDiff = (session: string, path: string, base: Base) =>
  zero.call("fileDiff", { session, path, base }) as Promise<FileDiff>;
export const folder = (
  session: string,
  path: string,
  ignored = false,
  at?: number
) =>
  zero.call("folder", {
    session,
    path,
    ignored,
    ...(at && { at }),
  }) as Promise<Folder>;
export const file = (session: string, path: string, at?: number) =>
  zero.call("file", { session, path, ...(at && { at }) }) as Promise<FileText>;

/** A file read on, part after part (each starts where the last ended), until past `upTo`: one text from 0. */
export async function fileUpTo(
  session: string,
  path: string,
  upTo: number
): Promise<FileText> {
  const readParts = async (got: FileText): Promise<FileText> => {
    if (got.more === undefined || got.more >= upTo) {
      return got;
    }
    const next = await file(session, path, got.more);
    return readParts({
      ...next,
      at: 0,
      text: (got.text ?? "") + (next.text ?? ""),
    });
  };
  return readParts(await file(session, path));
}

// The task's files as they change: `changed(paths)` on each `files` event (paths [] when HEAD or the turn moved), and
// once on every connection, as what changed while away was missed. Another Mac's task isn't watched from here (zerod
// forwards no watch): read as it opens and again as each of its turns ends, not on a timer, as each read writes the
// changed files into that repository's objects.
export function useFiles(session: string, changed: (paths: string[]) => void) {
  const status = useZero((s) => s.status);
  const latest = useRef(changed);
  latest.current = changed;
  const theirs = mirrored(session);
  const turn = useZero((s) =>
    theirs ? s.conversations[session]?.status : undefined
  );
  const busy = turn === "working" || turn === "starting";
  useEffect(() => {
    if (mirrored(session) && status === "ready" && !busy) {
      latest.current([]);
    }
  }, [session, status, busy]);
  useEffect(() => {
    if (status !== "ready" || mirrored(session)) {
      return;
    }
    const heard = (e: Event) => {
      const { session: of, paths } = (e as CustomEvent).detail;
      if (of === session) {
        latest.current(paths ?? []);
      }
    };
    zero.events.addEventListener("files", heard);
    zero.call("watchFiles", { session }).then(
      () => latest.current([]),
      () => undefined
    );
    return () => {
      zero.events.removeEventListener("files", heard);
      zero.call("unwatchFiles", { session }).catch(() => undefined);
    };
  }, [session, status]);
}
