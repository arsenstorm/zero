import { createFileRoute, Link } from "@tanstack/react-router";
import {
  type ReactElement,
  type ReactNode,
  useCallback,
  useState,
} from "react";
import { One } from "../components/ask-card";
import { EmptyState } from "../components/empty-state";
import { OnMac } from "../components/on-mac";
import { PhoneBar } from "../components/phone-bar";
import { TaskLinkMenu } from "../components/task-menu";
import { RowMenu } from "../components/ui/context-menu";
import { DropdownMenuItem } from "../components/ui/dropdown-menu";
import { Icon } from "../components/ui/icon";
import { pageTitle } from "../components/ui/look";
import { Page } from "../components/ui/page";
import { Skeleton, useRead } from "../components/ui/skeleton";
import { askTitle } from "../lib/linear-write";
import { machineName, onMac, useMacNames } from "../lib/network";
import { plain } from "../lib/plain";
import { answered } from "../lib/rail";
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

// Which of the inbox's lists: what waits on the user (all, or one agent's), or what they answered.
// `ask`: the one open first (the iPhone app's notification tapped).
interface Search {
  agent?: string;
  ask?: string;
  show?: "answered";
}

export const Route = createFileRoute("/inbox")({
  component: InboxPage,
  validateSearch: (s: Record<string, unknown>): Search => ({
    ...(s.show === "answered" && { show: "answered" as const }),
    ...(typeof s.agent === "string" && { agent: s.agent }),
    ...(typeof s.ask === "string" && { ask: s.ask }),
  }),
});

const columns = "md:grid-cols-[1fr_200px_120px]";
// A row of either list: its three columns on a desk, stacked on a phone.
// A row with nothing to open: its hover and press fills taken out, wherever they are in its classes.
const NO_FILL = /(?:^|\s)(?<state>hover|active):bg-hover(?=\s|$)/gu;
const askRow = `hover:bg-hover active:bg-hover grid grid-cols-1 items-center gap-x-4 px-4 py-3 transition-colors duration-150 md:h-[41px] md:py-0 ${columns}`;
// A row's ask: a command in mono at the size of the others, as the Mac's.
const what = (ask: Ask) =>
  ask.kind === "run" && ask.command ? (
    <span className="truncate font-mono text-[14px] md:text-[13px]">
      {ask.command.split("\n")[0]}
    </span>
  ) : (
    <span className="truncate">{plain(askTitle(ask))}</span>
  );

// How an answered one ended, when not simply answered: as a pill beside it.
function ended(ask: Ask) {
  if (ask.state === "declined") {
    return "Declined";
  }
  if (ask.state === "expired") {
    return "Expired";
  }
  if (ask.kind === "run" && ask.status === "lost") {
    return "Lost";
  }
  if (ask.kind === "run" && ask.status === "stopped") {
    return "Stopped";
  }
  if (ask.kind === "run" && ask.status === "timeout") {
    return "Timed out";
  }
  if (ask.kind === "run") {
    const ran = ranBy[ask.approvedBy ?? ""] ?? "Ran";
    return ask.exitCode ? `${ran}, exited ${ask.exitCode}` : ran;
  }
  return null;
}
// A run Zero ran without a card: who ran it, its whole line (the ask's answer) on hover.
const ranBy: Record<string, string> = {
  rule: "Ran by your rule",
  reviewer: "Ran by Zero's reviewer",
};

