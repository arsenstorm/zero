import { type ChangeEvent, type FormEvent, useCallback, useState } from "react";
import type { Workspace } from "../lib/zero";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { button, field, primary } from "./ui/look";
import {
  WorkspaceGlyph,
  workspaceColors,
  workspaceIcons,
} from "./workspace-mark";

// A workspace's name, icon and colour, as New workspace picks them: shown at once, a refusal in the page's error line.
export default function EditWorkspace({
  workspace,
  onClose,
  save: saved,
}: {
  workspace: Workspace;
  onClose: () => void;
  save: (workspace: Workspace) => void;
}) {
  const [name, setName] = useState(workspace.name);
  const [glyph, setGlyph] = useState(workspace.glyph);
  const [color, setColor] = useState(workspace.color);
  const save = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      saved({ ...workspace, name: name.trim(), glyph, color });
      onClose();
    },
    [saved, workspace, name, glyph, color, onClose]
  );
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setName(e.target.value),
    []
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent>
        <form className="flex flex-col gap-4" onSubmit={save}>
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            Edit {workspace.name}
          </DialogTitle>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Name
            <input
              autoFocus
              className={field}
              data-1p-ignore
              disabled={workspace.id === "zero"}
              onChange={type}
              value={name}
            />
          </label>
          {workspace.id !== "zero" && (
            <>
              <fieldset
                aria-label="Icon"
                className="bg-well flex min-w-0 flex-wrap gap-1 rounded-xl p-1.5"
              >
                {workspaceIcons.map((icon) => (
                  <GlyphCell
                    chosen={glyph === icon}
                    icon={icon}
                    key={icon}
                    pick={setGlyph}
                  />
                ))}
              </fieldset>
              <fieldset
                aria-label="Colour"
                className="bg-well flex min-w-0 flex-wrap gap-1 rounded-xl p-1.5"
              >
                {["", ...Object.keys(workspaceColors)].map((c) => (
                  <ColorCell
                    chosen={color === c}
                    color={c}
                    key={c || "none"}
                    pick={setColor}
                  />
                ))}
              </fieldset>
            </>
          )}

          <div className="flex justify-end gap-2">
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button className={primary} disabled={!name.trim()} type="submit">
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

const cell =
  "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";

function GlyphCell({
  icon,
  chosen,
  pick,
}: {
  icon: string;
  chosen: boolean;
  pick: (icon: string) => void;
}) {
  const click = useCallback(() => pick(icon), [pick, icon]);
  return (
    <button
      aria-label={icon}
      aria-pressed={chosen}
      className={cell}
      onClick={click}
      type="button"
    >
      <WorkspaceGlyph className="size-4" fill="outline" glyph={icon} />
    </button>
  );
}

function ColorCell({
  color,
  chosen,
  pick,
}: {
  color: string;
  chosen: boolean;
  pick: (color: string) => void;
}) {
  const click = useCallback(() => pick(color), [pick, color]);
  return (
    <button
      aria-label={color || "No colour"}
      aria-pressed={chosen}
      className={cell}
      onClick={click}
      type="button"
    >
      <span
        className="border-stroke size-4 rounded-full border"
        style={{ background: workspaceColors[color] }}
      />
    </button>
  );
}
