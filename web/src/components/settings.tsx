import {
  Link,
  useNavigate,
  useRouter,
  useRouterState,
} from "@tanstack/react-router";
import {
  type ChangeEvent,
  type ComponentProps,
  type FormEvent,
  type KeyboardEvent,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import linearMark from "../assets/linear.png";
import { session } from "../lib/account";
import { haptic, inApp } from "../lib/app-shell";
import { keys, pressed } from "../lib/keys";
import { openTab } from "../lib/links";
import { allow, type Permission, turn, usePermission } from "../lib/notify";
import {
  type OpensIn,
  opensIn,
  type Service,
  services,
  setOpensIn,
  useOpenLinks,
} from "../lib/open-with";
import { useOpenOnPress } from "../lib/press";
import {
  archiveChoices,
  archiveOf,
  compactSizes,
  duration,
  type Integrations,
  outcome,
  type SettingsChange,
  type SlackTeam,
  type Stuck,
  slackAppUrl,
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
import {
  pageTitles,
  type SettingId,
  search,
  setting,
  slug,
} from "../lib/settings-index";
import { useCount, useShape } from "../lib/shape";
import { type Project, useZero, type Workspace, zero } from "../lib/zero";
import { accountPage, useAccountServed } from "./account-card";
import { Confirm } from "./confirm";
import { EmptyState, emptyAction } from "./empty-state";
import { GitSection } from "./git-settings";
import { PhoneBar } from "./phone-bar";
import { SideColumn } from "./side-column";
import { LinkLine } from "./sidebar";
import { Anchor } from "./ui/anchor";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon, type IconName } from "./ui/icon";
import {
  button,
  control,
  dangerSoft,
  field,
  ghost,
  group,
  iconButton,
  primary,
  propertyLink,
} from "./ui/look";
import {
  picked,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/select";
import {
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
} from "./ui/sidebar";
import { Skeleton } from "./ui/skeleton";
import { WorkspaceMark } from "./workspace-mark";
import { useWorkspaceMenu } from "./workspace-menu";

// Settings, as the Mac's pages have them, for what zerod lets a paired browser read and set: zerod's own settings,
// its devices, its MCP servers, its workspaces and its connections. The Mac's own (the bar, the hot key, notifications)
// aren't zerod's.

// Settings' pages in three groups: Zero's own, the machines it reaches, what it connects to. The agents' accounts and
// defaults are the Agents page's (/agents).
const page = (to: keyof typeof pageTitles, icon: IconName | null) => ({
  to,
  title: pageTitles[to],
  icon,
});
export const groups = [
  {
    title: "Zero",
    pages: [
      page("/settings/general", "gear"),
      page("/settings/workspaces", "suitcase"),
      page("/settings/inbox", "inbox"),
      page("/settings/storage", "server"),
      page("/settings/worktrees", "code-branch"),
      page("/settings/shortcuts", "keyboard"),
    ],
  },
  {
    title: "Machines",
    pages: [
      page("/settings/devices", "mobile"),
      page("/settings/browsers", "globe"),
    ],
  },
  {
    title: "Connections",
    pages: [
      page("/settings/mcp", "plug"),
      page("/settings/github", "github"),
      page("/settings/linear", null),
      page("/settings/slack", "slack"),
    ],
  },
];
export const firstPage = groups[0].pages[0].to;

// Linear isn't in Nucleo: its mark, cut from the Mac's tile (as IntegrationsView does), drawn in the text's colour.
function LinearMark() {
  return (
    <span
      aria-hidden
      className="size-4 shrink-0 bg-current [mask-size:contain] [mask-position:center] [mask-repeat:no-repeat]"
      style={{ maskImage: `url(${linearMark})` }}
    />
  );
}

// A page's icon, the same in the sidebar and the phone's list: the services' marks filled, as theirs are.
function PageIcon({ icon }: { icon: IconName | null }) {
  return icon ? (
    <Icon
      className="size-4 shrink-0"
      fill={icon === "github" || icon === "slack" ? "glyph" : "outline"}
      name={icon}
    />
  ) : (
    <LinearMark />
  );
}

// The Zero account, where this page has an account server: its e-mail, or that no one is signed in. Null without a
// server and until one is known (most pages have none: nothing shows, then goes).
function useAccountLine() {
  const served = useAccountServed();
  const [line, setLine] = useState<string | undefined>(undefined);
  useEffect(() => {
    if (served) {
      session().then(
        (s) => setLine(s?.user.email ?? "Not signed in"),
        () => setLine("Zero account")
      );
    }
  }, [served]);
  return served ? (line ?? accountPage.title) : null;
}

// The search's field, the sidebar's and the phone list's, as the pads' sidebar has it: Esc or × clears it.
function SearchField({
  query,
  setQuery,
  onKeyDown,
}: {
  query: string;
  setQuery: (query: string) => void;
  onKeyDown: (e: KeyboardEvent) => void;
}) {
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setQuery(e.target.value),
    [setQuery]
  );
  const key = useCallback(
    (e: KeyboardEvent) => (e.key === "Escape" ? setQuery("") : onKeyDown(e)),
    [setQuery, onKeyDown]
  );
  const clear = useCallback(() => setQuery(""), [setQuery]);
  return (
    <label className="bg-well text-muted flex h-11 min-w-0 flex-1 items-center gap-2 rounded-lg px-2.5 md:h-[30px]">
      <Icon className="size-[13px] shrink-0" name="magnifier" />
      <input
        aria-label="Search settings"
        autoComplete="off"
        className="text-ink placeholder:text-muted min-w-0 flex-1 bg-transparent text-base outline-none md:text-[13px] pointer-coarse:text-base [&::-webkit-search-cancel-button]:hidden"
        data-1p-ignore
        onChange={type}
        onKeyDown={key}
        placeholder="Search"
        spellCheck={false}
        type="search"
        value={query}
      />
      {query ? (
        <button
          aria-label="Clear"
          className="text-muted hover:text-ink flex size-5 items-center justify-center rounded transition-colors duration-150"
          onClick={clear}
          title="Clear"
          type="button"
        >
          <Icon className="size-3" name="xmark" />
        </button>
      ) : null}
    </label>
  );
}

// The picked result, in view as it's picked (a ref given to that row alone: called as another row takes it).
const inView = (el: HTMLElement | null) => {
  el?.scrollIntoView({ block: "nearest" });
};

// The search and what it finds, one result picked (the first, at first): ↑↓ move the pick, Return opens it.
function useSearch() {
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const found = search(query);
  const results = found.flatMap((f) => f.entries);
  const choice = results[Math.min(at, results.length - 1)];
  const onKeyDown = useCallback(
    (e: KeyboardEvent) => {
      let step = 0;
      if (pressed(e, keys.searchAfter.chord)) {
        step = 1;
      } else if (pressed(e, keys.searchBefore.chord)) {
        step = -1;
      }
      if (step) {
        setAt(
          Math.max(
            0,
            Math.min(results.length - 1, results.indexOf(choice) + step)
          )
        );
      } else if (pressed(e, keys.searchOpen.chord) && choice) {
        navigate({ to: choice.page, hash: slug(choice.title) });
      } else {
        return;
      }
      e.preventDefault();
    },
    [results, choice, navigate]
  );
  const ask = useCallback((q: string) => {
    setQuery(q);
    return setAt(0);
  }, []);
  return {
    query,
    setQuery: ask,
    found,
    picked: choice,
    onKeyDown,
  };
}

// Settings' own sidebar (as the Inbox has its own): the search, the account, then the groups; while a search is typed,
// what it finds in their place, by page.
export function SettingsSidebar() {
  const path = useRouterState({ select: (s) => s.location.pathname });
  const openOnPress = useOpenOnPress();
  const account = useAccountLine();
  const { query, setQuery, found, picked: choice, onKeyDown } = useSearch();
  const item = (to: string, title: string, icon: IconName | null) => (
    <SidebarMenuItem key={to}>
      <SidebarMenuButton
        isActive={path === to}
        render={<Link to={to} />}
        tooltip={title}
      >
        <PageIcon icon={icon} />
        {title}
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
  const results = found.length ? (
    found.map(({ page: pageName, entries }, i) => (
      <SidebarGroup className={i ? "mt-3" : undefined} key={pageName}>
        <SidebarGroupLabel>{pageTitles[pageName]}</SidebarGroupLabel>
        <SidebarMenu onPointerDown={openOnPress}>
          {entries.map((e) => (
            <SidebarMenuItem key={e.id} ref={e === choice ? inView : undefined}>
              <SidebarMenuButton
                isActive={e === choice}
                render={<Link hash={slug(e.title)} to={e.page} />}
              >
                <span className="truncate">{e.title}</span>
              </SidebarMenuButton>
            </SidebarMenuItem>
          ))}
        </SidebarMenu>
      </SidebarGroup>
    ))
  ) : (
    <p className="text-muted px-4 py-2 text-[13px]">No settings match</p>
  );
  return (
    <SideColumn label="Settings">
      <SidebarHeader>
        <h1 className="truncate text-[15px] font-semibold md:text-[13px]">
          Settings
        </h1>
        {/* As the tasks' and the Inbox's sidebars: said here while the link to the machine is down. */}
        <LinkLine />
      </SidebarHeader>
      <div className="icons:hidden flex px-3 pb-2">
        <SearchField onKeyDown={onKeyDown} query={query} setQuery={setQuery} />
      </div>
      {query.trim() ? (
        results
      ) : (
        <>
          {account !== null && (
            <SidebarGroup>
              <SidebarMenu onPointerDown={openOnPress}>
                {item(accountPage.to, account, "circle-user")}
              </SidebarMenu>
            </SidebarGroup>
          )}
          {/* The first group sits as close under the search as the first group of its results: `first:` never held, the
              group being no first child. */}
          {groups.map((g, i) => (
            <SidebarGroup
              className={i || account !== null ? "mt-3" : undefined}
              key={g.title}
            >
              <SidebarGroupLabel>{g.title}</SidebarGroupLabel>
              <SidebarMenu onPointerDown={openOnPress}>
                {g.pages.map((p) => item(p.to, p.title, p.icon))}
              </SidebarMenu>
            </SidebarGroup>
          ))}
        </>
      )}
    </SideColumn>
  );
}

// On a phone, Settings is this list (its sidebar's place).
export function SettingsList() {
  const account = useAccountLine();
  const { query, setQuery, found, picked: choice, onKeyDown } = useSearch();
  const clear = useCallback(() => setQuery(""), [setQuery]);
  // The picked result's fill reaches past the column's edge, its text where the others' is.
  const link = (
    key: string,
    to: string,
    title: string,
    icon?: IconName | null,
    hash?: string,
    on = false
  ) => (
    <li key={key} ref={on ? inView : undefined}>
      <Link
        className={`flex h-12 items-center gap-3 text-[15px] font-medium ${on ? "bg-selected -mx-3 rounded-lg px-3" : ""}`}
        hash={hash}
        to={to}
      >
        {icon !== undefined && <PageIcon icon={icon} />}
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <Icon className="text-muted size-4" name="chevron-right" />
      </Link>
    </li>
  );
  const results = found.length ? (
    found.map(({ page: pageName, entries }) => (
      <Section key={pageName} title={pageTitles[pageName]}>
        {entries.map((e) =>
          link(e.id, e.page, e.title, undefined, slug(e.title), e === choice)
        )}
      </Section>
    ))
  ) : (
    <EmptyState
      detail="No setting's name has these words."
      ghost="rows"
      title="No settings match"
    >
      <button className={emptyAction} onClick={clear} type="button">
        Clear search
      </button>
    </EmptyState>
  );
  return (
    <Frame back={{ to: "/", label: "Tasks" }} title="Settings">
      <div className="flex">
        <SearchField onKeyDown={onKeyDown} query={query} setQuery={setQuery} />
      </div>
      {query.trim() ? (
        results
      ) : (
        <>
          {account !== null && (
            <ul className={rows}>
              {link(accountPage.to, accountPage.to, account, "circle-user")}
            </ul>
          )}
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
// What a page says once: its error, and where a read was refused, the way to make it again.
export function Said({
  error,
  retry,
}: {
  error?: string | null;
  retry?: () => void;
}) {
  if (!error) {
    return null;
  }
  if (!retry) {
    return (
      <p className="text-red text-sm" role="alert">
        {error}
      </p>
    );
  }
  return (
    <div className="text-red flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-sm">
      <span className="min-w-0 text-pretty" role="alert">
        {error}
      </span>
      <button
        className={`${control} text-ink shrink-0`}
        onClick={retry}
        type="button"
      >
        Try again
      </button>
    </div>
  );
}

// `retry`: the page's read was refused and it has nothing to show; Try again makes it again.
export function Frame({
  title,
  error,
  retry,
  back,
  children,
}: {
  title: string;
  error?: string | null;
  retry?: () => void;
  back?: { to: string; label: string };
  children: ReactNode;
}) {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        back={back ?? { to: "/settings", label: "Settings" }}
        title={title}
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[832px] flex-col gap-8 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">
            {title}
          </h1>
          <Said error={error} retry={retry} />
          {children}
        </div>
      </div>
    </div>
  );
}

// A section's rows: one card (look's group).
export const rows = group;
// A section's heading over its card: its title in ink, an action (Add) at its end.
export const heading =
  "flex min-h-8 items-center justify-between gap-3 px-1 md:px-0";
export const headingText = "text-sm font-semibold";

// Whether the page's address points at this anchor (a search result opened): lit for a moment, scrolled to. Rows
// render outside a router too (a test's string), where nothing is lit.
// `also`: the anchors of rows this one stands in for while they aren't drawn (a section, for a row a switch hides).
function useLit(anchor: string | undefined, also?: string[]) {
  // Outside a router (a test's string) there is none: warn: false gives undefined there, whatever its type says.
  const router: ReturnType<typeof useRouter> | undefined = useRouter({
    warn: false,
  });
  const hash = useSyncExternalStore(
    (changed) => router?.subscribe("onResolved", changed) ?? (() => undefined),
    () => router?.state.location.hash ?? "",
    () => ""
  );
  const lit = !!anchor && (hash === anchor || !!also?.includes(hash));
  useEffect(() => {
    if (lit && anchor) {
      document
        .querySelector<HTMLElement>(`#${CSS.escape(anchor)}`)
        ?.scrollIntoView({ block: "center" });
    }
  }, [lit, anchor]);
  return lit;
}

// `hides`: the titles of rows it has only sometimes: a search result for one not drawn now lands on the section.
export function Section({
  title,
  accessory,
  hides,
  children,
}: {
  title: string;
  accessory?: ReactNode;
  hides?: string[];
  children: ReactNode;
}) {
  const anchor = slug(title);
  const lit = useLit(anchor, hides?.map(slug));
  return (
    <section
      aria-label={title}
      className="flex scroll-mt-6 flex-col gap-2"
      id={anchor}
    >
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
export function Row({
  setting: id,
  title,
  detail,
  children,
  ...rest
}: {
  setting?: SettingId;
  title?: ReactNode;
  detail?: ReactNode;
  children?: ReactNode;
} & Omit<ComponentProps<"li">, "title">) {
  const named = id ? setting(id) : undefined;
  const name = title ?? named?.title;
  const line = detail ?? named?.detail;
  const anchor = typeof name === "string" ? slug(name) : undefined;
  const lit = useLit(anchor);
  return (
    <li
      {...rest}
      className={`flex min-h-[60px] scroll-mt-6 flex-wrap items-center gap-x-3 py-2 md:min-h-[52px] ${lit ? "lit" : ""}`}
      id={anchor}
    >
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {/* Whole on a phone, on two lines if it must: cut there, a setting's name is a few letters and "…". */}
        <span className="text-[15px] font-medium text-pretty max-md:wrap-anywhere md:truncate md:text-sm">
          {name}
        </span>
        {line ? (
          <span className="text-muted text-[13px] leading-[18px] text-pretty md:text-xs md:leading-4">
            {line}
          </span>
        ) : null}
      </div>
      {children}
    </li>
  );
}

// The page's destructive action: its last row, apart from the rest, a red-tinted button.
export function DangerRow({
  title,
  detail,
  action,
  onClick,
  disabled,
}: {
  title: string;
  detail?: string;
  action: string;
  onClick: () => void;
  disabled?: boolean;
}) {
  return (
    <ul className={rows}>
      <Row detail={detail} title={title}>
        <button
          className={dangerSoft}
          disabled={disabled}
          onClick={onClick}
          type="button"
        >
          {action}
        </button>
      </Row>
    </ul>
  );
}

// A name edited in its row: Return or leaving the field saves it (when changed), Esc puts it back. Focused a frame
// late: a menu's Rename hands focus back to its ⋯ as it closes.
export function InlineName({
  value,
  label,
  save,
  done,
  max = 64,
}: {
  value: string;
  label: string;
  save: (name: string) => void;
  done: () => void;
  max?: number;
}) {
  const [name, setName] = useState(value);
  const input = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    const frame = requestAnimationFrame(() => input.current?.select());
    return () => cancelAnimationFrame(frame);
  }, []);
  // Once: Return ends it, and the field's blur as it goes would end it again.
  const ended = useRef<boolean>(false);
  const finish = useCallback(
    (keep: boolean) => {
      if (ended.current) {
        return;
      }
      ended.current = true;
      if (keep && name.trim() && name.trim() !== value) {
        save(name.trim());
      }
      done();
    },
    [name, value, save, done]
  );
  const blur = useCallback(() => finish(true), [finish]);
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setName(e.target.value),
    []
  );
  const key = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === "Enter") {
        finish(true);
      } else if (e.key === "Escape") {
        e.preventDefault();
        finish(false);
      }
    },
    [finish]
  );
  return (
    <input
      aria-label={label}
      autoComplete="off"
      className={`${field} h-8! min-w-0 px-2! md:h-7!`}
      data-1p-ignore
      maxLength={max}
      onBlur={blur}
      onChange={type}
      onKeyDown={key}
      ref={input}
      value={name}
    />
  );
}

// Off, its track the stroke's grey, so it shows on a card as on the page.
export function Switch({
  on,
  label,
  onChange,
  disabled,
  title,
}: {
  on: boolean;
  label: string;
  onChange: (on: boolean) => void;
  disabled?: boolean;
  title?: string;
}) {
  const flip = useCallback(() => {
    haptic("selection");
    onChange(!on);
  }, [onChange, on]);
  return (
    <button
      aria-checked={on}
      aria-label={label}
      // A finger's 44 px around its 34 by 20, on touch.
      className="bg-stroke aria-checked:bg-knob relative h-5 w-[34px] shrink-0 rounded-full transition-colors duration-150 after:absolute after:-inset-x-[5px] after:-inset-y-3 disabled:opacity-40 md:after:hidden"
      disabled={disabled}
      onClick={flip}
      role="switch"
      title={title}
      type="button"
    >
      <span
        className={`bg-page absolute top-0.5 left-0.5 size-4 rounded-full transition-transform duration-150 ${on ? "translate-x-3.5" : ""}`}
      />
    </button>
  );
}

// One of a few values, its title shown.
export function Choice<T extends string | number>({
  label,
  value,
  choices,
  onChange,
}: {
  label: string;
  value: T;
  choices: [string, T][];
  onChange: (value: T) => void;
}) {
  const items = Object.fromEntries(
    choices.map(([title, v]) => [String(v), title])
  );
  return (
    <Select
      items={items}
      onValueChange={picked((v) => {
        const choice = choices.find(([, c]) => String(c) === v);
        if (choice) {
          onChange(choice[1]);
        }
      })}
      value={String(value)}
    >
      <SelectTrigger
        aria-label={label}
        className={`${control} justify-between`}
      >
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
export function TextSetting({
  label,
  kept,
  placeholder,
  save,
}: {
  label: string;
  kept: string;
  placeholder?: string;
  save: (text: string) => Promise<boolean>;
}) {
  const [text, setText] = useState(kept);
  useEffect(() => setText(kept), [kept]);
  // Refused, what was typed stays in the field (the guess undone would put the kept value back over it), to send again.
  const done = useCallback(async () => {
    const typed = text.trim();
    if (typed !== kept && !(await save(typed))) {
      setText(typed);
    }
  }, [text, kept, save]);
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setText(e.target.value),
    []
  );
  return (
    <input
      aria-label={label}
      autoComplete="off"
      className={`${field} h-11! w-36! shrink-0 rounded-lg! font-mono md:h-8! md:w-64!`}
      data-1p-ignore
      onBlur={done}
      onChange={type}
      onKeyDown={blurOnEnter}
      placeholder={placeholder}
      spellCheck={false}
      value={text}
    />
  );
}

// Return leaves the field, which saves it.
const blurOnEnter = (e: KeyboardEvent<HTMLInputElement>) =>
  e.key === "Enter" && e.currentTarget.blur();

// zerod's settings, read as a page opens, and a change sent: what it says when it can't is the page's error.
export function useSettings() {
  const status = useZero((s) => s.status);
  const settings = useZero((s) => s.settings);
  const [error, setError] = useState<string | null>(null);
  // A read that lands clears the line: a refusal before the link was back isn't said for good.
  const read = useCallback(() => {
    outcome(zero.loadSettings(), "read the settings", setError);
  }, []);
  useEffect(() => {
    if (status === "ready") {
      read();
    }
  }, [status, read]);
  /** Whether zerod took it: its refusal is the page's error. */
  const change = useCallback(
    (given: SettingsChange) =>
      outcome(zero.configure(given), "save it", setError),
    []
  );
  // Refused, with nothing read before: no bones for what isn't coming, and `retry` reads again.
  return {
    settings,
    error,
    change,
    retry: error && !settings ? read : undefined,
  };
}

// Until zerod answers, Skullet draws a page's own rows in their shape: unset settings read as zerod's defaults, and a
// connection as one made.
const connectionsSample: Integrations = {
  github: "someone",
  linear: "A workspace",
  slack: [{ team: { id: "T", name: "A workspace", domain: "a-workspace" } }],
};
const unconnectedSample: Integrations = {
  github: null,
  linear: null,
  slack: [],
};

// A connection page's skeleton in the shape it had the last time in this browser, connected or its Connect card (none
// kept: the card, as a new browser's connections mostly aren't made yet), so what loads lands where the bones were.
function useConnectionSample(
  service: "github" | "linear" | "slack",
  integrations?: Integrations | null
) {
  let now: number | null = null;
  if (integrations) {
    now =
      service === "slack"
        ? integrations.slack.length
        : Number(!!integrations[service]);
  }
  return useCount(`connected:${service}`, now)
    ? connectionsSample
    : unconnectedSample;
}

// Settings › Inbox: how long an answer can be taken back, and when an ask with no expiry of its own expires.
export function InboxSettings() {
  const { settings, error, change, retry } = useSettings();
  const saveTakeBack = useCallback(
    (takeBack: number) => change({ takeBack }),
    [change]
  );
  const saveTtl = useCallback(
    (minutes: number) => change({ ttl: minutes * 60 }),
    [change]
  );
  return (
    <Frame error={error} retry={retry} title="Inbox">
      <NotificationsSection />
      {!retry && (
        <Skeleton data={settings} label="Loading the settings" sample={{}}>
          {(loaded) => (
            <Section title="Answers">
              <Row setting="undoAnswer">
                <Choice
                  choices={takeBackChoices(takeBackOf(loaded)).map((s) => [
                    takeBackTitle(s),
                    s,
                  ])}
                  label="Undo an answer"
                  onChange={saveTakeBack}
                  value={takeBackOf(loaded)}
                />
              </Row>
              <Row setting="askExpiry">
                <Choice
                  choices={ttlChoices(ttlOf(loaded)).map((m) => [
                    duration(m),
                    m,
                  ])}
                  label="Unanswered asks expire after"
                  onChange={saveTtl}
                  value={ttlOf(loaded)}
                />
              </Row>
            </Section>
          )}
        </Skeleton>
      )}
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
    blocked:
      "The browser blocks them for this page: allow them in its site settings, left of the address.",
    unsupported: "This browser can't show notifications.",
  };
  const change = useCallback(
    (on: boolean) => {
      if (permission !== "ask") {
        return turn(on);
      }
      setAsking(true);
      allow().finally(() => setAsking(false));
    },
    [permission]
  );
  return (
    <Section title="Notifications">
      <Row detail={detail[permission]} setting="notifications">
        <Switch
          disabled={
            asking || permission === "blocked" || permission === "unsupported"
          }
          label="Show notifications"
          on={permission === "on"}
          onChange={change}
        />
      </Row>
    </Section>
  );
}

// The Agents page's Behavior (the Mac's Settings › Agents): its tasks (stuck commands among them), Git, and what few
// change, folded last as the Mac's Advanced.
export function AgentDefaults() {
  const { settings, error, change, retry } = useSettings();
  return (
    <>
      <Said error={error} retry={retry} />
      {!retry && (
        <Skeleton data={settings} label="Loading the settings" sample={{}}>
          {(loaded) => <Agents change={change} settings={loaded} />}
        </Skeleton>
      )}
    </>
  );
}

// The folded rows, by anchor: a search result for one of them opens the fold.
const advancedRows = (
  ["subagents", "compactWindow", "buildCache", "placesCommand"] as const
).map((id) => slug(setting(id).title));

function Agents({
  settings,
  change,
}: {
  settings: ZeroSettings;
  change: (given: SettingsChange) => Promise<boolean>;
}) {
  const [advanced, setAdvanced] = useState(false);
  const hash = useRouterState({ select: (s) => s.location.hash });
  useEffect(() => {
    if (advancedRows.includes(hash)) {
      setAdvanced(true);
    }
  }, [hash]);
  const [thresholds, setThresholds] = useState(false);
  const stuck = stuckOf(settings);
  const missing = (settings.buildCacheTools ?? []).filter((t) => !t.found);
  const saveArchive = useCallback(
    (archiveCompleted: number) => change({ archiveCompleted }),
    [change]
  );
  const savePlain = useCallback(
    (plainAnswers: boolean) => change({ plainAnswers }),
    [change]
  );
  const saveWhen = useCallback(
    (when: Stuck["when"]) => change({ stuck: { ...stuck, when } }),
    [change, stuck]
  );
  const openThresholds = useCallback(() => setThresholds(true), []);
  const closeThresholds = useCallback(() => setThresholds(false), []);
  const saveStuck = useCallback(
    (given: Stuck) => change({ stuck: given }),
    [change]
  );
  const toggleAdvanced = useCallback(() => setAdvanced((open) => !open), []);
  const saveSubagents = useCallback(
    (subagents: boolean) => change({ subagents }),
    [change]
  );
  const saveCompact = useCallback(
    (compactWindow: number) => change({ compactWindow }),
    [change]
  );
  const saveBuildCache = useCallback(
    (buildCache: boolean) => change({ buildCache }),
    [change]
  );
  const savePlaces = useCallback(
    (places: string) => change({ places }),
    [change]
  );
  return (
    <div className="flex flex-col gap-8">
      <Section
        hides={
          stuck.when === "never"
            ? [setting("stuckThresholds").title]
            : undefined
        }
        title="Tasks"
      >
        <Row setting="archiveDone">
          <Choice
            choices={archiveChoices}
            label="Archive done tasks"
            onChange={saveArchive}
            value={archiveOf(settings)}
          />
        </Row>
        <Row setting="plainAnswers">
          <Switch
            label="Plain answers"
            on={settings.plainAnswers ?? true}
            onChange={savePlain}
          />
        </Row>
        <Row setting="stuckCommands">
          <Choice
            choices={stuckWhen}
            label="When a command looks stuck"
            onChange={saveWhen}
            value={stuck.when}
          />
        </Row>
        {stuck.when !== "never" && (
          <Row detail={thresholdsLine(stuck)} setting="stuckThresholds">
            <button className={control} onClick={openThresholds} type="button">
              Change
            </button>
          </Row>
        )}
      </Section>
      <GitSection change={change} settings={settings} />
      {/* Last, folded: what few change. Its row says what's behind it, so it needs no heading of its own. */}
      <section aria-label="Advanced" className="flex flex-col">
        <ul aria-label="Advanced" className={rows}>
          <li className="px-0!">
            <button
              aria-expanded={advanced}
              // Its focus ring inside it, with the card's corners where the row has them: the card clips one around it.
              className={`hover:bg-hover active:bg-hover flex min-h-[60px] w-full items-center gap-3 rounded-t-2xl px-4 py-2 text-left -outline-offset-2 transition-colors duration-150 md:min-h-[52px] ${advanced ? "" : "rounded-b-2xl"}`}
              onClick={toggleAdvanced}
              type="button"
            >
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="text-[15px] font-medium md:text-sm">
                  Advanced
                </span>
                <span className="text-muted text-[13px] leading-[18px] text-pretty md:text-xs md:leading-4">
                  Settings you rarely need.
                </span>
              </span>
              <Icon
                className={`text-muted size-4 shrink-0 transition-transform duration-150 ${advanced ? "rotate-90" : ""}`}
                name="chevron-right"
              />
            </button>
          </li>
          {advanced ? (
            <>
              <Row setting="subagents">
                <Switch
                  label="Let agents use their own subagents"
                  on={settings.subagents ?? false}
                  onChange={saveSubagents}
                />
              </Row>
              <Row setting="compactWindow">
                <CompactWindow
                  kept={settings.compactWindow ?? 0}
                  save={saveCompact}
                />
              </Row>
              <Row setting="buildCache">
                {missing.map((t) => (
                  <span
                    className="bg-well text-orange shrink-0 rounded-full px-2 py-0.5 text-xs font-medium"
                    key={t.tool}
                    title={`${t.for} needs it: brew install ${t.tool}`}
                  >
                    Needs {t.tool}
                  </span>
                ))}
                <Switch
                  label="Shared build cache"
                  on={settings.buildCache ?? false}
                  onChange={saveBuildCache}
                />
              </Row>
              <Row setting="placesCommand">
                <TextSetting
                  kept={settings.places ?? ""}
                  label="Task places command"
                  placeholder="Command"
                  save={savePlaces}
                />
              </Row>
            </>
          ) : null}
        </ul>
      </section>
      {thresholds ? (
        <Thresholds kept={stuck} onClose={closeThresholds} save={saveStuck} />
      ) : null}
    </div>
  );
}

const thresholdsLine = (s: Stuck) =>
  `${s.hungMinutes} min with no output, or ${s.times}× its usual time.${s.never.length ? ` Never stopped: ${s.never.join(", ")}.` : ""}`;

// Off (the CLIs' own size), a common size, or one typed ("350k").
function CompactWindow({
  kept,
  save,
}: {
  kept: number;
  save: (tokens: number) => void;
}) {
  const [other, setOther] = useState(false);
  const [text, setText] = useState("");
  const typed = other || (kept > 0 && !compactSizes.includes(kept));
  useEffect(() => {
    if (kept > 0 && !compactSizes.includes(kept)) {
      setText(`${kept / 1000}k`);
    }
  }, [kept]);
  // Not a size: marked, with what one is, so it isn't taken for saved.
  const [wrong, setWrong] = useState(false);
  const done = useCallback(() => {
    const size = tokens(text);
    setWrong(!!text.trim() && !size);
    if (size && size !== kept) {
      save(size);
    }
  }, [text, kept, save]);
  const type = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    setText(e.target.value);
    setWrong(false);
  }, []);
  const choose = useCallback(
    (chosen: number) => {
      setOther(chosen === -1);
      if (chosen !== -1) {
        save(chosen);
      }
    },
    [save]
  );
  return (
    // With its field, under the row's name on a phone: beside it, the name is cut to a few letters.
    <div
      className={`flex shrink-0 items-center gap-1.5 ${typed ? "max-md:basis-full max-md:justify-end max-md:pt-2" : ""}`}
    >
      {typed ? (
        <input
          aria-invalid={wrong}
          aria-label="Context size"
          autoFocus={other}
          className={`${field} aria-[invalid=true]:border-red h-11! w-24! rounded-lg! md:h-8!`}
          data-1p-ignore
          onBlur={done}
          onChange={type}
          onKeyDown={blurOnEnter}
          placeholder="350k"
          title={
            wrong
              ? "A whole number of tokens, such as 350k or 350000"
              : undefined
          }
          value={text}
        />
      ) : null}
      <Choice
        choices={[
          ["CLI's default", 0],
          ...compactSizes.map((s): [string, number] => [`${s / 1000}k`, s]),
          ["Other", -1],
        ]}
        label="Summarise conversations at"
        onChange={choose}
        value={typed ? -1 : kept}
      />
    </div>
  );
}

