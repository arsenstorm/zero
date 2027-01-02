import { Link, useRouter, useRouterState } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type ComponentProps,
  type ComponentType,
  createContext,
  type FormEvent,
  type KeyboardEvent,
  lazy,
  memo,
  type ReactNode,
  Suspense,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { session } from "../lib/account";
import { haptic, inApp } from "../lib/app-shell";
import { openTab } from "../lib/links";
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
  keywordsOf,
  matches,
  pageLines,
  pageTitles,
  type SettingId,
  setting,
  slug,
} from "../lib/settings-index";
import { setSettingsQuery, useSettingsQuery } from "../lib/settings-query";
import { useCount, useShape } from "../lib/shape";
import { type Project, useZero, type Workspace, zero } from "../lib/zero";
import { accountPage, useAccountServed } from "./account-card";
import { Confirm } from "./confirm";
import { EmptyState } from "./empty-state";
import { GitSection } from "./git-settings";
import { NotificationsSection } from "./notification-settings";
import { PhoneBar } from "./phone-bar";
import { Dot, useSignedOut } from "./rail";
import { SideColumn } from "./side-column";
import { LinkLine } from "./sidebar";
import { Anchor } from "./ui/anchor";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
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
  fieldLabel,
  ghost,
  group,
  iconButton,
  primary,
  propertyLink,
  rowDetail,
  rowName,
  rowText,
  searchInput,
  settingRow,
  tag,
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

// Settings' pages, each named by what it's for: what's yours, then what agents use, then
// what's kept and repair. Each setting is on one page alone (build-dev/web/settings-audit.md). The Zero account is the
// line over them.
// No line under a page's name in the sidebar or the phone's list (the user, 2026-12-09): the name alone. The lines stay
// in settings-index for the search.
const page = (to: keyof typeof pageTitles, icon: IconName) => ({
  to,
  title: pageTitles[to],
  line: "",
  icon,
});
export const groups = [
  {
    title: "You",
    pages: [
      page("/settings/general", "gear"),
      page("/settings/notifications", "inbox"),
      page("/settings/devices", "mobile"),
    ],
  },
  {
    title: "Agents",
    pages: [
      page("/settings/agents", "robot"),
      page("/settings/machines", "monitor"),
      page("/settings/browsers", "globe"),
      page("/settings/apps", "plug"),
      page("/settings/tools", "layers"),
      page("/settings/commands", "terminal"),
      page("/settings/projects", "folder"),
    ],
  },
  {
    title: "",
    pages: [
      page("/settings/disk", "server"),
      page("/settings/advanced", "sliders"),
    ],
  },
];
export const firstPage = groups[0].pages[0].to;

// A page's icon, the same in the sidebar and the phone's list: 18 px in a 20 px box, as the sidebar's rows.
function PageIcon({ icon }: { icon: IconName }) {
  return <Icon className="mx-px size-[18px] shrink-0" name={icon} />;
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
  return served ? (line ?? pageLines[accountPage.to]) : null;
}

// What the search shows, fetched as its field takes focus, so the first letter typed finds it here.
const loadSearch = () => import("./settings-search");

