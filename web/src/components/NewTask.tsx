import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { levelsOf, type Permissions } from "../lib/models";
import { type Provider, useZero, zero } from "../lib/zero";
import { Composer } from "./Composer";
import { ProjectPick } from "./Folders";
import { EffortPick, ModelPick, PermissionsPick } from "./RunAs";
import { Logo } from "./Logo";
import { PhoneBar } from "./PhoneBar";
import { NoAccount } from "./SignIns";
import { picked, Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./ui/select";

const providers: Provider[] = ["claude", "codex", "opencode"];

// A pick kept in this browser, for the next New task: the agent's own (model, effort) by agent.
const kept = (name: string) => localStorage.getItem(`zero.${name}`) || null;
const keep = (name: string, value: string | null) => (value ? localStorage.setItem(`zero.${name}`, value) : localStorage.removeItem(`zero.${name}`));

// The first message as typed so far, shared by home's box and /new's: going to /new replaces one box with the other,
// and words typed meanwhile (into the box going) carry over.
let first = "";
const draft = { get: () => first, set: (text: string) => void (first = text) };
// New task's box with these words in it, the next time it opens (Later's Start a task from this).
export const startFrom = (text: string) => void (first = text);

// New task: a workspace, an agent and the first message; started, its page opens.
export function NewTask({ home }: { home?: boolean }) {
  const workspaces = useZero((s) => s.workspaces);
  const navigate = useNavigate();
  const [project, setProject] = useState(() => kept("project"));
  const projects = useZero((s) => s.projects);
  const [workspace, setWorkspace] = useState(() => localStorage.getItem("zero.workspace") ?? "");
  const [provider, setProvider] = useState<Provider>(() => kept("provider") ?? "claude");
  const [model, setModel] = useState(() => kept(`model.${provider}`));
  const [effort, setEffort] = useState(() => kept(`effort.${provider}`));
  const [permissions, setPermissions] = useState<Permissions>(() => (kept("permissions") === "unrestricted" ? "unrestricted" : "auto"));
  // An effort the model doesn't have goes unsent: the agent takes its own. The levels are the ones its pick shows.
  const levels = levelsOf(provider, useZero((s) => s.models[provider]) ?? [], model);
  const chosen = workspaces.find((w) => w.id === workspace) ?? workspaces[0];

  return (
    <div data-home={home || undefined} className="flex h-full flex-col">
      <PhoneBar title="New task" phoneOnly />
      <div className="flex flex-1 flex-col justify-end px-4 md:justify-center pb-[max(16px,env(safe-area-inset-bottom))] md:px-9">
        <div className="mx-auto flex w-full max-w-[760px] flex-col gap-5">
          <h1 className="flex items-center gap-3 px-1 text-3xl font-semibold tracking-[-0.02em] max-md:hidden">
            <Logo className="size-8" />
            Zero
          </h1>
          <NoAccount />
          <Composer
            label="First message"
            placeholder="Do anything"
            autoFocus
            draft={draft}
            upload={(file) => zero.upload(file)}
            onSend={async (text, images, previews) => {
              // A folder no longer listed is none: the task gets a new one in ~/Zero.
              const cwd = projects?.some((p) => p.path === project) ? project! : undefined;
              const as = { cwd, model: model ?? undefined, effort: levels.some((l) => l.id === effort) ? effort! : undefined, permissions };
              const id = await zero.startTask(text, chosen?.id ?? null, provider, as, images, previews);
              navigate({ to: "/t/$id", params: { id } });
            }}
          >
            <ProjectPick
              value={project}
              onChange={(path) => {
                setProject(path);
                keep("project", path);
              }}
            />
            {workspaces.length > 0 && (
              <Pick
                label="Workspace"
                value={chosen?.id ?? ""}
                options={workspaces.map((w) => [w.id, w.name])}
                onChange={(id) => {
                  setWorkspace(id);
                  localStorage.setItem("zero.workspace", id);
                }}
              />
            )}
            <ModelPick
              providers={providers}
              provider={provider}
              model={model}
              onChange={(p, m) => {
                setProvider(p);
                setModel(m);
                keep("provider", p);
                keep(`model.${p}`, m);
                if (p !== provider) setEffort(kept(`effort.${p}`));
              }}
            />
            <EffortPick
              provider={provider}
              model={model}
              effort={effort}
              onChange={(e) => {
                setEffort(e);
                keep(`effort.${provider}`, e);
              }}
            />
            <PermissionsPick
              provider={provider}
              value={permissions}
              onChange={(p) => {
                setPermissions(p);
                keep("permissions", p);
              }}
            />
          </Composer>
        </div>
      </div>
    </div>
  );
}

// A choice in the composer's row: a quiet label that opens Zero's selector.
function Pick({ label, value, options, onChange }: { label: string; value: string; options: [string, string][]; onChange: (v: string) => void }) {
  return (
    <Select items={Object.fromEntries(options)} value={value} onValueChange={picked(onChange)}>
      <SelectTrigger aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map(([v, name]) => (
          <SelectItem key={v} value={v}>
            {name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