// When a command counts as stuck, and the ones Zero never stops: sent whole.
function Thresholds({
  kept,
  save,
  onClose,
}: {
  kept: Stuck;
  save: (stuck: Stuck) => void;
  onClose: () => void;
}) {
  const [stuck, setStuck] = useState(kept);
  const [never, setNever] = useState(kept.never.join(", "));
  const minutes = (values: number[], prefix = "") =>
    values.map((m): [string, number] => [`${prefix}${m} min`, m]);
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      save({
        ...stuck,
        never: never
          .split(",")
          .map((p) => p.trim())
          .filter(Boolean),
      });
      onClose();
    },
    [stuck, never, save, onClose]
  );
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  const setHung = useCallback(
    (hungMinutes: number) => setStuck((was) => ({ ...was, hungMinutes })),
    []
  );
  const setTimes = useCallback(
    (times: number) => setStuck((was) => ({ ...was, times })),
    []
  );
  const setFloor = useCallback(
    (floorMinutes: number) => setStuck((was) => ({ ...was, floorMinutes })),
    []
  );
  const typeNever = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setNever(e.target.value),
    []
  );
  const line = (title: string, detail: string, controlNode: ReactNode) => (
    <div className="flex items-center gap-3">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-sm font-medium">{title}</span>
        <span className="text-muted text-xs">{detail}</span>
      </div>
      {controlNode}
    </div>
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <DialogTitle>Stuck commands</DialogTitle>
          {line(
            "Hung after",
            "No output and no CPU for this long.",
            <Choice
              choices={minutes([1, 3, 5, 10, 15])}
              label="Hung after"
              onChange={setHung}
              value={stuck.hungMinutes}
            />
          )}
          {line(
            "Past its usual time",
            "How many times its usual time, and never sooner than the least.",
            <div className="flex gap-1">
              <Choice
                choices={[2, 3, 5, 10].map((t): [string, number] => [
                  `${t}×`,
                  t,
                ])}
                label="Times its usual time"
                onChange={setTimes}
                value={stuck.times}
              />
              <Choice
                choices={minutes([1, 3, 5, 10, 30], "at least ")}
                label="At least"
                onChange={setFloor}
                value={stuck.floorMinutes}
              />
            </div>
          )}
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Never stop commands containing
            <input
              className={field}
              data-1p-ignore
              onChange={typeNever}
              placeholder="migrate, deploy"
              value={never}
            />
          </label>
          <div className="flex justify-end gap-2">
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button className={primary} type="submit">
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
// As many rows as each list had the last time (kept in this browser; the rail keeps the workspaces' count too): what
// loads lands where the bones were.
const sampleWorkspaces = (n: number): Workspace[] =>
  Array.from({ length: n }, (_, i) => ({
    id: `sample-${i}`,
    name: i % 2 ? "Another workspace" : "A workspace",
  }));
const sampleProjects = (n: number): Project[] =>
  Array.from({ length: n }, (_, i) => ({
    name: "a-project",
    path: `~/Code/a-project-${i}`,
  }));

export function WorkspacesSettings() {
  const status = useZero((s) => s.status);
  const workspaces = useZero((s) => s.workspaces);
  const projects = useZero((s) => s.projects);
  const railBones = Number(useShape("workspaces", workspaces.length, "3"));
  const projectBones = Number(useShape("projects", projects?.length, "1"));
  const [error, setError] = useState<string | null>(null);
  const menu = useWorkspaceMenu(setError);
  // The projects' read refused: said, and no list drawn (not "None yet", which it doesn't know).
  const [noProjects, setNoProjects] = useState(false);
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    setNoProjects(false);
    zero.projectFolders().catch((e: Error) => {
      setNoProjects(true);
      return setError(`Zero couldn't list the projects: ${e.message}`);
    });
  }, [status]);
  // A project removed took its ⋯, and focus with it: on to the first project left, else to Add workspace.
  const run = useCallback(
    (what: string, work: Promise<unknown>) =>
      work.then(
        () => setError(null),
        (e: Error) => setError(`Zero couldn't ${what}: ${e.message}`)
      ),
    []
  );
  const removeProject = useCallback(
    (p: Project) =>
      run("remove it", zero.removeProjectFolder(p.path)).then(nextProject),
    [run]
  );
  return (
    <Frame error={error} title="Workspaces">
      <Skeleton
        data={status === "ready" || workspaces.length ? workspaces : null}
        label="Loading the workspaces"
        sample={sampleWorkspaces(railBones)}
      >
        {(listed) => (
          <Section
            accessory={
              <Link className={ghost} to="/workspaces/new">
                <Icon className="size-4" name="plus" />
                Add workspace
              </Link>
            }
            title="In the rail"
          >
            {listed.map((w) => {
              const items = menu.items(w);
              return (
                <RowMenu items={items} key={w.id}>
                  <li className="flex h-[60px] items-center gap-3 pr-2 pl-3 md:h-[52px]">
                    <WorkspaceMark selected={false} workspace={w} />
                    <span
                      className="min-w-0 flex-1 truncate text-[15px] font-medium md:text-sm"
                      title={w.name}
                    >
                      {w.name}
                    </span>
                    <DropdownMenu>
                      <DropdownMenuTrigger
                        aria-label={`More for ${w.name}`}
                        className={iconButton}
                      >
                        <Icon className="size-4" name="dots" />
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        {items}
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </li>
                </RowMenu>
              );
            })}
          </Section>
        )}
      </Skeleton>
      {!(noProjects && !projects) && (
        <Skeleton
          data={projects}
          label="Loading the projects"
          sample={sampleProjects(projectBones)}
        >
          {(listed) => (
            <Section title="Projects">
              {listed.map((p) => (
                <ProjectRow key={p.path} p={p} remove={removeProject} />
              ))}
              {!listed.length && (
                <EmptyState
                  detail="Add one in New task's folder pick."
                  row
                  title="No projects yet"
                />
              )}
            </Section>
          )}
        </Skeleton>
      )}
      {menu.dialogs}
    </Frame>
  );
}

