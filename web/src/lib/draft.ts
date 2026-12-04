import { useSyncExternalStore } from "react";

// The workspace being made on New workspace, while that page is open: its glyph and colour as picked so far. The rail
// draws its mark where the + is, as the Mac's (WorkspaceView.swift `add`).
export type Draft = { glyph: string; color: string } | null;
let draft: Draft = null;
const told = new Set<() => void>();
export function setDraft(next: Draft) {
  draft = next;
  for (const tell of told) {
    tell();
  }
}
export const useDraft = () =>
  useSyncExternalStore(
    (tell) => {
      told.add(tell);
      return () => told.delete(tell);
    },
    () => draft,
    () => null
  );
