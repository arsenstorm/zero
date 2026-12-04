import {
  createFileRoute,
  useNavigate,
  useRouter,
} from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  useCallback,
  useEffect,
  useState,
} from "react";

import { PhoneBar } from "../components/phone-bar";
import { primary } from "../components/ui/look";
import {
  WorkspaceGlyph,
  workspaceColors,
  workspaceIcons,
} from "../components/workspace-mark";
import { setDraft } from "../lib/draft";
import { errorText, zero } from "../lib/zero";

const NUMBER_SUFFIX = /-\d$/u;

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
  useEffect(() => {
    setDraft({ glyph, color });
    return () => setDraft(null);
  }, [glyph, color]);

  // Shown at once; refused, the workspace shown before comes back and the Rail says why.
  const create = useCallback(
    (e: FormEvent) => {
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
      made.catch((error) => {
        if (zero.state.workspace === id) {
          zero.showWorkspace(shown);
        }
        zero.fail(`Zero couldn't make ${picked.name}: ${errorText(error)}`);
        // Its name and picks back in the form: there at once if the user is still where making it left them.
        refused = picked;
        if (router.state.location.pathname === "/") {
          navigate({ to: "/workspaces/new", replace: true });
        }
      });
    },
    [name, glyph, color, navigate, router]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setName(e.target.value),
    []
  );
  const noColor = useCallback(() => setColor(""), []);
  const cancel = useCallback(() => navigate({ to: "/" }), [navigate]);

  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="New workspace" />
      <form className="min-h-0 flex-1 overflow-y-auto" onSubmit={create}>
        <div className="mx-auto flex max-w-[460px] flex-col gap-6 px-4 pt-6 pb-10 md:pt-16">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">
            New workspace
          </h1>
          <label className="flex flex-col gap-2">
            <span className={label}>Name</span>
            <input
              autoFocus
              className="bg-well placeholder:text-faint focus-visible:ring-ink/70 h-11 w-full rounded-lg px-3 text-base outline-none ring-inset focus-visible:ring-[1.5px] md:h-[30px] md:text-sm pointer-coarse:text-base"
              data-1p-ignore
              onChange={type}
              placeholder="Personal, a client, a side project"
              value={name}
            />
          </label>
          <fieldset className="flex flex-col gap-2">
            <legend className={`${label} mb-2`}>Icon</legend>
            <div className={well}>
              {workspaceIcons.map((icon) => (
                <IconCell
                  chosen={glyph === icon}
                  icon={icon}
                  key={icon}
                  pick={setGlyph}
                />
              ))}
            </div>
          </fieldset>
          <fieldset className="flex flex-col gap-2">
            <legend className={`${label} mb-2`}>Colour</legend>
            <div className={well}>
              <button
                aria-label="No colour"
                aria-pressed={!color}
                className={cell}
                onClick={noColor}
                type="button"
              >
                <span className="border-faint after:bg-faint relative size-[18px] rounded-full border after:absolute after:top-1/2 after:left-1/2 after:h-px after:w-[18px] after:-translate-1/2 after:-rotate-45" />
              </button>
              {Object.entries(workspaceColors).map(([colorName, value]) => (
                <ColorCell
                  chosen={color === colorName}
                  key={colorName}
                  name={colorName}
                  pick={setColor}
                  value={value}
                />
              ))}
            </div>
          </fieldset>
          <div className="flex justify-end gap-2">
            <button
              className="bg-well hover:bg-selected relative h-9 rounded-lg px-3.5 text-sm font-medium transition-colors duration-150 after:absolute after:inset-x-0 after:-inset-y-1 md:h-8 md:after:hidden"
              onClick={cancel}
              type="button"
            >
              Cancel
            </button>
            <button className={primary} disabled={!name.trim()} type="submit">
              Create workspace
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}

function IconCell({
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
      aria-label={icon.replace(NUMBER_SUFFIX, "").replaceAll("-", " ")}
      aria-pressed={chosen}
      className={cell}
      onClick={click}
      type="button"
    >
      <WorkspaceGlyph
        className={`size-[17px] ${chosen ? "text-ink" : "text-muted"}`}
        fill={chosen ? "glyph" : "outline"}
        glyph={icon}
      />
    </button>
  );
}

function ColorCell({
  name,
  value,
  chosen,
  pick,
}: {
  name: string;
  value: string;
  chosen: boolean;
  pick: (color: string) => void;
}) {
  const click = useCallback(() => pick(name), [pick, name]);
  return (
    <button
      aria-label={name}
      aria-pressed={chosen}
      className={cell}
      onClick={click}
      type="button"
    >
      <span
        className="size-[18px] rounded-full"
        style={{ backgroundColor: value }}
      />
    </button>
  );
}