const nextProject = () =>
  requestAnimationFrame(() =>
    (
      document.querySelector<HTMLElement>(
        "#projects button[aria-label^='More for']"
      ) ?? document.querySelector<HTMLElement>("#in-the-rail a")
    )?.focus()
  );

// A project New task offers: its name and folder, and its menu's Remove (the folder itself stays).
function ProjectLine({
  p,
  remove,
}: {
  p: Project;
  remove: (p: Project) => unknown;
}) {
  const removeIt = useCallback(() => remove(p), [remove, p]);
  const items = (
    <DropdownMenuItem onClick={removeIt} title="The folder itself stays">
      <Icon name="trash" />
      Remove from Zero
    </DropdownMenuItem>
  );
  return (
    <RowMenu items={items}>
      <li className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[15px] font-medium md:text-sm">
            {p.name}
          </span>
          <span
            className="text-muted truncate font-mono text-[13px] md:text-xs"
            title={p.path}
          >
            {p.path}
          </span>
        </div>
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${p.name}`}
            className={iconButton}
          >
            <Icon className="size-4" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      </li>
    </RowMenu>
  );
}
const ProjectRow = memo(ProjectLine);

// Connections: who each is connected as (never a token), read as its page opens.
function useConnections() {
  const status = useZero((s) => s.status);
  const integrations = useZero((s) => s.integrations);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(
    <T,>(what: string, work: Promise<T>) =>
      work.then(
        (v) => {
          setError(null);
          return v;
        },
        (e: Error) => {
          setError(`Zero couldn't ${what}: ${e.message}`);
        }
      ),
    []
  );
  const read = useCallback(() => {
    run("read the connections", zero.loadIntegrations());
  }, [run]);
  useEffect(() => {
    if (status === "ready") {
      read();
    }
  }, [status, read]);
  // Refused, with nothing read before: no bones for what isn't coming, and `retry` reads again.
  return {
    integrations,
    error,
    run,
    retry: error && !integrations ? read : undefined,
  };
}

