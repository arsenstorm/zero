import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { newPad, PadsList, usePads } from "../components/Pads";
import { PhoneBar } from "../components/PhoneBar";

import { Icon } from "../components/ui/icon";
import type { PadList } from "../lib/pads";
import { primary } from "../components/ui/look";

export const Route = createFileRoute("/pads/")({ component: PadsIndex });

// The pad shown first, as the Mac picks it: the top one as the tree draws it (in open folders), else the first of all.
function first(list: PadList) {
  const open = new Set(JSON.parse(localStorage.getItem("zero.pads.open") ?? "[]") as string[]);
  const parent = (f: string) => f.slice(0, Math.max(0, f.lastIndexOf("/")));
  const walk = (folder: string, all: boolean): string | undefined => {
    for (const f of list.folders.filter((x) => parent(x) === folder)) {
      const found = (all || open.has(f)) && walk(f, all);
      if (found) return found;
    }
    return list.pads.filter((p) => p.folder === folder).sort((a, b) => a.title.localeCompare(b.title, undefined, { numeric: true }))[0]?.id;
  };
  return walk("", false) ?? walk("", true);
}

// On a phone, Scratchpads is its list; wider, the sidebar lists them and the first opens, or the page says there are none.
function PadsIndex() {
  const { here, trash, workspace } = usePads();
  const navigate = useNavigate();
  const top = here && first(here);
  useEffect(() => {
    if (top && matchMedia("(min-width: 768px)").matches) navigate({ to: "/pads/$id", params: { id: top }, replace: true });
  }, [top, navigate]);
  // Nothing at all (no pad, folder or Trash): on a phone too, the empty page rather than an empty list.
  const empty = here && !here.pads.length;
  const bare = empty && !trash.length && !here.folders.length;
  const create = () => newPad("", workspace, (id) => navigate({ to: "/pads/$id", params: { id } })).catch(() => {});
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Scratchpads" />
      {!bare && (
        <div className="flex min-h-0 flex-1 flex-col pt-3 md:hidden">
          <PadsList />
        </div>
      )}
      {empty && (
        <div className={`flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center ${bare ? "" : "max-md:hidden"}`}>
          <Icon name="note-3" className="size-7 text-faint" />
          <h1 className="text-[17px] font-semibold">{trash.length ? "No scratchpads" : "No scratchpads yet"}</h1>
          {!trash.length && <p className="max-w-sm text-sm text-pretty text-muted">Notes you and your agents share: copy a pad's link to hand it to one.</p>}
          <button type="button" onClick={create} className={primary}>
            New scratchpad
          </button>
        </div>
      )}
    </div>
  );
}
