import { useNavigate, useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import { takesPicks } from "../lib/browsers";
import { givenBack } from "../lib/message";
import {
  type Permissions,
  providerName,
  startFolder,
  startOptions,
} from "../lib/models";
import { useBrowsersRead } from "../lib/on-browsers";
import { errorText, type Provider, useZero, zero } from "../lib/zero";
import { AccountCard } from "./account-card";
import { Composer } from "./composer";
import { ProjectPick } from "./folders";
import { Logo } from "./logo";
import { ModelSelector } from "./model-selector";
import { NoAccount } from "./no-account";
import { SavedForLater } from "./notice";
import { PhoneBar } from "./phone-bar";
import { PermissionsPick } from "./run-as";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon, type IconName } from "./ui/icon";
import { pill } from "./ui/look";
import {
  picked,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/select";

const providers: Provider[] = ["claude", "codex", "opencode"];

// A pick kept in this browser, for the next New task: the agent's own (model, effort) by agent.
const kept = (name: string) => localStorage.getItem(`zero.${name}`) || null;
const keep = (name: string, value: string | null) =>
  value
    ? localStorage.setItem(`zero.${name}`, value)
    : localStorage.removeItem(`zero.${name}`);

// The first message as typed so far, shared by home's box and /new's: going to /new replaces one box with the other,
// and words typed meanwhile (into the box going) carry over, with the files attached, by their paths.
let first = "";
let attached: string[] = [];
const draft = {
  get: () => first,
  set: (text: string) => {
    first = text;
  },
  images: () => attached,
  setImages: (paths: string[]) => {
    attached = paths;
  },
};
// New task's box with these words in it, the next time it opens (Later's Start a task from this).
// Before what is typed there already, never over it; the same words twice are put once.
export const startFrom = (text: string) => {
  first = first.includes(text) ? first : givenBack(text, first);
};

// The first message's files, uploaded to zerod's machine.
function upload(file: File) {
  return zero.upload(file);
}

// New task: a workspace, an agent and the first message; started, its page opens.
export function NewTask({ home }: { home?: boolean }) {
  const workspaces = useZero((s) => s.workspaces);
  const navigate = useNavigate();
  const router = useRouter();
  const [project, setProject] = useState(() => kept("project"));
  const projects = useZero((s) => s.projects);
  // The rail's workspace: picking another here shows that one, as the rail would.
  const workspace = useZero((s) => s.workspace);
  const [provider, setProvider] = useState<Provider>(
    () => kept("provider") ?? "claude"
  );
  const [model, setModel] = useState(() => kept(`model.${provider}`));
  const [effort, setEffort] = useState(() => kept(`effort.${provider}`));
  // The account each agent starts as, when it has more than one; none: its default.
  const [signins, setSignins] = useState(() =>
    Object.fromEntries(providers.map((p) => [p, kept(`signin.${p}`)]))
  );
  const signin = signins[provider];
  const [permissions, setPermissions] = useState<Permissions>(() =>
    kept("permissions") === "unrestricted" ? "unrestricted" : "auto"
  );
  const models = useZero((s) => s.models[provider]) ?? [];
  // Claude's advisor, kept as picked; it starts with it only when the model can have it (ZeroCore's startAdvisor).
  const [advisor, setAdvisor] = useState(() => kept("advisor") ?? "");
  const accounts = useZero((s) => s.accounts);
  const chosen = workspaces.find((w) => w.id === workspace) ?? workspaces[0];
  // Which browser its agent uses: zerod's list (read again when zerod says it changed, as Settings › Browsers does), offered once two or
  // more are connected and zerod takes a pick (its rows say `connected` since start has `browser`). Its value the
  // default (`used`) until another is picked; only another is sent.
  const [browsers, setBrowsers] = useState<
    { id: string; name: string; used: boolean; connected?: boolean }[]
  >([]);
  useBrowsersRead(() => {
    zero.call("browsers").then(
      (b) => setBrowsers(b as typeof browsers),
      () => undefined
    );
  });
  const connected = browsers.filter((b) => b.connected);
  const offered = takesPicks(browsers) && connected.length > 1;
  const usual = connected.find((b) => b.used)?.id ?? "";
  const [browser, setBrowser] = useState("");
  // With the default asleep, the first connected one: shown, and sent.
  const shownBrowser = connected.some((b) => b.id === browser)
    ? browser
    : usual || (connected[0]?.id ?? "");
  const pickedBrowser =
    offered && shownBrowser !== usual ? shownBrowser : undefined;
  // An agent none of whose accounts is signed in can't start a task: offered off, with why. Unknown until listed.
  const off = useCallback(
    (p: Provider) =>
      accounts && !accounts.signins.some((s) => s.cli === p && !s.pending)
        ? `No ${providerName[p] ?? p} account yet: add one in Agents`
        : null,
    [accounts]
  );
  const ready = providers.filter((p) => !off(p));
  // The agent kept from last time has none now: the first that has one.
  const instead = off(provider) ? ready[0] : undefined;
  useEffect(() => {
    if (!instead) {
      return;
    }
    setProvider(instead);
    setModel(kept(`model.${instead}`));
    setEffort(kept(`effort.${instead}`));
  }, [instead]);

  // Changed least, so on a phone they fold into one ⋯ (Folded) and the row fits, as the iPhone's two chips do.
  const workspacePick: Choice = {
    label: "Workspace",
    icon: "layers",
    value: chosen?.id ?? "",
    options: workspaces.map((w) => [w.id, w.name]),
    onChange: zero.showWorkspace,
  };
  const pickProject = useCallback((path: string | null) => {
    setProject(path);
    keep("project", path);
  }, []);
  const browserPick: Choice = {
    label: "Browser",
    icon: "globe",
    value: shownBrowser,
    options: connected.map((b): [string, string] => [b.id, b.name]),
    onChange: setBrowser,
  };
  const chosenId = chosen?.id ?? null;
  const send = useCallback(
    (text: string, images: string[], previews: string[]) => {
      // A folder no longer listed is none: the task gets a new one in ~/Zero.
      const cwd = startFolder(project, projects);
      // An account no longer listed is none: the agent's default.
      const account =
        signin &&
        accounts?.signins.some(
          (a) => a.id === signin && a.cli === provider && !a.pending
        )
          ? signin
          : undefined;
      const as = {
        cwd,
        ...startOptions(provider, models, model, effort, advisor),
        permissions,
        signin: account,
        browser: pickedBrowser,
      };
      // Its page at once; zerod's id if it made another (a clock far from zerod's). Refused, back here with
      // the words, and the Rail says why. Either only while its page still shows.
      const { id, started } = zero.startTask(
        text,
        chosenId,
        provider,
        as,
        images,
        previews
      );
      navigate({ to: "/t/$id", params: { id } });
      const shown = () => router.state.location.pathname === `/t/${id}`;
      started.then(
        (made) => {
          if (made !== id && shown()) {
            navigate({
              to: "/t/$id",
              params: { id: made },
              replace: true,
            });
          }
        },
        (e) => {
          zero.fail(`Zero couldn't start it: ${errorText(e)}`);
          // The words back in New task's box, wherever the user is now; its page only if the task's still shows.
          startFrom(text);
          if (shown()) {
            navigate({ to: "/new", replace: true });
          }
        }
      );
    },
    [
      project,
      projects,
      signin,
      accounts,
      provider,
      models,
      model,
      effort,
      advisor,
      permissions,
      pickedBrowser,
      chosenId,
      navigate,
      router,
    ]
  );
  const pickAdvisor = useCallback((a: string) => {
    setAdvisor(a);
    keep("advisor", a);
  }, []);
  const pickEffort = useCallback(
    (e: string) => {
      setEffort(e);
      keep(`effort.${provider}`, e);
    },
    [provider]
  );
  const pickModel = useCallback(
    (p: Provider, m: string | null, e?: string) => {
      setProvider(p);
      setModel(m);
      keep("provider", p);
      keep(`model.${p}`, m);
      const level = e ?? (p === provider ? effort : kept(`effort.${p}`));
      setEffort(level);
      if (e) {
        keep(`effort.${p}`, e);
      }
    },
    [provider, effort]
  );
  const pickPermissions = useCallback((p: Permissions) => {
    setPermissions(p);
    keep("permissions", p);
  }, []);

  return (
    <div
      className="relative flex h-full flex-col"
      data-home={home || undefined}
    >
      {/* On a phone the folder is in the bar, as the iPhone's folder pill: the composer's row keeps the rest. */}
      <PhoneBar
        actions={
          <ProjectPick
            className="max-w-1/2"
            onChange={pickProject}
            value={project}
          />
        }
        title="New task"
      />
      <div className="flex flex-1 flex-col justify-end px-4 pb-[max(16px,env(safe-area-inset-bottom))] md:justify-center md:px-9">
        <div className="mx-auto flex w-full max-w-[760px] flex-col gap-5">
          <h1 className="flex items-center gap-3 px-1 text-3xl font-semibold tracking-[-0.02em] max-md:hidden">
            <Logo className="size-8" />
            Zero
          </h1>
          {/* Out of the flow, so the composer stays where it is whether it shows or not: under it, or above it on a phone, where the composer sits low. */}
          <div className="relative">
            <div className="absolute inset-x-0 top-full z-10 mt-3 flex flex-col gap-3 max-md:top-auto max-md:bottom-full max-md:mt-0 max-md:mb-3">
              <NoAccount />
              <AccountCard />
            </div>
            <Composer
              autoFocus
              draft={draft}
              label="First message"
              onSend={send}
              placeholder="Do anything"
              upload={upload}
            >
              <ProjectPick
                className="max-md:hidden"
                onChange={pickProject}
                value={project}
              />
              {workspaces.length > 0 && <Pick {...workspacePick} />}
              <ModelSelector
                account={{
                  signin,
                  others: (p) => signins[p] ?? null,
                  onChange: (id, p) => {
                    setSignins((all) => ({ ...all, [p]: id }));
                    keep(`signin.${p}`, id);
                  },
                }}
                advisor={advisor}
                effort={effort}
                model={model}
                off={off}
                onAdvisor={pickAdvisor}
                onEffort={pickEffort}
                onModel={pickModel}
                provider={provider}
                providers={providers}
              />
              <PermissionsPick
                onChange={pickPermissions}
                provider={provider}
                value={permissions}
              />
              {/* Last: it comes once zerod's list is read, and moves nothing then. */}
              {offered ? <Pick {...browserPick} /> : null}
              <Folded
                picks={[
                  ...(workspaces.length > 0 ? [workspacePick] : []),
                  ...(offered ? [browserPick] : []),
                ]}
              />
            </Composer>
          </div>
        </div>
      </div>
      {home ? (
        <SavedForLater className="absolute bottom-6 left-1/2 -translate-x-1/2 max-md:hidden" />
      ) : null}
    </div>
  );
}

interface Choice {
  icon: IconName;
  label: string;
  onChange: (v: string) => void;
  options: [string, string][];
  value: string;
}

// A choice in the composer's row: a quiet label that opens Zero's selector. On a phone, it's in Folded's ⋯.
function Pick({ label, value, options, onChange }: Choice) {
  return (
    <Select
      items={Object.fromEntries(options)}
      onValueChange={picked(onChange)}
      value={value}
    >
      <SelectTrigger aria-label={label} className="max-md:hidden">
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

// On a phone, the row's least changed choices in one ⋯: each a row with its value, opening its options.
function Folded({ picks }: { picks: Choice[] }) {
  if (!picks.length) {
    return null;
  }
  const options = (p: Choice) =>
    p.options.map(([v, name]) => (
      <FoldedOption
        chosen={v === p.value}
        key={v}
        name={name}
        onChange={p.onChange}
        value={v}
      />
    ));
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={picks.map((p) => p.label).join(" and ")}
        className={`${pill} min-w-11 justify-center md:hidden`}
      >
        <Icon
          className="size-4"
          name={picks.length === 1 ? picks[0].icon : "dots"}
        />
      </DropdownMenuTrigger>
      {/* A narrow window leaves it only so much room: a long name is cut. */}
      <DropdownMenuContent
        align="start"
        className="max-w-(--available-width)"
        side="top"
      >
        {picks.length === 1 ? (
          // One alone opens on its options, under its name: no row to tap through.
          <DropdownMenuGroup>
            <DropdownMenuLabel>{picks[0].label}</DropdownMenuLabel>
            {options(picks[0])}
          </DropdownMenuGroup>
        ) : (
          picks.map((p) => (
            <DropdownMenuSub key={p.label}>
              <DropdownMenuSubTrigger>
                <Icon name={p.icon} />
                {p.label}
                <span className="text-menu-icon ml-auto min-w-0 truncate pl-3">
                  {p.options.find(([v]) => v === p.value)?.[1]}
                </span>
              </DropdownMenuSubTrigger>
              <DropdownMenuContent
                align="start"
                className="max-w-(--available-width)"
                side="right"
                sideOffset={4}
              >
                {options(p)}
              </DropdownMenuContent>
            </DropdownMenuSub>
          ))
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function FoldedOption({
  value,
  name,
  chosen,
  onChange,
}: {
  value: string;
  name: string;
  chosen: boolean;
  onChange: (v: string) => void;
}) {
  const pick = useCallback(() => onChange(value), [onChange, value]);
  return (
    <DropdownMenuItem onClick={pick}>
      <span className="min-w-0 truncate">{name}</span>
      {chosen ? <Icon className="ml-auto shrink-0" name="check" /> : null}
    </DropdownMenuItem>
  );
}