// The card of a service not connected yet: what it's for, and how to connect it.
function ConnectCard({
  title,
  pitch,
  children,
}: {
  title: string;
  pitch: string;
  children: ReactNode;
}) {
  return (
    <EmptyState card detail={pitch} title={`Connect ${title}`}>
      {children}
    </EmptyState>
  );
}

// Whether agents may write through a connection, each write still the user's to approve. Changed while connected, the
// service needs a step of its own, said once.
function AgentWrites({
  setting: settingKey,
  title,
  after,
  service,
  connected,
}: {
  setting: "slackPosts" | "linearChanges";
  title: string;
  after: string;
  service: string;
  connected: boolean;
}) {
  const { settings, error, retry } = useSettings();
  const [told, setTold] = useState(false);
  // No error line of its own under the page's: a refusal goes to the Rail's (zero.fail), and no dialog follows it.
  const change = useCallback(
    (given: SettingsChange) =>
      outcome(
        zero.configure(given),
        "save it",
        (said) => said && zero.fail(said)
      ),
    []
  );
  const turnWrites = useCallback(
    (on: boolean) =>
      change({ [settingKey]: on }).then(
        (saved) => saved && connected && setTold(true)
      ),
    [change, settingKey, connected]
  );
  const toldChange = useCallback(
    (open: boolean) => !open && setTold(false),
    []
  );
  // The settings' read refused: said, with Try again, in place of a switch that can't say why it is off.
  if (retry) {
    return <Said error={error} retry={retry} />;
  }
  return (
    <Section title="Agents">
      <Row detail="Each needs your approval." title={title}>
        <Switch
          disabled={!settings}
          label={title}
          on={settings?.[settingKey] ?? false}
          onChange={turnWrites}
        />
      </Row>
      {told ? (
        <Dialog onOpenChange={toldChange} open>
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
      ) : null}
    </Section>
  );
}

