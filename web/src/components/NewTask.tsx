import { useNavigate } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { type ReactNode, useState } from "react";
import { type Provider, useZero, zero } from "../lib/zero";
import { Composer } from "./Composer";
import { Logo } from "./Logo";
import { PhoneBar } from "./PhoneBar";

const providers: [Provider, string][] = [
  ["claude", "Claude Code"],
  ["codex", "Codex"],
  ["opencode", "OpenCode"],
];

// The first message as typed so far, shared by home's box and /new's: going to /new replaces one box with the other,
// and words typed meanwhile (into the box going) carry over.
let first = "";
const draft = { get: () => first, set: (text: string) => void (first = text) };

// New task: a workspace, an agent and the first message; started, its page opens.
export function NewTask({ home }: { home?: boolean }) {
  const workspaces = useZero((s) => s.workspaces);
  const navigate = useNavigate();
  const [workspace, setWorkspace] = useState(() => localStorage.getItem("zero.workspace") ?? "");
  const [provider, setProvider] = useState<Provider>(() => localStorage.getItem("zero.provider") ?? "claude");
  const chosen = workspaces.find((w) => w.id === workspace) ?? workspaces[0];

  return (
    <div data-home={home || undefined} className="flex h-full flex-col">
      <PhoneBar title="New task" phoneOnly />
      <div className="flex flex-1 flex-col justify-end px-4 md:justify-center pb-[max(16px,env(safe-area-inset-bottom))] md:px-10">
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-5">
          <h1 className="flex items-center gap-3 px-1 text-3xl font-semibold tracking-[-0.02em] max-md:hidden">
            <Logo className="size-8" />
            Zero
          </h1>
          <Composer
            label="First message"
            placeholder="Do anything"
            autoFocus
            draft={draft}
            onSend={async (text) => {
              const id = await zero.startTask(text, chosen?.id ?? null, provider);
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
            <Pick
              label="Agent"
              value={provider}
              options={providers}
              onChange={(p) => {
                setProvider(p);
                localStorage.setItem("zero.provider", p);
              }}
            />
          </Composer>
        </div>
      </div>
    </div>
  );
}

// A choice in the composer's row: the platform's own menu under a quiet label, so it works with any input.
function Pick({ label, value, options, onChange }: { label: string; value: string; options: [string, string][]; onChange: (v: string) => void }): ReactNode {
  return (
    <label className="relative flex h-11 items-center gap-1 rounded-full px-3 md:h-9 text-sm text-muted transition-colors duration-150 focus-within:outline-2 focus-within:outline-[var(--focus)] hover:bg-hover hover:text-ink">
      <span className="sr-only">{label}</span>
      <span className="truncate">{options.find(([v]) => v === value)?.[1]}</span>
      <ChevronDown aria-hidden className="size-3.5 shrink-0" />
      <select value={value} onChange={(e) => onChange(e.target.value)} className="absolute inset-0 cursor-pointer appearance-none opacity-0">
        {options.map(([v, name]) => (
          <option key={v} value={v}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}
