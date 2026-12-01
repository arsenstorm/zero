// zerod's read-only ops on a task's folder (PROTOCOL.md: taskChanges, fileDiff, folder, file) and its `files` event.
// Every path is relative to the task's folder.
import { useEffect, useRef } from "react";
import { useZero, zero } from "../lib/zero";

export type Status = "added" | "modified" | "deleted" | "renamed" | "copied" | "typechange";
export type ChangeRow = { path: string; status: Status; from?: string; insertions: number; deletions: number; binary: boolean };
export type Changes =
  | { repo: true; folder: string; head: string | null; files: ChangeRow[]; turn: { item: string; files: ChangeRow[] } | null; more?: boolean }
  | { repo: false; folder: string };
export type Base = "head" | "turn";
export type FileDiff = { path: string; from?: string; status: Status; oldText?: string; newText?: string; patch?: string; binary?: true; tooLarge?: true };
export type Entry = { name: string; kind: "dir" | "file" | "link"; size: number; ignored?: true; status?: Status };
export type Folder = { path: string; entries: Entry[]; more?: number };
export type FileText = { path: string; size: number; from: number; text?: string; more?: number; binary?: true };

export const taskChanges = (session: string) => zero.call("taskChanges", { session }) as Promise<Changes>;
export const fileDiff = (session: string, path: string, base: Base) => zero.call("fileDiff", { session, path, base }) as Promise<FileDiff>;
export const folder = (session: string, path: string, ignored = false, from?: number) =>
  zero.call("folder", { session, path, ignored, ...(from && { from }) }) as Promise<Folder>;
export const file = (session: string, path: string, from?: number) => zero.call("file", { session, path, ...(from && { from }) }) as Promise<FileText>;

// The task's files as they change: `changed(paths)` on each `files` event (paths [] when HEAD or the turn moved), and
// once on every connection, as what changed while away was missed.
export function useFiles(session: string, changed: (paths: string[]) => void) {
  const status = useZero((s) => s.status);
  const latest = useRef(changed);
  latest.current = changed;
  useEffect(() => {
    if (status !== "ready") return;
    const heard = (e: Event) => {
      const { session: of, paths } = (e as CustomEvent).detail;
      if (of === session) latest.current(paths ?? []);
    };
    zero.events.addEventListener("files", heard);
    zero.call("watchFiles", { session }).then(() => latest.current([]), () => {});
    return () => {
      zero.events.removeEventListener("files", heard);
      zero.call("unwatchFiles", { session }).catch(() => {});
    };
  }, [session, status]);
}