export function GitHubSettings() {
  const { integrations, error, run, retry } = useConnections();
  const sample = useConnectionSample("github", integrations);
  const [checking, setChecking] = useState(false);
  const check = useCallback(() => {
    setChecking(true);
    run("check", zero.loadIntegrations()).finally(() => setChecking(false));
  }, [run]);
  return (
    <Frame error={error} retry={retry} title="GitHub">
      {!retry && (
        <Skeleton
          data={integrations}
          label="Loading the connection"
          sample={sample}
        >
          {(listed) =>
            listed.github ? (
              <Section title="Connection">
                <Row
                  detail="Through the GitHub CLI on Zero's machine, signed in as it already is."
                  title={`Connected as ${listed.github}`}
                />
              </Section>
            ) : (
              <ConnectCard
                pitch="Agents follow pull requests through the GitHub CLI: reviews, comments, CI and merges reach them between turns."
                title="GitHub"
              >
                <p className="mb-1 w-full text-[13px]">
                  Run{" "}
                  <code className="bg-well rounded px-1.5 py-0.5 font-mono text-[13px]">
                    gh auth login
                  </code>{" "}
                  in a terminal on Zero's machine.
                </p>
                <button
                  className={emptyAction}
                  disabled={checking}
                  onClick={check}
                  type="button"
                >
                  {checking ? "Checking…" : "Check again"}
                </button>
              </ConnectCard>
            )
          }
        </Skeleton>
      )}
      <OpenLinks service="github" setting="openGitHub" />
    </Frame>
  );
}

