import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { type FormEvent, useState } from "react";

import { PhoneBar } from "../components/PhoneBar";
import { Icon } from "../components/ui/icon";
import { WorkspaceGlyph, workspaceColors, workspaceIcons } from "../components/WorkspaceMark";
import { zero } from "../lib/zero";
import { primary } from "../components/ui/look";

export const Route = createFileRoute("/workspaces/new")({ component: NewWorkspace });

const label = "px-0.5 text-[13px] font-medium text-muted md:text-xs";
const well = "flex flex-wrap gap-1 rounded-xl bg-well p-1.5";
const cell = "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";

// The Mac's New workspace page: a name, an icon, a colour; made, it's shown, on its tasks.
function NewWorkspace() {
  const navigate = useNavigate();
  const [name, setName] = useState("");
  const [glyph, setGlyph] = useState<string>(workspaceIcons[0]);
  const [color, setColor] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function create(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    try {
      const made = await zero.saveWorkspace({ name: name.trim(), glyph, color });
      zero.showWorkspace(made.id);
      navigate({ to: "/" });
    } catch (e) {
      setError(`Zero couldn't make it: ${e instanceof Error ? e.message : String(e)}`);
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="New workspace" />
      <form onSubmit={create} className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[460px] flex-col gap-6 px-4 pt-6 pb-10 md:pt-16">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">New workspace</h1>
          <label className="flex flex-col gap-2">
            <span className={label}>Name</span>
            <input data-1p-ignore
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Personal, a client, a side project"
              autoFocus
              className="h-11 w-full rounded-lg bg-well px-3 text-base outline-none placeholder:text-faint md:h-[30px] md:text-sm"
            />
          </label>
          <fieldset className="flex flex-col gap-2">
            <legend className={`${label} mb-2`}>Icon</legend>
            <div className={well}>
              {workspaceIcons.map((icon) => (
                <button key={icon} type="button" aria-label={icon.replace(/-\d$/, "").replaceAll("-", " ")} aria-pressed={glyph === icon} onClick={() => setGlyph(icon)} className={cell}>
                  <WorkspaceGlyph glyph={icon} fill={glyph === icon ? "glyph" : "outline"} className={`size-[17px] ${glyph === icon ? "text-ink" : "text-muted"}`} />
                </button>
              ))}
            </div>
          </fieldset>
          <fieldset className="flex flex-col gap-2">
            <legend className={`${label} mb-2`}>Colour</legend>
            <div className={well}>
              <button type="button" aria-label="No colour" aria-pressed={!color} onClick={() => setColor("")} className={cell}>
                <span className="relative size-[18px] rounded-full border border-faint after:absolute after:top-1/2 after:left-1/2 after:h-px after:w-[18px] after:-translate-1/2 after:-rotate-45 after:bg-faint" />
              </button>
              {Object.entries(workspaceColors).map(([name, value]) => (
                <button key={name} type="button" aria-label={name} aria-pressed={color === name} onClick={() => setColor(name)} className={cell}>
                  <span className="size-[18px] rounded-full" style={{ backgroundColor: value }} />
                </button>
              ))}
            </div>
          </fieldset>
          {error && (
            <p role="alert" className="flex items-center gap-2 text-sm text-red">
              <Icon name="triangle-warning" fill="glyph" className="size-4" />
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => navigate({ to: "/" })} className="h-9 rounded-lg bg-well px-3.5 text-sm font-medium transition-colors duration-150 hover:bg-selected md:h-8">
              Cancel
            </button>
            <button type="submit" disabled={!name.trim() || busy} className={primary}>
              Create workspace
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}
