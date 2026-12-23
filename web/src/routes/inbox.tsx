import { createFileRoute, Link } from "@tanstack/react-router";
import {
  type ReactElement,
  type ReactNode,
  useCallback,
  useState,
} from "react";
import { One } from "../components/ask-card";
import { PhoneBar } from "../components/phone-bar";
import { TaskLinkItems, TaskLinkMenu } from "../components/task-menu";
import { RowMenu } from "../components/ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "../components/ui/dropdown-menu";
import { Icon } from "../components/ui/icon";
import { Page } from "../components/ui/page";
import { Skeleton, useRead } from "../components/ui/skeleton";
import { ListEmpty, ListHead, listColumn } from "../components/view";
import { askIcon, ended } from "../lib/inbox";
import { askTitle } from "../lib/linear-write";
import { machineName, onMac, useMacNames } from "../lib/network";
import { plain } from "../lib/plain";
import { answered } from "../lib/rail";
import { taskTo } from "../lib/task-url";
import { stamp } from "../lib/words";
import {
  type Ask,
  askTask,
  errorText,
  inInbox,
  taskName,
  useZero,
  zero,
} from "../lib/zero";

// Which of the inbox's lists: what waits on the user, or what they answered. `ask`: the one open first (the iPhone
// app's notification tapped).
interface Search {
  ask?: string;
  show?: "answered";
}

export const Route = createFileRoute("/inbox")({
  component: InboxPage,
  validateSearch: (s: Record<string, unknown>): Search => ({
    ...(s.show === "answered" && { show: "answered" as const }),
    ...(typeof s.ask === "string" && { ask: s.ask }),
  }),
});

// A row (the redesign's InboxRow): the ask's kind, the ask over the task that asks and its Mac, the time at the right;
// 56 px, radius 12, a fill under the pointer, where its ⋯ takes the time's place. No lines between rows.
const row =
  "relative flex min-h-14 w-full items-center gap-3 rounded-xl py-2 pr-2 pl-3 text-left transition-colors duration-150 group-hover/row:bg-hover active:bg-hover group-has-data-popup-open/row:bg-hover";

// Every task's open asks in one place, as the Mac's Inbox: the first opened to answer in place (until another is
// picked), the rest folded to their lines. Answered, it leaves and the next one opens. Its chips pick the list.
function InboxPage() {
  const search = Route.useSearch();
  const ran = useZero((s) => s.ran);
  const all = useZero((s) => s.asks);
  const rows = useZero((s) => s.rows);
  const read = useRead();
  const tasks = useZero((s) => s.tasks);
  const devices = useMacNames();
  const [picked, setPicked] = useState<string | null>(null);
  const name = (ask: Ask) =>
    taskName(askTask(ask) ?? "", rows, tasks, ask.agent.label ?? "");
  const line = (ask: Ask) => ({
    name: plain(name(ask)),
    mac: ask.device ? machineName(ask.device, devices) : null,
  });
  const waiting = all.filter((a) => inInbox(a, ran));

  if (search.show === "answered") {
    const done = answered(all);
    return (
      <InboxShell count={waiting.length} show="answered">
        {done.length > 0 ? (
          <section aria-label="Answered" className={list}>
            {done.map((ask) => (
              <AskRow ask={ask} key={ask.id} remove>
                <Line
                  ask={ask}
                  at={ask.answeredAt ?? ask.createdAt}
                  end={ended(ask)}
                  {...line(ask)}
                />
              </AskRow>
            ))}
          </section>
        ) : (
          <Nothing
            detail="What you answer or approve shows here."
            read={read}
            title="Nothing answered yet"
          />
        )}
      </InboxShell>
    );
  }

  const open =
    waiting.find((a) => a.id === (picked ?? search.ask)) ?? waiting[0];
  return (
    <InboxShell count={waiting.length}>
      {waiting.length ? (
        <section aria-label="Waiting on you" className={list}>
          {waiting.map((ask) =>
            ask === open ? (
              <div
                className="ask-card border-border bg-elevated shadow-composer mb-1 overflow-hidden rounded-[20px] border dark:shadow-none"
                key={ask.id}
              >
                <One
                  ask={ask}
                  task={plain(onMac(name(ask), ask.device, devices))}
                />
              </div>
            ) : (
              <AskRow ask={ask} key={ask.id} pick={setPicked}>
                <Line ask={ask} at={ask.createdAt} {...line(ask)} />
              </AskRow>
            )
          )}
        </section>
      ) : (
        <Nothing
          detail="Agents' questions and approvals land here."
          read={read}
          title="You're all caught up"
        />
      )}
    </InboxShell>
  );
}

// The list: on a desk its rows' fills reach 12 px past the column, so their words line up with the head's.
const list = "flex flex-col gap-0.5 md:-mx-3";