const disconnectLinear = () => zero.disconnectLinear();

export function LinearSettings() {
  const { integrations, error, run, retry } = useConnections();
  const sample = useConnectionSample("linear", integrations);
  // Linear's page, while it is open in another tab: its connection read again every two seconds until it's there, for
  // 5 minutes. The button opens the page again meanwhile: the browser may have blocked the tab (it opens after zerod's
  // answer, not on the click), or the user closed it.
  const [waiting, setWaiting] = useState<string | null>(null);
  const [disconnecting, setDisconnecting] = useState(false);
  useEffect(() => {
    if (!waiting || integrations?.linear) {
      return setWaiting(null);
    }
    const again = setInterval(
      () => zero.loadIntegrations().catch(() => undefined),
      2000
    );
    const enough = setTimeout(() => setWaiting(null), 5 * 60_000);
    return () => {
      clearInterval(again);
      return clearTimeout(enough);
    };
  }, [waiting, integrations?.linear]);
  const connect = useCallback(async () => {
    if (waiting) {
      return openTab(waiting);
    }
    const url = await run("connect Linear", zero.connectLinear());
    if (!url) {
      return;
    }
    openTab(url);
    setWaiting(url);
  }, [waiting, run]);
  const askDisconnect = useCallback(() => setDisconnecting(true), []);
  const stopDisconnecting = useCallback(() => setDisconnecting(false), []);
  return (
    <Frame error={error} retry={retry} title="Linear">
      {!retry && (
        <Skeleton
          data={integrations}
          label="Loading the connection"
          sample={sample}
        >
          {(listed) =>
            listed.linear ? (
              <Section title="Connection">
                <Row
                  detail="Kept on Zero's machine."
                  title={`Connected to ${listed.linear}`}
                />
              </Section>
            ) : (
              <ConnectCard
                pitch="Issue ids in messages open in Linear, and agents can follow an issue or one of its threads to hear its changes."
                title="Linear"
              >
                <button className={emptyAction} onClick={connect} type="button">
                  {waiting ? "Open Linear again" : "Connect"}
                </button>
                {/* Its line kept, so the card is as high before and while it waits. */}
                <p
                  className="text-muted min-h-[18px] w-full text-[13px] leading-[18px]"
                  role="status"
                >
                  {waiting ? "Waiting for you to finish in Linear…" : ""}
                </p>
              </ConnectCard>
            )
          }
        </Skeleton>
      )}
      <OpenLinks service="linear" setting="openLinear" />
      <AgentWrites
        after="Zero asks Linear for write access only while this is on. Disconnect Linear, then connect it again."
        connected={!!integrations?.linear}
        service="Linear"
        setting="linearChanges"
        title="Let agents make changes"
      />
      {integrations?.linear ? (
        <DangerRow
          action="Disconnect"
          detail="Issue ids stop opening in Linear, and agents stop hearing its changes."
          onClick={askDisconnect}
          title="Disconnect Linear"
        />
      ) : null}
      {disconnecting ? (
        <Confirm
          action="Disconnect"
          detail="Issue ids stop opening in Linear, and agents stop hearing its changes. To come back, connect it again."
          onClose={stopDisconnecting}
          run={disconnectLinear}
          title="Disconnect Linear?"
        />
      ) : null}
    </Frame>
  );
}