// The search's field, the sidebar's and the phone list's, as the pads' sidebar has it: Esc or × clears it. What it
// finds shows in the page's place, live (lib/settings-query.ts).
export function SettingsSearch() {
  const query = useSettingsQuery();
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setSettingsQuery(e.target.value),
    []
  );
  const key = useCallback((e: KeyboardEvent) => {
    if (e.key === "Escape") {
      setSettingsQuery("");
    }
  }, []);
  const clear = useCallback(() => setSettingsQuery(""), []);
  return (
    <label className="border-border-strong text-faint flex h-9 min-w-0 flex-1 items-center gap-2 rounded-full border px-3">
      <Icon className="size-[18px] shrink-0" name="magnifier" />
      <input
        aria-label="Search settings"
        autoComplete="off"
        className={searchInput}
        data-1p-ignore
        onChange={type}
        onFocus={loadSearch}
        onKeyDown={key}
        placeholder="Search"
        spellCheck={false}
        type="search"
        value={query}
      />
      {query ? (
        <button
          aria-label="Clear"
          className="text-faint hover:text-ink flex size-5 items-center justify-center rounded-full"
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

// A page's place in the sidebar: its name (the account's has the e-mail under it).
const clearQuery = () => setSettingsQuery("");
function PageItem({
  to,
  title,
  line,
  icon,
  on,
  dot,
}: {
  to: string;
  title: string;
  line: string;
  icon: IconName;
  on: boolean;
  dot?: boolean;
}) {
  return (
    <SidebarMenuItem>
      <SidebarMenuButton
        className={line ? "h-auto min-h-9 items-center py-1.5" : undefined}
        isActive={on}
        onClick={clearQuery}
        render={<Link to={to} />}
        tooltip={title}
      >
        <span className="relative flex">
          <PageIcon icon={icon} />
          {dot ? (
            <Dot className="-top-1 -right-1" edge="border-sidebar" />
          ) : null}
        </span>
        <span className="flex min-w-0 flex-col">
          <span className="truncate">{title}</span>
          {line ? (
            <span className="text-muted truncate text-xs font-normal">
              {line}
            </span>
          ) : null}
        </span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
}

// Settings' own sidebar (as the Inbox has its own), in the rail's place too: Back to tasks, the search, the account,
// then the pages by group (the last group, Disk space and Advanced, unnamed, 16 px apart).
export function SettingsSidebar() {
  const path = useRouterState({ select: (s) => s.location.pathname });
  const query = useSettingsQuery();
  const openOnPress = useOpenOnPress();
  const account = useAccountLine();
  // A login signed out: Agents takes the rail's dot, where it's signed in again.
  const signedOut = useSignedOut();
  const on = (to: string) => !query.trim() && path === to;
  return (
    <SideColumn label="Settings">
      <SidebarHeader className="px-1.5">
        <SidebarMenuButton
          className="text-ink flex-1"
          render={<Link to="/" />}
          tooltip="Back to tasks"
        >
          <PageIcon icon="arrow-left" />
          <span className="truncate">Back to tasks</span>
        </SidebarMenuButton>
        {/* As the tasks' and the Inbox's sidebars: said here while the link to the machine is down. */}
        <LinkLine />
      </SidebarHeader>
      <div className="icons:hidden flex px-2 pb-2.5">
        <SettingsSearch />
      </div>
      {account !== null && (
        <SidebarGroup>
          <SidebarMenu onPointerDown={openOnPress}>
            <PageItem
              icon="circle-user"
              line={account}
              on={on(accountPage.to)}
              title={pageTitles[accountPage.to]}
              to={accountPage.to}
            />
          </SidebarMenu>
        </SidebarGroup>
      )}
      {groups.map((g, i) => (
        <SidebarGroup
          className={g.title ? undefined : "mt-4"}
          key={g.title || i}
        >
          {g.title ? <SidebarGroupLabel>{g.title}</SidebarGroupLabel> : null}
          <SidebarMenu onPointerDown={openOnPress}>
            {g.pages.map((p) => (
              <PageItem
                dot={signedOut && p.to === "/settings/agents"}
                key={p.to}
                on={on(p.to)}
                {...p}
              />
            ))}
          </SidebarMenu>
        </SidebarGroup>
      ))}
    </SideColumn>
  );
}

// What the search finds, under the phone list's field (settings-search.tsx).
const Found = lazy(() =>
  import("./settings-search").then((m) => ({ default: m.Found }))
);

// On a phone, Settings is this list (its sidebar's place): the search, the account, the pages; while the search holds
// words, what it finds in their place.
export function SettingsList({ notice }: { notice?: string }) {
  const account = useAccountLine();
  const query = useSettingsQuery();
  return (
    <Frame back={{ to: "/", label: "Tasks" }} title="Settings">
      {/* One column, the redesign's: the search, then the pages 1 px apart, a group's name 12 px over its own. */}
      <div className="flex flex-col gap-3">
        {notice ? <p className="text-muted text-sm">{notice}</p> : null}
        <div className="flex">
          <SettingsSearch />
        </div>
        {query.trim() ? (
          <Suspense fallback={null}>
            <Found />
          </Suspense>
        ) : (
          <div className="flex flex-col gap-px">
            {account !== null && (
              <ul>
                <PageLink
                  icon="circle-user"
                  line={account}
                  title={pageTitles[accountPage.to]}
                  to={accountPage.to}
                />
              </ul>
            )}
            {groups.map((g, i) => (
              <section
                aria-label={g.title || undefined}
                className={g.title ? "" : "pt-3"}
                key={g.title || i}
              >
                {g.title ? (
                  <h2 className="text-muted pt-3 pb-1 pl-3 text-sm leading-[18px] font-medium">
                    {g.title}
                  </h2>
                ) : null}
                <ul className="flex flex-col gap-px">
                  {g.pages.map((p) => (
                    <PageLink key={p.to} {...p} />
                  ))}
                </ul>
              </section>
            ))}
          </div>
        )}
      </div>
    </Frame>
  );
}

// A page in the phone's list: its name and the way in (the account's has the e-mail under it).
function PageLink({
  to,
  title,
  line,
  icon,
}: {
  to: string;
  title: string;
  line: string;
  icon: IconName;
}) {
  return (
    <li>
      <Link
        className="active:bg-hover flex min-h-11 items-center gap-3 rounded-xl px-3 py-1.5"
        to={to}
      >
        <PageIcon icon={icon} />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate text-base leading-[22px]">{title}</span>
          {line ? (
            <span className="text-faint truncate text-sm">{line}</span>
          ) : null}
        </span>
        <Icon className="text-faint size-3" name="chevron-right" />
      </Link>
    </li>
  );
}

// A page: its title (on a phone, back to Settings' list), and an error said once at its top.
// What a page says once: its error, and where a read was refused, the way to make it again.
export function Said({
  error,
  retry,
  action = "Try again",
}: {
  error?: string | null;
  retry?: () => void;
  action?: string;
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
        {action}
      </button>
    </div>
  );
}

// A page drawn inside another: Apps holds GitHub's, Linear's and Slack's pages, Disk space Storage's and Worktrees',
// and Settings' search every page. Its Frame is then a part of that page under its own title (`depth` deep), its
// sections' anchors take its title first (`prefix`, so Apps' three Connections stay apart), and while `query` holds
// words, only what matches stays (styles.css .filtering).
export interface Part {
  depth: number;
  path: string;
  prefix?: boolean;
  query: string;
  title: string;
}
export const PartOf = createContext<Part | null>(null);
// The title of the section a row is in: found by the search with it.
const InSection = createContext("");
const found = (part: Part | null, fields: (string | undefined)[]) =>
  !!part?.query.trim() &&
  matches(
    part.query,
    fields.filter((f): f is string => !!f)
  );

// A page's title drawn as a part of another. The search names each page it found in, quietly over its sections, a way
// to it: that h2 stands alone, as the search's filter (styles.css) keeps a part's h2 and sections only. Otherwise (Disk
// space's two parts) its sections say what they are, so its title is for screen readers, unless it has actions. Apps'
// parts keep theirs: their rows run on.
function PartHead({
  part,
  title,
  actions,
}: {
  part: Part;
  title: string;
  actions?: ReactNode;
}) {
  const lit = useLit(slug(title));
  if (part.query.trim() && !part.depth) {
    return (
      <h2 className="text-faint -mb-4 text-sm leading-5 font-medium md:-mb-6">
        <Link className="hover:text-ink" to={part.path}>
          {title}
        </Link>
      </h2>
    );
  }
  return (
    <div
      className={`flex items-center justify-between gap-3 ${part.prefix ? "min-h-9 pb-3" : ""} ${part.prefix || actions ? "" : "sr-only"}`}
    >
      <h2
        className={`${part.depth ? "text-base leading-6" : "text-xl leading-7"} font-medium ${lit ? "lit" : ""}`}
      >
        {title}
      </h2>
      {actions}
    </div>
  );
}

// `retry`: the page's read was refused and it has nothing to show; Try again makes it again.
// `actions`: on a wider screen, at the end of the page's heading line (a section's own, when it is untitled).
export function Frame({
  title,
  error,
  retry,
  back,
  actions,
  children,
}: {
  title: string;
  error?: string | null;
  retry?: () => void;
  back?: { to: string; label: string };
  actions?: ReactNode;
  children: ReactNode;
}) {
  const part = useContext(PartOf);
  if (part) {
    return (
      <div
        className={`flex scroll-mt-6 flex-col not-first:mt-10 ${part.prefix ? "" : "gap-8 md:gap-10"}`}
        data-match={found(part, [part.title, title]) || undefined}
        data-part
        id={slug(title)}
      >
        <PartHead actions={actions} part={part} title={title} />
        <Said error={error} retry={retry} />
        {children}
      </div>
    );
  }
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        back={back ?? { to: "/settings", label: "Settings" }}
        title={title}
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[800px] flex-col gap-8 px-4 pt-3 pb-10 md:gap-10 md:pt-7">
          {/* The page's title over the line that says what it holds (a phone's bar says the title, so it's a desk's). */}
          <div className="flex min-w-0 items-start gap-4 max-md:hidden md:-mb-1">
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
              <h1 className="truncate text-2xl leading-[29px] font-normal">
                {title}
              </h1>
              {lineOf(title) ? (
                <p className="text-muted text-base text-pretty">
                  {lineOf(title)}
                </p>
              ) : null}
            </div>
            {actions}
          </div>
          <Said error={error} retry={retry} />
          {children}
        </div>
      </div>
    </div>
  );
}

// A section's rows: one card (look's group).
export const rows = group;
// A section's heading over its rows: its title 16/24 500, an action (Add) at its end, 12 px over the first row.
export const heading = "flex min-h-9 items-center justify-between gap-3 pb-3";
export const headingText = "text-base font-medium";

// The line under a page's title: settings-index's, found by the page's title.
const lineOf = (title: string) => {
  const to = Object.keys(pageTitles).find(
    (k) => pageTitles[k as keyof typeof pageTitles] === title
  );
  return to ? pageLines[to] : undefined;
};

// Whether the page's address points at this anchor (a search result opened): lit for a moment, scrolled to. Rows
// render outside a router too (a test's string), where nothing is lit.
// `also`: the anchors of rows this one stands in for while they aren't drawn (a section, for a row a switch hides).
export function useLit(anchor: string | undefined, also?: string[]) {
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
// `untitled`: a section named as its page: its heading would say the page's name again, so it has none (the title
// still names it for search and screen readers); its `accessory` is drawn on a phone only, where the page's heading
// line, which has it then (Frame's `actions`), isn't.
export function Section({
  title,
  accessory,
  hides,
  untitled,
  note,
  children,
}: {
  title: string;
  accessory?: ReactNode;
  hides?: string[];
  untitled?: boolean;
  // A line under the rows that holds for all of them ("These apply to this browser only."), said once.
  note?: string;
  children: ReactNode;
}) {
  const part = useContext(PartOf);
  const anchor = slug(part?.prefix ? `${part.title} ${title}` : title);
  const lit = useLit(anchor, hides?.map(slug));
  // In an app's part (Apps), its rows run on under the app's name: the section's own name is for the search and
  // screen readers only, unless it has an action to show.
  const flat = !!part?.prefix && !accessory;
  let head: ReactNode = (
    <div className={`${heading} ${lit ? "lit" : ""}`}>
      <h2 className={headingText}>{title}</h2>
      {accessory}
    </div>
  );
  if (flat) {
    head = <h2 className="sr-only">{title}</h2>;
  } else if (untitled) {
    head = accessory && (
      <div className="flex justify-end pb-3 md:hidden">{accessory}</div>
    );
  }
  return (
    <section
      aria-label={title}
      className="flex scroll-mt-6 flex-col"
      data-match={found(part, [title, ...keywordsOf(title)]) || undefined}
      id={anchor}
    >
      {head}
      {/* Untitled, its first row has no hairline: the page's title is over it. */}
      <ul
        aria-label={title}
        className={`${rows} ${untitled ? "[&>li:first-child]:border-t-0" : ""}`}
      >
        <InSection.Provider value={title}>{children}</InSection.Provider>
      </ul>
      {note ? <p className="text-muted pt-2 text-[13px]">{note}</p> : null}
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
  const part = useContext(PartOf);
  const section = useContext(InSection);
  const match = found(part, [
    typeof name === "string" ? name : undefined,
    typeof line === "string" ? line : undefined,
    section,
    ...(id ? keywordsOf(id) : []),
  ]);
  return (
    <li
      {...rest}
      className={`flex min-h-[52px] scroll-mt-6 flex-wrap items-center gap-x-4 gap-y-2 py-3 ${lit ? "lit" : ""}`}
      data-match={match || undefined}
      id={anchor}
    >
      <div className={rowText}>
        {/* Whole on a phone, on two lines if it must: cut there, a setting's name is a few letters and "…". */}
        <span
          className={`${rowName} text-pretty max-md:wrap-anywhere md:truncate`}
        >
          {name}
        </span>
        {line ? (
          <span className={`${rowDetail} leading-5 text-pretty`}>{line}</span>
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
  placeholder,
  clears = false,
}: {
  value: string;
  label: string;
  save: (name: string) => void;
  done: () => void;
  max?: number;
  placeholder?: string;
  // An empty field saves too (it clears the value).
  clears?: boolean;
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
      if (keep && (clears || name.trim()) && name.trim() !== value) {
        save(name.trim());
      }
      done();
    },
    [name, value, save, done, clears]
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
      placeholder={placeholder}
      ref={input}
      value={name}
    />
  );
}

// The redesign's switch: 32 by 20, off a 10 % ink track, on the accent blue, a white 16 px knob.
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
      className="bg-chip aria-checked:bg-accent relative h-5 w-8 shrink-0 rounded-full transition-colors duration-150 after:absolute after:-inset-x-1.5 after:-inset-y-3 disabled:opacity-40 md:after:hidden"
      disabled={disabled}
      onClick={flip}
      role="switch"
      title={title}
      type="button"
    >
      <span
        className={`absolute top-0.5 left-0.5 size-4 rounded-full bg-white shadow-[0_1px_2px_rgb(0_0_0/0.2)] transition-transform duration-150 ${on ? "translate-x-3" : ""}`}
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
      className={`${field} h-9! w-36! shrink-0 font-mono md:w-64! md:text-[13px]!`}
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
export function NotificationsSettings() {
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
    <Frame error={error} retry={retry} title="Notifications">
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
                  label="Time to undo an answer"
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

function Agents({
  settings,
  change,
}: {
  settings: ZeroSettings;
  change: (given: SettingsChange) => Promise<boolean>;
}) {
  const [thresholds, setThresholds] = useState(false);
  const stuck = stuckOf(settings);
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
  return (
    <div className="flex flex-col gap-8">
      <Section title="How agents work">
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
        <Row
          detail={stuck.when === "never" ? undefined : thresholdsLine(stuck)}
          setting="stuckCommands"
        >
          {/* Its own line on a phone, so the line above keeps its width. */}
          <span className="flex shrink-0 items-center justify-end gap-3 max-md:basis-full max-md:pt-1.5">
            {stuck.when !== "never" && (
              <button
                className={control}
                onClick={openThresholds}
                type="button"
              >
                Change
              </button>
            )}
            <Choice
              choices={stuckWhen}
              label="Stuck commands"
              onChange={saveWhen}
              value={stuck.when}
            />
          </span>
        </Row>
      </Section>
      <GitSection change={change} settings={settings} />
      {thresholds ? (
        <Thresholds kept={stuck} onClose={closeThresholds} save={saveStuck} />
      ) : null}
    </div>
  );
}

// Settings › Advanced's agent rows: what agents do that few change.
export function AgentInternals({
  settings,
  change,
}: {
  settings: ZeroSettings;
  change: (given: SettingsChange) => Promise<boolean>;
}) {
  const missing = (settings.buildCacheTools ?? []).filter((t) => !t.found);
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
    <Section note="Changes apply when a task next starts." title="Agents">
      <Row setting="subagents">
        <Switch
          label="Let agents use hidden subagents"
          on={settings.subagents ?? false}
          onChange={saveSubagents}
        />
      </Row>
      <Row setting="compactWindow">
        <CompactWindow kept={settings.compactWindow ?? 0} save={saveCompact} />
      </Row>
      <Row setting="buildCache">
        {missing.map((t) => (
          <span
            className={`${tag} text-orange shrink-0`}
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
          label="Folder command"
          placeholder="Command"
          save={savePlaces}
        />
      </Row>
    </Section>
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
          ["Agent's default", 0],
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
      <div className={rowText}>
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
          <DialogTitle>What counts as stuck</DialogTitle>
          {line(
            "No activity for",
            "No output and no CPU use for this long.",
            <Choice
              choices={minutes([1, 3, 5, 10, 15])}
              label="No activity for"
              onChange={setHung}
              value={stuck.hungMinutes}
            />
          )}
          {line(
            "Slower than usual",
            "This many times its usual time, and at least this long.",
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
          <label className={fieldLabel}>
            Never stop commands that contain
            <input
              className={field}
              data-1p-ignore
              onChange={typeNever}
              placeholder="migrate, deploy"
              value={never}
            />
          </label>
          <DialogFooter>
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button className={primary} type="submit">
              Save
            </button>
          </DialogFooter>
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

export function ProjectsSettings() {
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
    <Frame error={error} title="Projects">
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
            title="Workspaces"
          >
            {listed.map((w) => {
              const items = menu.items(w);
              return (
                <RowMenu items={items} key={w.id}>
                  <li className={`${settingRow} pr-2 pl-3`}>
                    <WorkspaceMark selected={false} workspace={w} />
                    <span
                      className="min-w-0 flex-1 truncate text-base font-medium md:text-sm"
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
                  detail="Pick a folder in New task to add one."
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
      <li className={settingRow}>
        <Icon
          className="text-muted mx-[3px] size-[18px] shrink-0"
          name="folder"
        />
        <div className={rowText}>
          <span className={`${rowName} truncate`}>{p.name}</span>
          <span className={`${rowDetail} truncate`} title={p.path}>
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

// The row of a service not connected yet: what it's for, and how to connect it (its action at the end; a line that
// says more, `w-full`, goes under the row's words).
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
    <ul className={rows}>
      <li className="flex min-h-[52px] flex-wrap items-center gap-x-4 gap-y-2 py-3 [&>p]:order-last">
        <div className={rowText}>
          <span className={rowName}>Connect {title}</span>
          <span className={`${rowDetail} text-pretty`}>{pitch}</span>
        </div>
        {children}
      </li>
    </ul>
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
      <Row
        setting={settingKey === "slackPosts" ? "slackPosts" : "linearWrites"}
        title={title}
      >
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
                  detail="Uses GitHub CLI's sign-in on Zero's machine."
                  title={`Connected as ${listed.github}`}
                />
              </Section>
            ) : (
              <ConnectCard
                pitch="Agents follow pull requests through the GitHub CLI: reviews, comments, CI and merges reach them between turns."
                title="GitHub"
              >
                <p className="text-muted w-full text-sm">
                  Run{" "}
                  <code className="bg-code rounded-md px-1.5 py-0.5 font-mono text-[13px]">
                    gh auth login
                  </code>{" "}
                  in a terminal on Zero's machine.
                </p>
                <button
                  className={button}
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
                <Row title={`Connected to ${listed.linear}`} />
              </Section>
            ) : (
              <ConnectCard
                pitch="Issue ids in messages open in Linear, and agents can follow an issue or one of its threads to hear its changes."
                title="Linear"
              >
                <button className={primary} onClick={connect} type="button">
                  {waiting ? "Open Linear again" : "Connect"}
                </button>
                {/* Its line kept, so the card is as high before and while it waits. */}
                <p
                  className="text-muted min-h-5 w-full text-sm leading-5"
                  role="status"
                >
                  {waiting ? "Waiting for you to finish in Linear…" : ""}
                </p>
              </ConnectCard>
            )
          }
        </Skeleton>
      )}
      <AgentWrites
        after="Zero asks Linear for write access only while this is on. To apply it, disconnect Linear and connect it again."
        connected={!!integrations?.linear}
        service="Linear"
        setting="linearChanges"
        title="Let agents make changes"
      />
      <OpenLinks service="linear" setting="openLinear" />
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
    <button className={primary} onClick={openConnect} type="button">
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
                title="Connected workspaces"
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
      <AgentWrites
        after="To change this, add or remove chat:write in your Slack app's User Token Scopes. Reinstall the app, then connect Slack again with the new token."
        connected={!!integrations?.slack.length}
        service="Slack"
        setting="slackPosts"
        title="Let agents post"
      />
      <OpenLinks service="slack" setting="openSlack" />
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

// Pages drawn as the parts of one (Apps, Disk space), one under the other, each under its own title; inside the
// search, a level deeper.
export function Parts({
  path,
  parts,
  prefix,
}: {
  path: string;
  parts: [title: string, Page: ComponentType][];
  prefix?: boolean;
}) {
  const outer = useContext(PartOf);
  return parts.map(([title, Page]) => (
    <PartOf.Provider
      key={title}
      value={{
        depth: outer ? outer.depth + 1 : 0,
        path,
        prefix,
        query: outer?.query ?? "",
        title,
      }}
    >
      <Page />
    </PartOf.Provider>
  ));
}

// Settings › Apps: GitHub's, Linear's and Slack's pages, each with its connection, where its links open and what
// agents may do there. Their sections' anchors take the app's name first (#github-connection).
export function AppsSettings() {
  return (
    <Frame title="Apps">
      <Parts
        parts={[
          ["GitHub", GitHubSettings],
          ["Linear", LinearSettings],
          ["Slack", SlackSettings],
        ]}
        path="/settings/apps"
        prefix
      />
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
          <DialogFooter>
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
          </DialogFooter>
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