// A row's words: its kind, the ask (a command in mono, at the size of the others) and how it ended (`end`, answered),
// the task that asks and its Mac, and when.
function Line({
  ask,
  at,
  end,
  name,
  mac,
}: {
  ask: Ask;
  at?: string | null;
  end?: string | null;
  name: string;
  mac: string | null;
}) {
  const command = ask.kind === "run" && ask.command;
  return (
    <>
      <span className="flex size-5 shrink-0 items-center justify-center">
        <Icon className="text-muted size-[18px]" name={askIcon(ask)} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex min-w-0 items-center gap-2">
          {command ? (
            <span className="truncate font-mono text-[13px] leading-5">
              {command.split("\n")[0]}
            </span>
          ) : (
            <span className="truncate text-base leading-5 md:text-sm">
              {plain(askTitle(ask))}
            </span>
          )}
          {end ? (
            <span
              className="bg-chip text-muted shrink-0 rounded-full px-2 py-0.5 text-xs whitespace-nowrap"
              title={ask.approvedBy ? (ask.answer ?? undefined) : undefined}
            >
              {end}
            </span>
          ) : null}
        </span>
        <span className="text-faint truncate text-sm leading-5">
          {name}
          {mac ? ` · ${mac}` : ""}
        </span>
      </span>
      <span className="text-faint shrink-0 pr-1 text-xs whitespace-nowrap tabular-nums group-has-data-popup-open/row:opacity-0 group-hover/row:group-has-[[aria-haspopup]]/row:opacity-0 pointer-coarse:mr-9 pointer-coarse:opacity-100!">
        {at ? stamp(Date.parse(at)) : ""}
      </span>
    </>
  );
}

// An ask's row: a click opens it in its place while it waits, its task once answered (or the row alone when it has
// none). Its task's Open task and Copy link on a right-click and on its ⋯; answered, Remove from Inbox too (the Mac's
// Delete on a finished card), gone at once.
function AskRow({
  ask,
  pick,
  remove = false,
  children,
}: {
  ask: Ask;
  pick?: (id: string) => void;
  remove?: boolean;
  children: ReactNode;
}) {
  const task = askTask(ask);
  const openIt = useCallback(() => pick?.(ask.id), [pick, ask.id]);
  const dismiss = useCallback(
    () =>
      zero
        .call("dismiss", { ask: ask.id })
        .catch((e) => zero.fail(`Zero couldn't remove it: ${errorText(e)}`)),
    [ask.id]
  );
  const off = remove ? (
    <DropdownMenuItem onClick={dismiss}>
      <Icon name="xmark" />
      Remove from Inbox
    </DropdownMenuItem>
  ) : null;
  let body: ReactElement;
  if (pick) {
    body = (
      <button className={row} onClick={openIt} type="button">
        {children}
      </button>
    );
  } else if (task) {
    body = (
      <Link className={row} {...taskTo(task)}>
        {children}
      </Link>
    );
  } else {
    body = <div className={row}>{children}</div>;
  }
  let items: ReactNode = off;
  if (task) {
    items = <TaskLinkItems id={task} more={off} />;
  }
  const inner = (
    <div className="group/row relative">
      {body}
      {items ? (
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${ask.title}`}
            className="text-muted hover:text-ink absolute top-1/2 right-2 flex size-8 -translate-y-1/2 items-center justify-center rounded-full opacity-0 transition-opacity duration-150 group-hover/row:opacity-100 focus-visible:opacity-100 data-popup-open:opacity-100 pointer-coarse:opacity-100"
          >
            <Icon className="size-[18px]" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      ) : null}
    </div>
  );
  if (task) {
    return (
      <TaskLinkMenu id={task} more={off}>
        {inner}
      </TaskLinkMenu>
    );
  }
  return off ? <RowMenu items={off}>{inner}</RowMenu> : inner;
}

// The page around either list: its head on a desk (the phone's bar says Inbox), then its two chips.
function InboxShell({
  show,
  count,
  children,
}: {
  show?: "answered";
  count: number;
  children: ReactNode;
}) {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Inbox" />
      <Page className={`${listColumn} md:pt-16`} width="list">
        <ListHead
          subtitle="What agents ask you, from every task and machine."
          title="Inbox"
        />
        <nav aria-label="Lists" className="flex shrink-0 gap-1 pb-3 md:pt-5">
          <Chip current={!show} search={{}}>
            Waiting on you
            {count ? (
              <span className="text-faint text-xs font-normal tabular-nums">
                {count}
              </span>
            ) : null}
          </Chip>
          <Chip current={show === "answered"} search={{ show: "answered" }}>
            Answered
          </Chip>
        </nav>
        {children}
      </Page>
    </div>
  );
}

// A list's chip: the one shown filled, the other quiet.
function Chip({
  current,
  search,
  children,
}: {
  current: boolean;
  search: Search;
  children: ReactNode;
}) {
  return (
    <Link
      aria-current={current ? "page" : undefined}
      className="text-muted hover:bg-hover aria-[current=page]:bg-hover aria-[current=page]:text-ink flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3.5 text-sm font-medium transition-colors duration-150"
      search={search}
      to="/inbox"
    >
      {children}
    </Link>
  );
}

// No asks to list: said once they're read, their bones until then.
function Nothing({
  read,
  title,
  detail,
}: {
  read: boolean;
  title: string;
  detail: string;
}) {
  if (read) {
    return <ListEmpty detail={detail} title={title} />;
  }
  return (
    <Skeleton
      data={null}
      label="Loading the asks"
      sample={[
        "An agent's question",
        "A command to approve",
        "Another question",
      ]}
    >
      {(lines) => (
        <ul aria-label="Waiting on you" className={list}>
          {lines.map((words) => (
            <li className={row} key={words}>
              <span className="size-5 shrink-0" />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="text-sm leading-5">{words}</span>
                <span className="text-sm leading-5">A task's name</span>
              </span>
              <span className="text-xs">2:57 PM</span>
            </li>
          ))}
        </ul>
      )}
    </Skeleton>
  );
}