export function SlackSettings() {
  const { integrations, error, retry } = useConnections();
  const sample = useConnectionSample("slack", integrations);
  const [connecting, setConnecting] = useState(false);
  const [disconnecting, setDisconnecting] = useState<SlackTeam["team"] | null>(
    null
  );
  const openConnect = useCallback(() => setConnecting(true), []);
  const closeConnect = useCallback(() => setConnecting(false), []);
  const stopDisconnecting = useCallback(() => setDisconnecting(null), []);
  const runDisconnect = useCallback(
    () => disconnecting && zero.disconnectSlack(disconnecting.id),
    [disconnecting]
  );
  const connect = (
    <button className={emptyAction} onClick={openConnect} type="button">
      Connect
    </button>
  );
  return (
    <Frame error={error} retry={retry} title="Slack">
      {!retry && (
        <Skeleton
          data={integrations}
          label="Loading the connection"
          sample={sample}
        >
          {(listed) =>
            listed.slack.length ? (
              <Section
                accessory={
                  <button className={ghost} onClick={openConnect} type="button">
                    <Icon className="size-4" name="plus" />
                    Connect Slack
                  </button>
                }
                title="Workspaces"
              >
                {listed.slack.map(({ team }) => (
                  <SlackRow
                    disconnect={setDisconnecting}
                    key={team.id}
                    team={team}
                  />
                ))}
              </Section>
            ) : (
              <ConnectCard
                pitch="Channels and threads in messages open in Slack, and agents can follow them to hear replies."
                title="Slack"
              >
                {connect}
              </ConnectCard>
            )
          }
        </Skeleton>
      )}
      <OpenLinks service="slack" setting="openSlack" />
      <AgentWrites
        after="Zero's Slack app has chat:write only while this is on. In Slack, add or remove chat:write in the app's User Token Scopes, reinstall the app, then connect Slack again with the new token."
        connected={!!integrations?.slack.length}
        service="Slack"
        setting="slackPosts"
        title="Let agents post"
      />
      {connecting ? <SlackConnect onClose={closeConnect} /> : null}
      {disconnecting ? (
        <Confirm
          action="Disconnect"
          detail="Its #channels and message links stop opening in Slack, and agents stop hearing its replies. To come back, connect it again with its token."
          onClose={stopDisconnecting}
          run={runDisconnect}
          title={`Disconnect ${disconnecting.name}?`}
        />
      ) : null}
    </Frame>
  );
}

