import { Link, useRouter, useRouterState } from "@tanstack/react-router";
import { type ComponentProps, type FormEvent, type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";
import {
  archiveChoices,
  archiveOf,
  compactSizes,
  duration,
  type Integrations,
  type SettingsChange,
  slackAppUrl,
  type Stuck,
  stuckOf,
  stuckWhen,
  takeBackChoices,
  takeBackOf,
  takeBackTitle,
  tokens,
  ttlChoices,
  ttlOf,
  type ZeroSettings,
} from "../lib/settings";
import { allow, type Permission, turn, usePermission } from "../lib/notify";
import { type Project, type Workspace, useZero, zero } from "../lib/zero";
import linearMark from "../assets/linear.png";
import { GitSection } from "./GitSettings";

import { PhoneBar } from "./PhoneBar";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { RowMenu } from "./ui/context-menu";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { Icon, type IconName } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";
import { picked, Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./ui/select";
import { Sidebar, SidebarGroup, SidebarGroupLabel, SidebarHeader, SidebarMenu, SidebarMenuButton, SidebarMenuItem } from "./ui/sidebar";
import { WorkspaceGlyph, WorkspaceMark, workspaceColors, workspaceIcons } from "./WorkspaceMark";
import { accountPage, useAccountServed } from "./ZeroAccount";
import { button, danger, dangerSoft, field, ghost, more, primary } from "./ui/look";
import { session } from "../lib/account";
import { pageTitles, search, setting, type SettingId, slug } from "../lib/settingsIndex";

// Settings, as the Mac's pages have them, for what zero-beta lets a paired browser read and set: zerod's own settings,
// its devices, its MCP servers, its workspaces and its connections. The Mac's own (the bar, the hot key, notifications)
// aren't zerod's.

// Settings' pages in three groups: Zero's own, the machines it reaches, what it connects to. The agents' accounts and
// defaults are the Agents page's (/agents).
const page = (to: keyof typeof pageTitles, icon: IconName | null) => ({ to, title: pageTitles[to], icon });
export const groups = [
  { title: "Zero", pages: [page("/settings/general", "gear"), page("/settings/workspaces", "suitcase"), page("/settings/inbox", "inbox"), page("/settings/shortcuts", "keyboard")] },
  { title: "Machines", pages: [page("/settings/devices", "mobile"), page("/settings/browsers", "globe")] },
  { title: "Connections", pages: [page("/settings/mcp", "plug"), page("/settings/github", "github"), page("/settings/linear", null), page("/settings/slack", "slack")] },
];
export const firstPage = groups[0].pages[0].to;

// Linear isn't in Nucleo: its mark, cut from the Mac's tile (as IntegrationsView does), drawn in the text's colour.
function LinearMark() {
  return <span aria-hidden className="size-4 shrink-0 bg-current [mask-size:contain] [mask-repeat:no-repeat] [mask-position:center]" style={{ maskImage: `url(${linearMark})` }} />;
}

// A page's icon, the same in the sidebar and the phone's list: the services' marks filled, as theirs are.
function PageIcon({ icon }: { icon: IconName | null }) {
  return icon ? <Icon name={icon} fill={icon === "github" || icon === "slack" ? "glyph" : "outline"} className="size-4 shrink-0" /> : <LinearMark />;
}

// The Zero account, where this page has an account server: its e-mail, or that no one is signed in. Null without a
// server and until one is known (most pages have none: nothing shows, then goes).
function useAccountLine() {
  const served = useAccountServed();
  const [line, setLine] = useState<string>();
  useEffect(() => {
    if (served) session().then((s) => setLine(s?.user.email ?? "Not signed in"), () => setLine("Zero account"));
  }, [served]);
  return served ? (line ?? accountPage.title) : null;
}

// The search's field, the sidebar's and the phone list's, as the pads' sidebar has it: Esc or × clears it.
function SearchField({ query, setQuery }: { query: string; setQuery: (query: string) => void }) {
  return (
    <label className="flex h-11 min-w-0 flex-1 items-center gap-2 rounded-lg bg-well px-2.5 text-muted md:h-[30px]">
      <Icon name="magnifier" className="size-[13px] shrink-0" />
      <input
        data-1p-ignore
        type="search"
        aria-label="Search settings"
        placeholder="Search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && setQuery("")}
        autoComplete="off"
        spellCheck={false}
        className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-muted md:text-[13px] [&::-webkit-search-cancel-button]:hidden"
      />
      {query && (
        <button type="button" aria-label="Clear" title="Clear" onClick={() => setQuery("")} className="flex size-5 items-center justify-center rounded text-muted transition-colors duration-150 hover:text-ink">
          <Icon name="xmark" className="size-3" />
        </button>
      )}
    </label>
  );
}

// Settings' own sidebar (as the Inbox has its own): the search, the account, then the groups; while a search is typed,
// what it finds in their place, by page.
export function SettingsSidebar() {
  const path = useRouterState({ select: (s) => s.location.pathname });
  const hash = useRouterState({ select: (s) => s.location.hash });
  const account = useAccountLine();
  const [query, setQuery] = useState("");
  const found = search(query);
  const item = (to: string, title: string, icon: IconName | null) => (
    <SidebarMenuItem key={to}>
      <SidebarMenuButton tooltip={title} isActive={path === to} render={<Link to={to} />}>
        <PageIcon icon={icon} />
        {title}
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
  return (
    <Sidebar collapsible="icon" render={<nav aria-label="Settings" />} className="w-full shrink-0 overflow-hidden border-r border-stroke bg-sidebar max-md:hidden">
      <SidebarHeader>
        <h1 className="truncate text-[15px] font-semibold">Settings</h1>
      </SidebarHeader>
      <div className="flex px-3 pb-2 icons:hidden">
        <SearchField query={query} setQuery={setQuery} />
      </div>
      {query.trim() ? (
        found.length ? (
          found.map(({ page, entries }) => (
            <SidebarGroup key={page}>
              <SidebarGroupLabel>{pageTitles[page]}</SidebarGroupLabel>
              <SidebarMenu>
                {entries.map((e) => (
                  <SidebarMenuItem key={e.id}>
                    <SidebarMenuButton isActive={path === e.page && hash === slug(e.title)} render={<Link to={e.page} hash={slug(e.title)} />}>
                      <span className="truncate">{e.title}</span>
                    </SidebarMenuButton>
                  </SidebarMenuItem>
                ))}
              </SidebarMenu>
            </SidebarGroup>
          ))
        ) : (
          <p className="px-4 py-2 text-[13px] text-muted">Nothing found</p>
        )
      ) : (
        <>
          {account !== null && (
            <SidebarGroup>
              <SidebarMenu>{item(accountPage.to, account, "circle-user")}</SidebarMenu>
            </SidebarGroup>
          )}
          {groups.map((g) => (
            <SidebarGroup key={g.title} className="mt-3 first:mt-0">
              <SidebarGroupLabel>{g.title}</SidebarGroupLabel>
              <SidebarMenu>{g.pages.map((p) => item(p.to, p.title, p.icon))}</SidebarMenu>
            </SidebarGroup>
          ))}
        </>
      )}
    </Sidebar>
  );
}

// On a phone, Settings is this list (its sidebar's place).
export function SettingsList() {
  const account = useAccountLine();
  const [query, setQuery] = useState("");
  const found = search(query);
  const link = (key: string, to: string, title: string, icon?: IconName | null, hash?: string) => (
    <li key={key}>
      <Link to={to} hash={hash} className="flex h-12 items-center gap-3 text-[15px] font-medium">
        {icon !== undefined && <PageIcon icon={icon} />}
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <Icon name="chevron-right" className="size-4 text-muted" />
      </Link>
    </li>
  );
  return (
    <Frame title="Settings" back={{ to: "/", label: "Tasks" }}>
      <div className="flex">
        <SearchField query={query} setQuery={setQuery} />
      </div>
      {query.trim() ? (
        found.length ? (
          found.map(({ page, entries }) => (
            <Section key={page} title={pageTitles[page]}>
              {entries.map((e) => link(e.id, e.page, e.title, undefined, slug(e.title)))}
            </Section>
          ))
        ) : (
          <p className="text-[15px] text-muted">Nothing found</p>
        )
      ) : (
        <>
          {account !== null && <ul className={rows}>{link(accountPage.to, accountPage.to, account, "circle-user")}</ul>}
          {groups.map((g) => (
            <Section key={g.title} title={g.title}>
              {g.pages.map((p) => link(p.to, p.to, p.title, p.icon))}
            </Section>
          ))}
        </>
      )}
    </Frame>
  );
}

// A page: its title (on a phone, back to Settings' list), and an error said once at its top.
export function Frame({ title, error, back, children }: { title: string; error?: string | null; back?: { to: string; label: string }; children: ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title={title} back={back ?? { to: "/settings", label: "Settings" }} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[832px] flex-col gap-8 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">{title}</h1>
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          {children}
        </div>
      </div>
    </div>
  );
}

// A section's rows: flat, a hairline above each, the text on the column's edge (whatever inset a row gives itself).
export const rows = "divide-y divide-stroke border-t border-stroke [&>li]:px-0";
// A section's heading: small and muted, so the rows lead.
export const heading = "flex min-h-8 items-center justify-between gap-3";
export const headingText = "text-[13px] font-medium text-muted";

// Whether the page's address points at this anchor (a search result opened): lit for a moment, scrolled to. Rows
// render outside a router too (a test's string), where nothing is lit.
function useLit(anchor: string | undefined) {
  const router = useRouter({ warn: false });
  const hash = useSyncExternalStore(
    (changed) => router?.subscribe("onResolved", changed) ?? (() => {}),
    () => router?.state.location.hash ?? "",
    () => "",
  );
  const lit = !!anchor && hash === anchor;
  useEffect(() => {
    if (lit) document.getElementById(anchor!)?.scrollIntoView({ block: "center" });
  }, [lit, anchor]);
  return lit;
}

export function Section({ title, accessory, children }: { title: string; accessory?: ReactNode; children: ReactNode }) {
  const anchor = slug(title);
  const lit = useLit(anchor);
  return (
    <section id={anchor} aria-label={title} className="flex scroll-mt-6 flex-col gap-1">
      <div className={`${heading} ${lit ? "lit" : ""}`}>
        <h2 className={headingText}>{title}</h2>
        {accessory}
      </div>
      <ul aria-label={title} className={rows}>
        {children}
      </ul>
    </section>
  );
}

// A setting's row: its name and line (the index's, given its `setting`), its control at the end. Its anchor is its
// name's. The rest (a row menu's handlers) on its li.
export function Row({ setting: id, title, detail, children, ...rest }: { setting?: SettingId; title?: ReactNode; detail?: ReactNode; children?: ReactNode } & Omit<ComponentProps<"li">, "title">) {
  const named = id ? setting(id) : undefined;
  const name = title ?? named?.title;
  const line = detail ?? named?.detail;
  const anchor = typeof name === "string" ? slug(name) : undefined;
  const lit = useLit(anchor);
  return (
    <li {...rest} id={anchor} className={`flex min-h-[60px] scroll-mt-6 flex-wrap items-center gap-x-3 py-2 md:min-h-[52px] ${lit ? "lit" : ""}`}>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[15px] font-medium md:text-sm">{name}</span>
        {line && <span className="text-[13px] leading-4 text-pretty text-muted md:text-xs">{line}</span>}
      </div>
      {children}
    </li>
  );
}

// The page's destructive action: its last row, apart from the rest, a red-tinted button.
export function DangerRow({ title, detail, action, onClick, disabled }: { title: string; detail?: string; action: string; onClick: () => void; disabled?: boolean }) {
  return (
    <ul className={`${rows} mt-4`}>
      <Row title={title} detail={detail}>
        <button type="button" disabled={disabled} onClick={onClick} className={dangerSoft}>
          {action}
        </button>
      </Row>
    </ul>
  );
}

// A name edited in its row: Return or leaving the field saves it (when changed), Esc puts it back. Focused a frame
// late: a menu's Rename hands focus back to its ⋯ as it closes.
export function InlineName({ value, label, save, done, max = 64 }: { value: string; label: string; save: (name: string) => void; done: () => void; max?: number }) {
  const [name, setName] = useState(value);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const frame = requestAnimationFrame(() => input.current?.select());
    return () => cancelAnimationFrame(frame);
  }, []);
  // Once: Return ends it, and the field's blur as it goes would end it again.
  const ended = useRef(false);
  const finish = (keep: boolean) => {
    if (ended.current) return;
    ended.current = true;
    if (keep && name.trim() && name.trim() !== value) save(name.trim());
    done();
  };
  return (
    <input
      data-1p-ignore
      aria-label={label}
      value={name}
      maxLength={max}
      onChange={(e) => setName(e.target.value)}
      onBlur={() => finish(true)}
      onKeyDown={(e) => {
        if (e.key === "Enter") finish(true);
        else if (e.key === "Escape") (e.preventDefault(), finish(false));
      }}
      ref={input}
      autoComplete="off"
      className={`${field} h-8! min-w-0 px-2! md:h-7!`}
    />
  );
}

export function Switch({ on, label, onChange, disabled, title }: { on: boolean; label: string; onChange: (on: boolean) => void; disabled?: boolean; title?: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      title={title}
      disabled={disabled}
      onClick={() => onChange(!on)}
      className="relative h-6 w-10 shrink-0 rounded-full bg-well transition-colors duration-150 disabled:opacity-40 aria-checked:bg-knob"
    >
      <span className={`absolute top-0.5 left-0.5 size-5 rounded-full bg-page shadow-float transition-transform duration-150 ${on ? "translate-x-4" : ""}`} />
    </button>
  );
}

// One of a few values, its title shown.
export function Choice<T extends string | number>({ label, value, choices, onChange }: { label: string; value: T; choices: [string, T][]; onChange: (value: T) => void }) {
  const items = Object.fromEntries(choices.map(([title, v]) => [String(v), title]));
  return (
    <Select items={items} value={String(value)} onValueChange={picked((v) => onChange(choices.find(([, c]) => String(c) === v)![1]))}>
      <SelectTrigger aria-label={label} className="shrink-0">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {choices.map(([title, v]) => (
          <SelectItem key={String(v)} value={String(v)}>
            {title}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

// A text setting, saved when Return is pressed or the field is left, and only when it changed.
export function TextSetting({ label, kept, placeholder, save }: { label: string; kept: string; placeholder?: string; save: (text: string) => void }) {
  const [text, setText] = useState(kept);
  useEffect(() => setText(kept), [kept]);
  const done = () => text.trim() !== kept && save(text.trim());
  return (
    <input data-1p-ignore
      aria-label={label}
      value={text}
      placeholder={placeholder}
      onChange={(e) => setText(e.target.value)}
      onBlur={done}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      autoComplete="off"
      spellCheck={false}
      className={`${field} w-36! shrink-0 font-mono md:w-64!`}
    />
  );
}

// zerod's settings, read as a page opens, and a change sent: what it says when it can't is the page's error.
export function useSettings() {
  const status = useZero((s) => s.status);
  const settings = useZero((s) => s.settings);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (status === "ready") zero.loadSettings().catch((e: Error) => setError(`Zero couldn't read the settings: ${e.message}`));
  }, [status]);
  const change = (given: SettingsChange) =>
    zero.configure(given).then(
      () => setError(null),
      (e: Error) => setError(`Zero couldn't save it: ${e.message}`),
    );
  return { settings, error, change };
}

// Until zerod answers, Skullet draws a page's own rows in their shape: unset settings read as zerod's defaults, and a
// connection as one made.
const connectionsSample: Integrations = { github: "someone", linear: "A workspace", slack: [{ team: { id: "T", name: "A workspace", domain: "a-workspace" } }] };

// Settings › Inbox: how long an answer can be taken back, and when an ask with no expiry of its own expires.
export function InboxSettings() {
  const { settings, error, change } = useSettings();
  return (
    <Frame title="Inbox" error={error}>
      <NotificationsSection />
      <Skeleton data={settings} sample={{}} label="Loading the settings">
      {(settings) => (
        <Section title="Answers">
          <Row setting="undoAnswer">
            <Choice
              label="Undo an answer"
              value={takeBackOf(settings)}
              choices={takeBackChoices(takeBackOf(settings)).map((s) => [takeBackTitle(s), s])}
              onChange={(takeBack) => change({ takeBack })}
            />
          </Row>
          <Row setting="askExpiry">
            <Choice
              label="Unanswered asks expire after"
              value={ttlOf(settings)}
              choices={ttlChoices(ttlOf(settings)).map((m) => [duration(m), m])}
              onChange={(minutes) => change({ ttl: minutes * 60 })}
            />
          </Row>
        </Section>
      )}
      </Skeleton>
    </Frame>
  );
}

// The browser's notifications, this browser's own: asked for here, on a click, never at load (lib/notify.ts). One switch
// in every state, so the row keeps its shape: off until asked, turning it on asks the browser; off and disabled when
// the browser blocks them or has none.
function NotificationsSection() {
  const permission = usePermission();
  const [asking, setAsking] = useState(false);
  const detail: Record<Permission, string> = {
    on: "When a task needs you, finishes or gets stuck, while you're away from this page.",
    off: "Turned off in this browser.",
    ask: "When a task needs you, finishes or gets stuck, while you're away from this page. The browser asks you first.",
    blocked: "The browser blocks them for this page: allow them in its site settings, left of the address.",
    unsupported: "This browser can't show notifications.",
  };
  const change = (on: boolean) => {
    if (permission !== "ask") return turn(on);
    setAsking(true);
    allow().finally(() => setAsking(false));
  };
  return (
    <Section title="Notifications">
      <Row setting="notifications" detail={detail[permission]}>
        <Switch label="Show notifications" on={permission === "on"} onChange={change} disabled={asking || permission === "blocked" || permission === "unsupported"} />
      </Row>
    </Section>
  );
}

// The Agents page's defaults (the Mac's Settings › Agents): tasks, stuck commands, and what few change (folded, as the
// Mac's Advanced).
export function AgentDefaults() {
  const { settings, error, change } = useSettings();
  return (
    <>
      {error && (
        <p role="alert" className="text-sm text-red">
          {error}
        </p>
      )}
      <Skeleton data={settings} sample={{}} label="Loading the settings">
        {(settings) => <Agents settings={settings} change={change} />}
      </Skeleton>
    </>
  );
}

// The folded rows, by anchor: a search result for one of them opens the fold.
const advancedRows = (["subagents", "compactWindow", "buildCache", "placesCommand"] as const).map((id) => slug(setting(id).title));

function Agents({ settings, change }: { settings: ZeroSettings; change: (given: SettingsChange) => Promise<void> }) {
  const [advanced, setAdvanced] = useState(false);
  const hash = useRouterState({ select: (s) => s.location.hash });
  useEffect(() => {
    if (advancedRows.includes(hash)) setAdvanced(true);
  }, [hash]);
  const [thresholds, setThresholds] = useState(false);
  const stuck = stuckOf(settings);
  const missing = (settings.buildCacheTools ?? []).filter((t) => !t.found);
  return (
    <div className="flex flex-col gap-8">
      <Section title="Tasks">
        <Row setting="archiveDone">
          <Choice label="Archive done tasks" value={archiveOf(settings)} choices={archiveChoices} onChange={(archiveCompleted) => change({ archiveCompleted })} />
        </Row>
        <Row setting="plainAnswers">
          <Switch label="Plain answers" on={settings.plainAnswers ?? true} onChange={(plainAnswers) => change({ plainAnswers })} />
        </Row>
      </Section>
      <Section title="Stuck commands">
        <Row setting="stuckCommands">
          <Choice label="When a command looks stuck" value={stuck.when} choices={stuckWhen} onChange={(when) => change({ stuck: { ...stuck, when } })} />
        </Row>
        {stuck.when !== "never" && (
          <Row setting="stuckThresholds" detail={thresholdsLine(stuck)}>
            <button type="button" onClick={() => setThresholds(true)} className={ghost}>
              Change…
            </button>
          </Row>
        )}
      </Section>
      <GitSection settings={settings} change={change} />
      <section aria-label="Advanced" className="flex flex-col gap-1">
        <div className={heading}>
          <h2 className={headingText}>Advanced</h2>
          <button type="button" aria-expanded={advanced} onClick={() => setAdvanced(!advanced)} className={ghost}>
            {advanced ? "Hide" : "Show"}
            <Icon name="chevron-right" className={`size-3.5 transition-transform duration-150 ${advanced ? "rotate-90" : ""}`} />
          </button>
        </div>
        {advanced && (
          <ul aria-label="Advanced" className={rows}>
            <Row setting="subagents">
              <Switch label="Let agents use their own subagents" on={settings.subagents ?? false} onChange={(subagents) => change({ subagents })} />
            </Row>
            <Row setting="compactWindow">
              <CompactWindow kept={settings.compactWindow ?? 0} save={(compactWindow) => change({ compactWindow })} />
            </Row>
            <Row setting="buildCache">
              {missing.map((t) => (
                <span key={t.tool} title={`${t.for} needs it: brew install ${t.tool}`} className="shrink-0 rounded-full bg-well px-2 py-0.5 text-xs font-medium text-orange">
                  Needs {t.tool}
                </span>
              ))}
              <Switch label="Shared build cache" on={settings.buildCache ?? false} onChange={(buildCache) => change({ buildCache })} />
            </Row>
            <Row setting="placesCommand">
              <TextSetting label="Task places command" kept={settings.places ?? ""} placeholder="Command" save={(places) => change({ places })} />
            </Row>
          </ul>
        )}
      </section>
      {thresholds && <Thresholds kept={stuck} onClose={() => setThresholds(false)} save={(given) => change({ stuck: given })} />}
    </div>
  );
}

const thresholdsLine = (s: Stuck) =>
  `Hung after ${s.hungMinutes} min; past ${s.times}× its usual time, at least ${s.floorMinutes} min.${s.never.length ? ` Never stopped: ${s.never.join(", ")}.` : ""}`;

// Off (the CLIs' own size), a common size, or one typed ("350k").
function CompactWindow({ kept, save }: { kept: number; save: (tokens: number) => void }) {
  const [other, setOther] = useState(false);
  const [text, setText] = useState("");
  const typed = other || (kept > 0 && !compactSizes.includes(kept));
  useEffect(() => {
    if (kept > 0 && !compactSizes.includes(kept)) setText(`${kept / 1000}k`);
  }, [kept]);
  const done = () => {
    const size = tokens(text);
    if (size && size !== kept) save(size);
  };
  return (
    <div className="flex shrink-0 items-center gap-1.5">
      {typed && (
        <input data-1p-ignore
          aria-label="Context size"
          value={text}
          placeholder="350k"
          onChange={(e) => setText(e.target.value)}
          onBlur={done}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          autoFocus={other}
          className={`${field} w-24!`}
        />
      )}
      <Choice
        label="Summarise conversations at"
        value={typed ? -1 : kept}
        choices={[["CLI's default", 0], ...compactSizes.map((s): [string, number] => [`${s / 1000}k`, s]), ["Other", -1]]}
        onChange={(chosen) => {
          setOther(chosen === -1);
          if (chosen !== -1) save(chosen);
        }}
      />
    </div>
  );
}

// When a command counts as stuck, and the ones Zero never stops: sent whole.
function Thresholds({ kept, save, onClose }: { kept: Stuck; save: (stuck: Stuck) => void; onClose: () => void }) {
  const [stuck, setStuck] = useState(kept);
  const [never, setNever] = useState(kept.never.join(", "));
  const minutes = (values: number[], prefix = "") => values.map((m): [string, number] => [`${prefix}${m} min`, m]);
  function submit(e: FormEvent) {
    e.preventDefault();
    save({
      ...stuck,
      never: never
        .split(",")
        .map((p) => p.trim())
        .filter(Boolean),
    });
    onClose();
  }
  const line = (title: string, detail: string, control: ReactNode) => (
    <div className="flex items-center gap-3">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-sm font-medium">{title}</span>
        <span className="text-xs text-muted">{detail}</span>
      </div>
      {control}
    </div>
  );
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogTitle>Stuck commands</DialogTitle>
          {line(
            "Hung after",
            "No output and no CPU for this long.",
            <Choice label="Hung after" value={stuck.hungMinutes} choices={minutes([1, 3, 5, 10, 15])} onChange={(hungMinutes) => setStuck({ ...stuck, hungMinutes })} />,
          )}
          {line(
            "Past its usual time",
            "How many times its usual time, and never sooner than the least.",
            <div className="flex gap-1">
              <Choice label="Times its usual time" value={stuck.times} choices={[2, 3, 5, 10].map((t): [string, number] => [`${t}×`, t])} onChange={(times) => setStuck({ ...stuck, times })} />
              <Choice label="At least" value={stuck.floorMinutes} choices={minutes([1, 3, 5, 10, 30], "at least ")} onChange={(floorMinutes) => setStuck({ ...stuck, floorMinutes })} />
            </div>,
          )}
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Never stop commands containing
            <input data-1p-ignore value={never} onChange={(e) => setNever(e.target.value)} placeholder="migrate, deploy" className={field} />
          </label>
          <div className="flex justify-end gap-2">
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button type="submit" className={primary}>
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Settings › Workspaces: the rail's workspaces in their order, each edited, moved or deleted (Zero stays), and the
// project folders New task offers.
const sampleWorkspaces: Workspace[] = [1, 2].map((n) => ({ id: `sample-${n}`, name: n % 2 ? "A workspace" : "Another workspace" }));
const sampleProjects: Project[] = [{ name: "a-project", path: "~/Code/a-project" }];

export function WorkspacesSettings() {
  const status = useZero((s) => s.status);
  const workspaces = useZero((s) => s.workspaces);
  const projects = useZero((s) => s.projects);
  const [error, setError] = useState<string | null>(null);
  const menu = useWorkspaceMenu(setError);
  // An older zero-beta keeps no project folders: then none, not a placeholder for good.
  const [noProjects, setNoProjects] = useState(false);
  useEffect(() => {
    if (status === "ready") zero.projectFolders().catch(() => setNoProjects(true));
  }, [status]);
  const run = (what: string, work: Promise<unknown>) =>
    work.then(
      () => setError(null),
      (e: Error) => setError(`Zero couldn't ${what}: ${e.message}`),
    );
  return (
    <Frame title="Workspaces" error={error}>
      <Skeleton data={status === "ready" || workspaces.length ? workspaces : null} sample={sampleWorkspaces} label="Loading the workspaces">
      {(workspaces) => (
      <Section
        title="In the rail"
        accessory={
          <Link to="/workspaces/new" className={ghost}>
            <Icon name="plus" className="size-4" />
            Add workspace…
          </Link>
        }
      >
        {workspaces.map((w) => {
          const items = menu.items(w);
          return (
            <RowMenu key={w.id} items={items}>
              <li className="flex h-[60px] items-center gap-3 pr-2 pl-3 md:h-[52px]">
                <WorkspaceMark workspace={w} selected={false} />
                <span className="min-w-0 flex-1 truncate text-[15px] font-medium md:text-sm" title={w.name}>
                  {w.name}
                </span>
                <DropdownMenu>
                  <DropdownMenuTrigger aria-label={`More for ${w.name}`} className={more}>
                    <Icon name="dots" className="size-4" />
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">{items}</DropdownMenuContent>
                </DropdownMenu>
              </li>
            </RowMenu>
          );
        })}
      </Section>
      )}
      </Skeleton>
      <Skeleton data={projects ?? (noProjects ? [] : null)} sample={sampleProjects} label="Loading the projects">
      {(projects) => (
      <Section title="Projects">
        {projects.map((p) => {
          const items = (
            <DropdownMenuItem title="The folder itself stays" onClick={() => run("remove it", zero.removeProjectFolder(p.path))}>
              Remove from Zero
            </DropdownMenuItem>
          );
          return (
            <RowMenu key={p.path} items={items}>
              <li className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
                <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span className="truncate text-[15px] font-medium md:text-sm">{p.name}</span>
                  <span className="truncate font-mono text-[13px] text-muted md:text-xs" title={p.path}>
                    {p.path}
                  </span>
                </div>
                <DropdownMenu>
                  <DropdownMenuTrigger aria-label={`More for ${p.name}`} className={more}>
                    <Icon name="dots" className="size-4" />
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">{items}</DropdownMenuContent>
                </DropdownMenu>
              </li>
            </RowMenu>
          );
        })}
        {!projects.length && <li className="flex h-[60px] items-center px-4 text-sm text-muted md:h-[52px]">None yet: add one in New task's folder pick</li>}
      </Section>
      )}
      </Skeleton>
      {menu.dialogs}
    </Frame>
  );
}

/** A workspace's menu in Settings: Edit…, Move up, Move down, Delete…; `edit` alone for the rail's tile. `fail` says
 *  a refusal (null once one goes through). */
export function useWorkspaceMenu(fail: (said: string | null) => void) {
  const workspaces = useZero((s) => s.workspaces);
  const [editing, setEditing] = useState<Workspace | null>(null);
  const [deleting, setDeleting] = useState<Workspace | null>(null);
  const run = (what: string, work: Promise<unknown>) =>
    work.then(
      () => fail(null),
      (e: Error) => fail(`Zero couldn't ${what}: ${e.message}`),
    );
  const move = (at: number, by: number) => {
    const order = workspaces.map((w) => w.id);
    [order[at], order[at + by]] = [order[at + by], order[at]];
    run("move it", zero.reorderWorkspaces(order));
  };
  const items = (w: Workspace) => {
    const at = workspaces.findIndex((o) => o.id === w.id);
    return (
      <>
        <DropdownMenuItem onClick={() => setEditing(w)}>Edit…</DropdownMenuItem>
        <DropdownMenuItem disabled={at <= 0} onClick={() => move(at, -1)}>
          Move up
        </DropdownMenuItem>
        <DropdownMenuItem disabled={at < 0 || at === workspaces.length - 1} onClick={() => move(at, 1)}>
          Move down
        </DropdownMenuItem>
        {w.id !== "zero" && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onClick={() => setDeleting(w)}>Delete…</DropdownMenuItem>
          </>
        )}
      </>
    );
  };
  const dialogs = (
    <>
      {editing && <EditWorkspace workspace={editing} onClose={() => setEditing(null)} save={(w) => run("save it", zero.saveWorkspace(w))} />}
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          detail="Its tasks are Zero's again."
          action="Delete"
          onClose={() => setDeleting(null)}
          // Closes at once: the workspace goes from the lists (zero.guess); refused, it comes back and `fail` says why.
          run={async () => void run("delete it", zero.deleteWorkspace(deleting.id))}
        />
      )}
    </>
  );
  return { items, edit: setEditing, dialogs };
}

// A workspace's name, icon and colour, as New workspace picks them: shown at once, a refusal in the page's error line.
function EditWorkspace({ workspace, onClose, save: saved }: { workspace: Workspace; onClose: () => void; save: (workspace: Workspace) => void }) {
  const [name, setName] = useState(workspace.name);
  const [glyph, setGlyph] = useState(workspace.glyph);
  const [color, setColor] = useState(workspace.color);
  const cell = "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";
  function save(e: FormEvent) {
    e.preventDefault();
    saved({ ...workspace, name: name.trim(), glyph, color });
    onClose();
  }
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <form onSubmit={save} className="flex flex-col gap-4">
          <DialogTitle className="line-clamp-2">Edit {workspace.name}</DialogTitle>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Name
            <input data-1p-ignore value={name} onChange={(e) => setName(e.target.value)} autoFocus disabled={workspace.id === "zero"} className={field} />
          </label>
          {workspace.id !== "zero" && (
            <>
              <div role="group" aria-label="Icon" className="flex flex-wrap gap-1 rounded-xl bg-well p-1.5">
                {workspaceIcons.map((icon) => (
                  <button key={icon} type="button" aria-label={icon} aria-pressed={glyph === icon} onClick={() => setGlyph(icon)} className={cell}>
                    <WorkspaceGlyph glyph={icon} fill="outline" className="size-4" />
                  </button>
                ))}
              </div>
              <div role="group" aria-label="Colour" className="flex flex-wrap gap-1 rounded-xl bg-well p-1.5">
                {["", ...Object.keys(workspaceColors)].map((c) => (
                  <button key={c || "none"} type="button" aria-label={c || "No colour"} aria-pressed={color === c} onClick={() => setColor(c)} className={cell}>
                    <span className="size-4 rounded-full border border-stroke" style={{ background: workspaceColors[c] }} />
                  </button>
                ))}
              </div>
            </>
          )}
          
          <div className="flex justify-end gap-2">
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={!name.trim()} className={primary}>
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Asked first, a destructive step; its error said in the dialog.
export function Confirm({ title, detail, action, run, onClose }: { title: string; detail: string; action: string; run: () => Promise<unknown>; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function go() {
    setBusy(true);
    try {
      await run();
      onClose();
    } catch (e) {
      setError(`Zero couldn't: ${e instanceof Error ? e.message : String(e)}`);
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent className="w-[min(360px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2">{title}</DialogTitle>
          <DialogDescription>{detail}</DialogDescription>
        </div>
        {error && (
          <p role="alert" className="text-sm text-red">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <DialogClose disabled={busy} className={button}>
            Cancel
          </DialogClose>
          <button type="button" disabled={busy} onClick={go} className={danger}>
            {action}
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Connections: who each is connected as (never a token), read as its page opens.
function useConnections() {
  const status = useZero((s) => s.status);
  const integrations = useZero((s) => s.integrations);
  const [error, setError] = useState<string | null>(null);
  const run = <T,>(what: string, work: Promise<T>) =>
    work.then(
      (v) => (setError(null), v),
      (e: Error) => void setError(`Zero couldn't ${what}: ${e.message}`),
    );
  useEffect(() => {
    if (status === "ready") run("read the connections", zero.loadIntegrations());
  }, [status]);
  return { integrations, error, run };
}

// The card of a service not connected yet: what it's for, and how to connect it.
function ConnectCard({ title, pitch, children }: { title: string; pitch: string; children: ReactNode }) {
  return (
    <section aria-label={`Connect ${title}`} className="flex flex-col items-center gap-3 rounded-2xl border border-stroke px-6 py-8 text-center">
      <h2 className="text-[17px] font-semibold">Connect {title}</h2>
      <p className="max-w-[380px] text-sm text-pretty text-muted">{pitch}</p>
      {children}
    </section>
  );
}

// Whether agents may write through a connection, each write still the user's to approve. Changed while connected, the
// service needs a step of its own, said once.
function AgentWrites({ setting, title, after, service, connected }: { setting: "slackPosts" | "linearChanges"; title: string; after: string; service: string; connected: boolean }) {
  const { settings, change } = useSettings();
  const [told, setTold] = useState(false);
  return (
    <Section title="Agents">
      <Row title={title} detail="Each needs your approval.">
        <Switch
          label={title}
          on={settings?.[setting] ?? false}
          disabled={!settings}
          onChange={(on) => change({ [setting]: on }).then(() => connected && setTold(true))}
        />
      </Row>
      {told && (
        <Dialog open onOpenChange={(open) => !open && setTold(false)}>
          <DialogContent className="w-[min(380px,calc(100vw-2rem))]">
            <div className="flex flex-col gap-1.5">
              <DialogTitle>Connect {service} again</DialogTitle>
              <DialogDescription>{after}</DialogDescription>
            </div>
            <div className="flex justify-end">
              <DialogClose className={primary}>OK</DialogClose>
            </div>
          </DialogContent>
        </Dialog>
      )}
    </Section>
  );
}

export function GitHubSettings() {
  const { integrations, error, run } = useConnections();
  const [checking, setChecking] = useState(false);
  return (
    <Frame title="GitHub" error={error}>
      <Skeleton data={integrations} sample={connectionsSample} label="Loading the connection">
      {(integrations) => integrations.github ? (
        <Section title="Connection">
          <Row title={`Connected as ${integrations.github}`} detail="Through the GitHub CLI on Zero's machine, signed in as it already is." />
        </Section>
      ) : (
        <ConnectCard title="GitHub" pitch="Agents follow pull requests through the GitHub CLI: reviews, comments, CI and merges reach them between turns.">
          <p className="text-sm">
            Run <code className="rounded bg-well px-1.5 py-0.5 font-mono text-[13px]">gh auth login</code> in a terminal on Zero's machine.
          </p>
          <button
            type="button"
            disabled={checking}
            onClick={() => {
              setChecking(true);
              run("check", zero.loadIntegrations()).finally(() => setChecking(false));
            }}
            className={primary}
          >
            {checking ? "Checking…" : "Check again"}
          </button>
        </ConnectCard>
      )}
      </Skeleton>
    </Frame>
  );
}

export function LinearSettings() {
  const { integrations, error, run } = useConnections();
  const [waiting, setWaiting] = useState(false);
  // While Linear's page is open in another tab: its connection read again every two seconds until it's there.
  useEffect(() => {
    if (!waiting || integrations?.linear) return setWaiting(false);
    const again = setInterval(() => zero.loadIntegrations().catch(() => {}), 2000);
    return () => clearInterval(again);
  }, [waiting, integrations?.linear]);
  async function connect() {
    const url = await run("connect Linear", zero.connectLinear());
    if (!url) return;
    window.open(url, "_blank", "noopener");
    setWaiting(true);
  }
  return (
    <Frame title="Linear" error={error}>
      <Skeleton data={integrations} sample={connectionsSample} label="Loading the connection">
      {(integrations) => integrations.linear ? (
        <Section title="Connection">
          <Row title={`Connected to ${integrations.linear}`} detail="Kept on Zero's machine." />
        </Section>
      ) : (
        <ConnectCard title="Linear" pitch="Issue ids in messages open in Linear, and agents can follow an issue or one of its threads to hear its changes.">
          <button type="button" disabled={waiting} onClick={connect} className={primary}>
            {waiting ? "Waiting for Linear…" : "Connect"}
          </button>
        </ConnectCard>
      )}
      </Skeleton>
      <AgentWrites
        setting="linearChanges"
        title="Let agents make changes"
        service="Linear"
        connected={!!integrations?.linear}
        after="Zero asks Linear for write access only while this is on. Disconnect Linear, then connect it again."
      />
      {integrations?.linear && (
        <DangerRow title="Disconnect Linear" detail="Issue ids stop opening in Linear, and agents stop hearing its changes." action="Disconnect" onClick={() => run("disconnect Linear", zero.disconnectLinear())} />
      )}
    </Frame>
  );
}

// Why a token can't be pasted here: off zero-beta's own machine, a value typed in the page isn't sent (PROTOCOL.md).
const relayedToken = "Paste a token in Zero on the machine itself: a token isn't sent through the relay";

export function SlackSettings() {
  const { integrations, error, run } = useConnections();
  const relayed = useZero((s) => s.relayed);
  const [connecting, setConnecting] = useState(false);
  const connect = (
    <button type="button" disabled={relayed} title={relayed ? relayedToken : undefined} onClick={() => setConnecting(true)} className={primary}>
      Connect…
    </button>
  );
  return (
    <Frame title="Slack" error={error}>
      <Skeleton data={integrations} sample={connectionsSample} label="Loading the connection">
      {(integrations) => integrations.slack.length ? (
        <Section
          title="Workspaces"
          accessory={
            <button type="button" disabled={relayed} title={relayed ? relayedToken : undefined} onClick={() => setConnecting(true)} className={ghost}>
              <Icon name="plus" className="size-4" />
              Connect Slack…
            </button>
          }
        >
          {integrations.slack.map(({ team }) => (
            <Row key={team.id} title={team.name} detail={`${team.domain}.slack.com: its #channels and message links open in Slack.`}>
              <button type="button" onClick={() => run("disconnect it", zero.disconnectSlack(team.id))} className={ghost}>
                Disconnect
              </button>
            </Row>
          ))}
        </Section>
      ) : (
        <ConnectCard title="Slack" pitch="Channels and threads in messages open in Slack, and agents can follow them to hear replies.">
          {connect}
        </ConnectCard>
      )}
      </Skeleton>
      <AgentWrites
        setting="slackPosts"
        title="Let agents post"
        service="Slack"
        connected={!!integrations?.slack.length}
        after="Zero's Slack app has chat:write only while this is on. In Slack, add or remove chat:write in the app's User Token Scopes, reinstall the app, then connect Slack again with the new token."
      />
      {connecting && <SlackConnect onClose={() => setConnecting(false)} />}
    </Frame>
  );
}

// Zero's Slack app made in the workspace from its manifest (Slack's page, filled in), then its user token pasted here:
// sent over zero-beta's own bridge only, kept on its machine, never shown again.
function SlackConnect({ onClose }: { onClose: () => void }) {
  const posts = useZero((s) => s.settings?.slackPosts ?? false);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function connect(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await zero.connectSlack(token.trim());
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent>
        <form onSubmit={connect} className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <DialogTitle>Connect Slack</DialogTitle>
            <DialogDescription>
              Zero reads channels, messages and names, and posts only if you let agents. Each workspace gets Zero's own Slack app.
            </DialogDescription>
          </div>
          <div className="flex flex-col gap-1.5 text-sm">
            <span className="text-muted">1. Make Zero's app in the workspace: Create, then Install to Workspace.</span>
            <a href={slackAppUrl(posts)} target="_blank" rel="noreferrer" className="self-start font-medium underline decoration-dashed decoration-faint underline-offset-4 transition-colors duration-150 hover:decoration-muted">
              Open Slack
              <Icon name="arrow-up-right" className="ml-0.5 inline size-3.5 align-[-2px]" />
            </a>
          </div>
          <label className="flex flex-col gap-1.5 text-sm">
            <span className="text-muted">2. Paste its User OAuth Token.</span>
            <input type="password" value={token} onChange={(e) => setToken(e.target.value)} placeholder="xoxp-…" autoComplete="off" spellCheck={false} autoFocus className={`${field} font-mono`} />
          </label>
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose type="button" disabled={busy} className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={busy || !token.trim()} className={primary}>
              Connect
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
