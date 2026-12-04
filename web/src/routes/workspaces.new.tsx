import {
  createFileRoute,
  useNavigate,
  useRouter,
} from "@tanstack/react-router";
import { type FormEvent, useEffect, useState } from "react";

import { PhoneBar } from "../components/PhoneBar";
import { Icon } from "../components/ui/icon";
import {
  WorkspaceGlyph,
  workspaceColors,
  workspaceIcons,
} from "../components/WorkspaceMark";
import { setDraft } from "../lib/draft";
import { errorText, zero } from "../lib/zero";
import { primary } from "../components/ui/look";

export const Route = createFileRoute("/workspaces/new")({
  component: NewWorkspace,
});

const label = "px-0.5 text-[13px] font-medium text-muted md:text-xs";
const well = "flex flex-wrap gap-1 rounded-xl bg-well p-1.5";
const cell =
  "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";

// A workspace zerod refused: its name, icon and colour, for the form the next time it opens.
let refused: { name: string; glyph: string; color: string } | null = null;

// The Mac's New workspace page: a name, an icon, a colour; made, it's shown, on its tasks.
function NewWorkspace() {
  const navigate = useNavigate();
  const router = useRouter();
  // What a refused one had: back in the form, once.
  const [was] = useState(() => {
    const kept = refused;
    refused = null;
    return kept;
  });
  const [name, setName] = useState(was?.name ?? "");
  const [glyph, setGlyph] = useState<string>(was?.glyph ?? workspaceIcons[0]);
  const [color, setColor] = useState(was?.color ?? "");
  // The rail shows the mark being made where its + is, while this page is open.
  useEffect(
    () => (setDraft({ glyph, color }), () => setDraft(null)),
    [glyph, color]
  );

  // Shown at once; refused, the workspace shown before comes back and the Rail says why.
  function create(e: FormEvent) {
    e.preventDefault();
    if (!name.trim()) {
      return;
    }
    const shown = zero.state.workspace;
    const { id, made } = zero.makeWorkspace({
      name: name.trim(),
      glyph,
      color,
    });
    zero.showWorkspace(id);
    navigate({ to: "/", state: { workspace: id } });
    const picked = { name: name.trim(), glyph, color };
    made.catch((e) => {
      if (zero.state.workspace === id) {
        zero.showWorkspace(shown);
      }
      zero.fail(`Zero couldn't make ${picked.name}: ${errorText(e)}`);
      // Its name and picks back in the form: there at once if the user is still where making it left them.
      refused = picked;
      if (router.state.location.pathname === "/") {
        navigate({ to: "/workspaces/new", replace: true });
      }
    });
  }

  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="New workspace" />
      <form onSubmit={create} className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[460px] flex-col gap-6 px-4 pt-6 pb-10 md:pt-16">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">
            New workspace
          </h1>
          <label className="flex flex-col gap-2">
            <span className={label}>Name</span>
            <input
              data-1p-ignore
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Personal, a client, a side project"
              autoFocus
              className="h-11 w-full rounded-lg bg-well px-3 text-base ring-inset outline-none placeholder:text-faint focus-visible:ring-[1.5px] focus-visible:ring-ink/70 md:h-[30px] md:text-sm pointer-coarse:text-base"
            />
          </label>
          <fieldset className="flex flex-col gap-2">
            <legend className={`${label} mb-2`}>Icon</legend>
            <div className={well}>
              {workspaceIcons.map((icon) => (
                <button
                  key={icon}
                  type="button"
                  aria-label={icon.replace(/-\d$/, "").replaceAll("-", " ")}
                  aria-pressed={glyph === icon}
                  onClick={() => setGlyph(icon)}
                  className={cell}
                >
                  <WorkspaceGlyph
                    glyph={icon}
                    fill={glyph === icon ? "glyph" : "outline"}
                    className={`size-[17px] ${glyph === icon ? "text-ink" : "text-muted"}`}
                  />
                </button>
              ))}
            </div>
          </fieldset>
          <fieldset className="flex flex-col gap-2">
            <legend className={`${label} mb-2`}>Colour</legend>
            <div className={well}>
              <button
                type="button"
                aria-label="No colour"
                aria-pressed={!color}
                onClick={() => setColor("")}
                className={cell}
              >
                <span className="relative size-[18px] rounded-full border border-faint after:absolute after:top-1/2 after:left-1/2 after:h-px after:w-[18px] after:-translate-1/2 after:-rotate-45 after:bg-faint" />
              </button>
              {Object.entries(workspaceColors).map(([name, value]) => (
                <button
                  key={name}
                  type="button"
                  aria-label={name}
                  aria-pressed={color === name}
                  onClick={() => setColor(name)}
                  className={cell}
                >
                  <span
                    className="size-[18px] rounded-full"
                    style={{ backgroundColor: value }}
                  />
                </button>
              ))}
            </div>
          </fieldset>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => navigate({ to: "/" })}
              className="relative h-9 rounded-lg bg-well px-3.5 text-sm font-medium transition-colors duration-150 after:absolute after:inset-x-0 after:-inset-y-1 hover:bg-selected md:h-8 md:after:hidden"
            >
              Cancel
            </button>
            <button type="submit" disabled={!name.trim()} className={primary}>
              Create workspace
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}
