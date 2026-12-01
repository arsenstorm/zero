import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import type { Permissions } from "../lib/models";
import { type Provider, useZero, zero } from "../lib/zero";
import { Composer } from "./Composer";
import { EffortPick, ModelPick, PermissionsPick } from "./RunAs";
import { Logo } from "./Logo";
import { PhoneBar } from "./PhoneBar";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./ui/select";

const providers: Provider[] = ["claude", "codex", "opencode"];

// A pick kept in this browser, for the next New task: the agent's own (model, effort) by agent.
const kept = (name: string) => localStorage.getItem(`zero.${name}`) || null;
const keep = (name: string, value: string | null) => (value ? localStorage.setItem(`zero.${name}`, value) : localStorage.removeItem(`zero.${name}`));

// The first message as typed so far, shared by home's box and /new's: going to /new replaces one box with the other,
// and words typed meanwhile (into the box going) carry over.
let first = "";
const draft = { get: () => first, set: (text: string) => void (first = text) };

// New task: a workspace, an agent and the first message; started, its page opens.
export function NewTask({ home }: { home?: boolean }) {
  const workspaces = useZero((s) => s.workspaces);
  const navigate = useNavigate();
  const [workspace, setWorkspace] = useState(() => localStorage.getItem("zero.workspace") ?? "");
  const [provider, setProvider] = useState<Provider>(() => kept("provider") ?? "claude");
  const [model, setModel] = useState(() => kept(`model.${provider}`));
  const [effort, setEffort] = useState(() => kept(`effort.${provider}`));
  const [permissions, setPermissions] = useState<Permissions>(() => (kept("permissions") === "unrestricted" ? "unrestricted" : "auto"));
  // An effort the model doesn't have goes unsent: the agent takes its own.
  const levels = useZero((s) => s.models[provider]);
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
          <Composer
            label="First message"
            placeholder="Do anything"
            autoFocus
            draft={draft}
            upload={(file) => zero.upload(file)}
            onSend={async (text, images, previews) => {
              const row = levels?.find((m) => m.id === model) ?? (model ? undefined : levels?.[0]);
              const as = { model: model ?? undefined, effort: row?.levels.some((l) => l.id === effort) ? effort! : undefined, permissions };
              const id = await zero.startTask(text, chosen?.id ?? null, provider, as, images, previews);
              navigate({ to: "/t/$id", params: { id } });
            }}
          >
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
    <Select items={Object.fromEntries(options)} value={value} onValueChange={(v) => v !== null && onChange(v)}>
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