// Every task's open asks in one place, as the Mac's Inbox page: a table of them, one opened to answer in place
// (the first until another is picked). Answered, it leaves and the next one opens. Its sidebar picks the list.
function InboxPage() {
  const search = Route.useSearch();
  const ran = useZero((s) => s.ran);
  const all = useZero((s) => s.asks);
  const rows = useZero((s) => s.rows);
  const read = useRead();
  const tasks = useZero((s) => s.tasks);
  const [picked, setPicked] = useState<string | null>(null);
  const name = (id: string | null | undefined, ask?: Ask) =>
    taskName(id ?? "", rows, tasks, ask?.agent.label ?? "");
  const devices = useMacNames();
  const task = (ask: Ask) =>
    onMac(name(askTask(ask), ask), ask.device, devices);
  // The Agent column: the task's name, its Mac's after it, quieter.
  const agent = (ask: Ask) => (
    <OnMac
      className="text-muted text-sm"
      mac={ask.device ? machineName(ask.device, devices) : null}
      name={name(askTask(ask), ask)}
      quiet="text-faint"
    />
  );

  if (search.show === "answered") {
    const done = answered(all);
    return (
      <InboxShell sub="Answered" title="Answered">
        {done.length > 0 ? (
          <Table label="Answered">
            {done.map((ask) => (
              <li key={ask.id}>
                <AskRow ask={ask} remove>
                  {/* An ask of no task (Zero's own): its row, with nowhere to go. */}
                  <Row className={askRow} task={askTask(ask)}>
                    <span className="flex min-w-0 items-center gap-2 text-[15px] md:text-sm">
                      {what(ask)}
                      {ended(ask) && (
                        <span
                          className="bg-well text-muted shrink-0 rounded-full px-2 py-0.5 text-[12px] md:text-xs"
                          title={
                            ask.approvedBy
                              ? (ask.answer ?? undefined)
                              : undefined
                          }
                        >
                          {ended(ask)}
                        </span>
                      )}
                    </span>
                    {agent(ask)}
                    <When at={ask.answeredAt ?? ask.createdAt} />
                  </Row>
                </AskRow>
              </li>
            ))}
          </Table>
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

  const asks = all.filter(
    (a) => inInbox(a, ran) && (!search.agent || askTask(a) === search.agent)
  );
  const open = asks.find((a) => a.id === (picked ?? search.ask)) ?? asks[0];
  return (
    <InboxShell
      sub={search.agent ? plain(name(search.agent)) || "A task" : undefined}
      title={
        search.agent ? plain(name(search.agent)) || "A task" : "Waiting on you"
      }
    >
      {asks.length ? (
        <Table header={asks.length > 1} label="Waiting on you">
          {asks.map((ask) =>
            ask === open ? (
              <li key={ask.id}>
                <One ask={ask} task={task(ask)} />
              </li>
            ) : (
              <WaitingRow ask={ask} key={ask.id} pick={setPicked}>
                {what(ask)}
                {agent(ask)}
                <When at={ask.createdAt} />
              </WaitingRow>
            )
          )}
        </Table>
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

// An ask waiting, folded to its line: a click opens it in its place.
function WaitingRow({
  ask,
  pick,
  children,
}: {
  ask: Ask;
  pick: (id: string) => void;
  children: ReactNode;
}) {
  const open = useCallback(() => pick(ask.id), [pick, ask.id]);
  return (
    <li>
      <AskRow ask={ask}>
        <button
          className={`${askRow} w-full text-left text-[15px] md:text-sm`}
          onClick={open}
          type="button"
        >
          {children}
        </button>
      </AskRow>
    </li>
  );
}

// An answered ask's row: a link to its task, or the row alone when it has none.
function Row({
  task,
  className,
  children,
}: {
  task?: string | null;
  className: string;
  children: React.ReactNode;
}) {
  return task ? (
    <Link className={className} params={{ id: task }} to="/t/$id">
      {children}
    </Link>
  ) : (
    <div className={className.replace(NO_FILL, "").trim()}>{children}</div>
  );
}

// An ask's row: its task's Open task and Copy link on right-click; answered, Remove from Inbox too (the Mac's Delete on
// a finished card), gone at once.
function AskRow({
  ask,
  children,
  remove = false,
}: {
  ask: Ask;
  children: ReactElement;
  remove?: boolean;
}) {
  const task = askTask(ask);
  const dismiss = useCallback(
    () =>
      zero
        .call("dismiss", { ask: ask.id })
        .catch((e) => zero.fail(`Zero couldn't remove it: ${errorText(e)}`)),
    [ask.id]
  );
  const off = remove && (
    <DropdownMenuItem onClick={dismiss}>
      <Icon name="xmark" />
      Remove from Inbox
    </DropdownMenuItem>
  );
  if (task) {
    return (
      <TaskLinkMenu id={task} more={off}>
        {children}
      </TaskLinkMenu>
    );
  }
  return off ? <RowMenu items={off}>{children}</RowMenu> : children;
}

// `sub`: a list other than what waits on the user (Answered, one agent's), named in the phone's bar after "Inbox", as
// the heading doesn't show there; back goes to the Inbox.
function InboxShell({
  title,
  sub,
  children,
}: {
  title: string;
  sub?: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex h-full flex-col">
      {sub ? (
        <PhoneBar
          back={{ to: "/inbox", label: "Inbox" }}
          lead="Inbox"
          title={sub}
        />
      ) : (
        <PhoneBar title="Inbox" />
      )}
      <Page className="pt-6" width="list">
        <h1 className={`${pageTitle} px-2 max-md:hidden md:px-0`}>{title}</h1>
        {children}
      </Page>
    </div>
  );
}

function Table({
  label,
  header = true,
  children,
}: {
  label: string;
  header?: boolean;
  children: React.ReactNode;
}) {
  return (
    <section
      aria-label={label}
      className="border-stroke mt-6 overflow-hidden rounded-2xl border max-md:mt-0 md:-mx-4"
    >
      {header ? (
        <div
          aria-hidden
          className={`border-stroke text-muted grid h-[29px] items-center gap-4 border-b px-4 text-[13px] max-md:hidden md:text-xs ${columns}`}
        >
          <span>Ask</span>
          <span>Agent</span>
          <span>When</span>
        </div>
      ) : null}
      <ul className="divide-stroke divide-y">{children}</ul>
    </section>
  );
}

// Until zerod has listed the asks: a table of three rows, where they will be.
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
  if (!read) {
    return <Loading />;
  }
  return <EmptyState detail={detail} ghost="rows" title={title} />;
}

function Loading() {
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
        <Table label="Waiting on you">
          {lines.map((line) => (
            <li
              className={`grid grid-cols-1 items-center gap-x-4 px-4 py-3 text-[15px] md:h-[41px] md:py-0 md:text-sm ${columns}`}
              key={line}
            >
              <span>{line}</span>
              <span className="text-muted text-sm">A task's name</span>
              <span className="text-muted text-sm max-md:hidden">
                Nov 30, 2:57 PM
              </span>
            </li>
          ))}
        </Table>
      )}
    </Skeleton>
  );
}

function When({ at }: { at?: string | null }) {
  return (
    <span className="text-muted truncate text-sm whitespace-nowrap tabular-nums max-md:hidden">
      {at ? stamp(Date.parse(at)) : ""}
    </span>
  );
}