// A Slack workspace connected: its domain, and Disconnect.
function SlackRow({
  team,
  disconnect,
}: {
  team: SlackTeam["team"];
  disconnect: (team: SlackTeam["team"]) => void;
}) {
  const click = useCallback(() => disconnect(team), [disconnect, team]);
  return (
    <Row
      detail={`${team.domain}.slack.com: its #channels and message links open in Slack.`}
      title={team.name}
    >
      <button
        aria-label={`Disconnect ${team.name}`}
        className={control}
        onClick={click}
        type="button"
      >
        Disconnect
      </button>
    </Row>
  );
}

// Zero's Slack app made in the workspace from its manifest (Slack's page, filled in), then its user token pasted here:
// sent over zerod's own bridge only, kept on its machine, never shown again.
function SlackConnect({ onClose }: { onClose: () => void }) {
  const posts = useZero((s) => s.settings?.slackPosts ?? false);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const connect = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      setBusy(true);
      setError(null);
      try {
        await zero.connectSlack(token.trim());
        onClose();
      } catch (failure) {
        setError(failure instanceof Error ? failure.message : String(failure));
        setBusy(false);
      }
    },
    [token, onClose]
  );
  const openChange = useCallback(
    (open: boolean) => !(open || busy) && onClose(),
    [busy, onClose]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setToken(e.target.value),
    []
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent>
        <form className="flex flex-col gap-4" onSubmit={connect}>
          <div className="flex flex-col gap-1.5">
            <DialogTitle>Connect Slack</DialogTitle>
            <DialogDescription>
              Zero reads channels, messages and names, and posts only if you let
              agents. Each workspace gets Zero's own Slack app.
            </DialogDescription>
          </div>
          <div className="flex flex-col gap-1.5 text-sm">
            <span className="text-muted">
              1. Make Zero's app in the workspace: Create, then Install to
              Workspace.
            </span>
            <Anchor
              className={`self-start ${propertyLink}`}
              href={slackAppUrl(posts)}
            >
              Open Slack
              <Icon
                className="ml-0.5 inline size-3.5 align-[-2px]"
                name="arrow-up-right"
              />
            </Anchor>
          </div>
          <label className="flex flex-col gap-1.5 text-sm">
            <span className="text-muted">2. Paste its User OAuth Token.</span>
            <input
              autoComplete="off"
              autoFocus
              className={`${field} font-mono`}
              onChange={type}
              placeholder="xoxp-…"
              spellCheck={false}
              type="password"
              value={token}
            />
          </label>
          {error ? (
            <p className="text-red text-sm" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex justify-end gap-2">
            <DialogClose className={button} disabled={busy} type="button">
              Cancel
            </DialogClose>
            <button
              className={primary}
              disabled={busy || !token.trim()}
              type="submit"
            >
              Connect
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Asked first, from its own file (the first load carries it, Settings doesn't); its old home kept for the pages that
// import it from here.

// Where this service's links open on this device: the browser, or its app (lib/open-with). Not in the iPhone app,
// where iOS opens a service's links in its app already.
function OpenLinks({
  service,
  setting: id,
}: {
  service: Service;
  setting: SettingId;
}) {
  useOpenLinks();
  const choose = useCallback(
    (where: OpensIn) => setOpensIn(service, where),
    [service]
  );
  if (inApp) {
    return null;
  }
  return (
    <Section title="Links">
      <Row setting={id}>
        <Choice
          choices={[
            ["Browser", "browser"],
            [services[service].choice, "app"],
          ]}
          label={setting(id).title}
          onChange={choose}
          value={opensIn(service)}
        />
      </Row>
    </Section>
  );
}
