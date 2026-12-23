import { useNavigate, useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { haptic } from "../lib/app-shell";
import { takesPicks } from "../lib/browsers";
import { givenBack } from "../lib/message";
import {
  type Permissions,
  providerName,
  startFolder,
  startOptions,
} from "../lib/models";
import {
  keptMachine,
  startMachines,
  useLeads,
  useSpaces,
} from "../lib/network";
import { useBrowsersRead } from "../lib/on-browsers";
import { taskIn } from "../lib/task-path";
import { taskTo } from "../lib/task-url";
import {
  errorText,
  type Provider,
  type UploadWatch,
  useZero,
  zero,
} from "../lib/zero";
import { AccountCard } from "./account-card";
import { Composer } from "./composer";
import { ProjectPick } from "./folders";
import { Logo } from "./logo";
import { ModelSelector } from "./model-selector";
import { NoAccount } from "./no-account";
import { SavedForLater } from "./notice";
import { PhoneBar } from "./phone-bar";
import { PermissionsPick } from "./run-as";
import { useTheirProjects } from "./their-projects";
import { Icon, type IconName } from "./ui/icon";
import { chip } from "./ui/look";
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

// New task: a workspace, an agent and the first message; started, its page opens.
export function NewTask({ home }: { home?: boolean }) {
  // The rail's: one only other machines have starts on another machine in its workspace of that name (useMachine).
  const workspaces = useSpaces();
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
  // No sandbox on Zero's machine (hello's sandbox "none"): tasks start at Full access, the one mode zerod takes there.
  const bare = useZero((z) => z.sandbox === "none");
  const models = useZero((s) => s.models[provider]) ?? [];
  // Claude's advisor, kept as picked; it starts with it only when the model can have it (ZeroCore's startAdvisor).
  const [advisor, setAdvisor] = useState(() => kept("advisor") ?? "");
  const accounts = useZero((s) => s.accounts);
  const chosen = workspaces.find((w) => w.id === workspace) ?? workspaces[0];
  const {
    on,
    pick: machinePick,
    picks,
    theirFolders,
    there,
  } = useMachine(chosen?.name);
  // No sandbox on Zero's machine: Full access is the one mode it starts (zerod refuses the others).
  const full = bare && !on;
  // Which browser its agent uses: zerod's list (read again when zerod says it changed, as Settings › Browsers does), offered once two or
  // more are connected and zerod takes a pick (its rows say `connected` since start has `browser`). Its value the
  // default (`used`) until another is picked; only another is sent. `macs`: linked machines' browsers too, each as
  // `id@short` (an older zerod ignores it).
  const [browsers, setBrowsers] = useState<
    { id: string; name: string; used: boolean; connected?: boolean }[]
  >([]);
  useBrowsersRead(() => {
    zero.call("browsers", { macs: true }).then(
      (b) => setBrowsers(b as typeof browsers),
      () => undefined
    );
  });
  const connected = browsers.filter((b) => b.connected);
  const offered = !on && takesPicks(browsers) && connected.length > 1;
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

  // Where it starts, in the tray over the box.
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
  // The first message's files go up to the machine it runs on.
  const upload = useCallback(
    (file: File, sending?: UploadWatch) => zero.upload(file, on, sending),
    [on]
  );
  const browserPick: Choice = {
    label: "Browser",
    icon: "globe",
    value: shownBrowser,
    options: connected.map((b): [string, string] => [b.id, b.name]),
    onChange: setBrowser,
  };
  // Only other machines have it: on this machine, zerod's own default.
  const chosenId = chosen && !chosen.id.startsWith("@") ? chosen.id : null;
  const send = useCallback(
    (text: string, images: string[], previews: string[]) => {
      // A folder no longer listed is none: the task gets a new one in ~/Zero.
      const place = there ?? {
        cwd: startFolder(project, projects),
        workspace: chosenId,
      };
      // An account no longer listed is none: the agent's default.
      const account =
        !there &&
        signin &&
        accounts?.signins.some(
          (a) => a.id === signin && a.cli === provider && !a.pending
        )
          ? signin
          : undefined;
      const as = {
        cwd: place.cwd,
        ...startOptions(provider, models, model, effort, advisor),
        permissions: full ? "full" : permissions,
        signin: account || undefined,
        browser: pickedBrowser,
        device: there?.device,
      };
      // Its page at once; zerod's id if it made another (a clock far from zerod's). Refused, back here with
      // the words, and the Rail says why. Either only while its page still shows.
      const { id, started } = zero.startTask(
        text,
        place.workspace,
        provider,
        as,
        images,
        previews
      );
      haptic("medium");
      navigate(taskTo(id));
      const shown = () => taskIn(router.state.location.pathname) === id;
      started.then(
        (made) => {
          if (made !== id && shown()) {
            navigate({ ...taskTo(made), replace: true });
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
      there,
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
      full,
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
      <PhoneBar title="New task" />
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
              // The project, workspace and machine it starts on; at the band's end the browser its agent uses, once there's a
              // choice (it comes with zerod's list and moves nothing then).
              band={
                <>
                  <ProjectPick
                    className={chip}
                    onChange={pickProject}
                    value={project}
                    {...theirFolders}
                  />
                  {workspaces.length > 0 && <Pick {...workspacePick} />}
                  {/* Once another machine is linked; last of the left ones, so it moves none as the list comes. */}
                  {machinePick ? <Pick {...machinePick} /> : null}
                  {offered ? <Pick {...browserPick} end /> : null}
                </>
              }
              draft={draft}
              end={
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
              }
              // Another machine's files are kept there: one attached before the user picks another machine is left behind.
              key={picks}
              label="First message"
              onSend={send}
              placeholder="Do anything"
              takes="new"
              upload={upload}
            >
              <PermissionsPick
                onChange={pickPermissions}
                provider={provider}
                value={full ? "full" : permissions}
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

// The machine a new task runs on: this one, or another linked machine by its key (start's `device`), kept as picked
// and used while that machine is listed and on. Its folders, workspaces and browsers are its own: what is picked for
// this machine (a project, an account, a browser) isn't sent there. `workspace`: the name of the one picked here.
function useMachine(workspace: string | undefined) {
  const devices = useZero((s) => s.devices);
  const live = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (live && !zero.state.devices) {
      zero.loadDevices().catch(() => undefined);
    }
  }, [live]);
  const { others } = useLeads();
  const machineList = useMemo(
    () => startMachines(devices, others),
    [devices, others]
  );
  const [machine, setMachine] = useState(() => kept("machine"));
  const on = keptMachine(machine, machineList);
  const target = machineList.find((m) => m.key === on);
  const theirProjects = useTheirProjects(on);
  // The project picked for that machine, kept by it.
  const [, keptAnother] = useState(0);
  const theirProject = on ? kept(`project.${on}`) : null;
  useEffect(() => {
    if (on) {
      zero.machineSpaces(on);
    }
  }, [on]);
  const theirSpaces = useZero((s) => (on ? s.macSpaces?.[on] : undefined));
  // Its workspace there by the name of the one picked here (as its tasks are listed back: homeOf), else its own default.
  const theirSpace = theirSpaces?.find(
    (w) => w.name.toLowerCase() === workspace?.toLowerCase()
  )?.id;
  // The machine this page reaches: by its name; through the relay (the page on another computer) never "This machine".
  const here = useZero(
    (s) => s.machine ?? (s.relayed ? "Zero's machine" : "This machine")
  );
  const [picks, setPicks] = useState(0);
  const pickMachine = useCallback((key: string) => {
    const other = key === HERE ? null : key;
    setMachine(other);
    keep("machine", other);
    attached = [];
    setPicks((n) => n + 1);
  }, []);
  const pick: Choice | null =
    machineList.length > 0
      ? {
          label: "Machine",
          icon: "monitor",
          value: on ?? HERE,
          options: [
            [HERE, here],
            ...machineList.map((m): [string, string] => [m.key, m.name]),
          ],
          off: Object.fromEntries(
            machineList.flatMap((m) => (m.off ? [[m.key, m.off]] : []))
          ),
          onChange: pickMachine,
        }
      : null;
  const pickTheirProject = useCallback(
    (path: string | null) => {
      if (on) {
        keep(`project.${on}`, path);
        keptAnother((n) => n + 1);
      }
    },
    [on]
  );
  // Where it starts there: never one of this machine's paths, only a folder that machine listed.
  const there = on
    ? {
        device: on,
        cwd:
          (theirProjects && startFolder(theirProject, theirProjects)) ||
          undefined,
        workspace: theirSpace ?? null,
      }
    : null;
  // The project chip's, there: that machine's folders and the one picked for it.
  const theirFolders = target && {
    machine: { ...target, projects: theirProjects },
    value: theirProject,
    onChange: pickTheirProject,
  };
  return { on, pick, picks, theirFolders, there };
}

// The Machine pick's value for this machine: no machine's key.
const HERE = "here";

interface Choice {
  icon: IconName;
  label: string;
  // Options listed but not picked now, each with why (shown on hover).
  off?: Record<string, string>;
  onChange: (v: string) => void;
  options: [string, string][];
  value: string;
}

// A choice in the composer's tray: a quiet chip that opens Zero's selector; `end` puts it at the band's right, its
// value hidden on a phone.
function Pick({
  label,
  icon,
  value,
  options,
  onChange,
  off,
  end,
}: Choice & { end?: boolean }) {
  return (
    <Select
      items={Object.fromEntries(options)}
      onValueChange={picked(onChange)}
      value={value}
    >
      <SelectTrigger
        aria-label={label}
        className={end ? `${chip} ml-auto` : chip}
      >
        <Icon name={icon} />
        {/* The browser's long name: on a phone its globe alone, so the band fits. */}
        <SelectValue className={end ? "max-md:sr-only" : undefined} />
      </SelectTrigger>
      <SelectContent>
        {options.map(([v, name]) => (
          <SelectItem disabled={!!off?.[v]} key={v} title={off?.[v]} value={v}>
            {name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
