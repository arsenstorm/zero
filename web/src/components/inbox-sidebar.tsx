import { Link, useRouterState } from "@tanstack/react-router";
import { machineName, onMac, useMacNames } from "../lib/network";
import { plain } from "../lib/plain";
import { useOpenOnPress } from "../lib/press";
import { answered } from "../lib/rail";
import { askTask, inInbox, taskName, useZero } from "../lib/zero";
import { fades } from "./fades";
import { OnMac } from "./on-mac";
import { SideColumn } from "./side-column";
import { LinkLine } from "./sidebar";
import { StateIcon } from "./state-icon";
import { TaskLinkMenu } from "./task-menu";
import { Icon } from "./ui/icon";
import {
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
} from "./ui/sidebar";
import { Skeleton, useRead } from "./ui/skeleton";

// The Inbox's own sidebar, as the Mac's: what waits on the user, what they answered, and each agent with asks waiting.
export function InboxSidebar() {
  const openOnPress = useOpenOnPress();
  const asks = useZero((s) => s.asks);
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const devices = useMacNames();
  const open = useRouterState({
    select: (s) => s.location.search as { show?: string; agent?: string },
  });

  const ran = useZero((s) => s.ran);
  // Nothing read yet: the agents' rows hold their place.
  const read = useRead();
  const loading = !(read || asks.length);
  const pending = asks.filter((a) => inInbox(a, ran));
  const agents = new Map<string, number>();
  for (const ask of pending) {
    const id = askTask(ask);
    if (id) {
      agents.set(id, (agents.get(id) ?? 0) + 1);
    }
  }
  const name = (id: string) => taskName(id, rows, tasks);
  const mac = (id: string) => {
    const key = tasks.find((t) => t.id === id)?.device;
    return key ? machineName(key, devices) : null;
  };
  const state = (id: string) => {
    for (const lead of rows) {
      if (lead.session === id) {
        return lead.own ?? lead.state;
      }
      const member = lead.team?.find((m) => m.session === id);
      if (member) {
        return member.state;
      }
    }
    return "idle" as const;
  };
  let place = "waiting";
  if (open.agent) {
    place = "agent";
  } else if (open.show === "answered") {
    place = "answered";
  }

  return (
    <SideColumn label="Inbox">
      <SidebarHeader>
        <h1 className="truncate text-[15px] font-semibold md:text-[13px]">
          Inbox
        </h1>
        <LinkLine />
      </SidebarHeader>
      <SidebarGroup>
        <SidebarMenu onPointerDown={openOnPress}>
          <SidebarMenuItem>
            <SidebarMenuButton
              isActive={place === "waiting"}
              render={
                <Link
                  aria-current={place === "waiting" ? "page" : undefined}
                  search={{}}
                  to="/inbox"
                />
              }
              tooltip="Waiting on you"
            >
              <Icon className="size-[17px]" name="hand-3" />
              Waiting on you
            </SidebarMenuButton>
            {pending.length > 0 && (
              <SidebarMenuBadge>{pending.length}</SidebarMenuBadge>
            )}
          </SidebarMenuItem>
          {/* Until the first read, in its place: its page holds its own. */}
          {(!read || answered(asks).length > 0) && (
            <SidebarMenuItem>
              <SidebarMenuButton
                isActive={place === "answered"}
                render={
                  <Link
                    aria-current={place === "answered" ? "page" : undefined}
                    search={{ show: "answered" }}
                    to="/inbox"
                  />
                }
                tooltip="Answered"
              >
                <Icon className="size-[17px]" name="circle-check" />
                Answered
              </SidebarMenuButton>
            </SidebarMenuItem>
          )}
        </SidebarMenu>
      </SidebarGroup>
      {(loading || agents.size > 0) && (
        <>
          <SidebarGroup className="mt-3 mb-0.5">
            <SidebarGroupLabel>Agents</SidebarGroupLabel>
          </SidebarGroup>
          {loading ? (
            <Skeleton
              className="px-2.5"
              data={null}
              label="Loading the agents"
              sample={[
                "A task's name",
                "A longer task's name",
                "A task's name too",
              ]}
            >
              {(names) => (
                <SidebarMenu>
                  {names.map((n) => (
                    <SidebarMenuItem key={n}>
                      <SidebarMenuButton className="pr-[42px] pl-[39px]">
                        {n}
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  ))}
                </SidebarMenu>
              )}
            </Skeleton>
          ) : (
            <SidebarMenu
              aria-label="Agents"
              className="fades min-h-0 flex-1 overflow-y-auto px-2.5 pb-3"
              onPointerDown={openOnPress}
              ref={fades}
            >
              {[...agents].map(([id, count]) => (
                <SidebarMenuItem key={id}>
                  <TaskLinkMenu id={id}>
                    <SidebarMenuButton
                      className="pr-[42px] pl-[39px]"
                      isActive={open.agent === id}
                      render={
                        <Link
                          aria-current={open.agent === id ? "page" : undefined}
                          search={{ agent: id }}
                          to="/inbox"
                        />
                      }
                      tooltip={plain(
                        onMac(
                          name(id),
                          tasks.find((t) => t.id === id)?.device,
                          devices
                        )
                      )}
                    >
                      <OnMac
                        className="icons:sr-only flex-1"
                        mac={mac(id)}
                        name={name(id)}
                      />
                      <StateIcon state={state(id)} />
                    </SidebarMenuButton>
                  </TaskLinkMenu>
                  <SidebarMenuBadge>{count}</SidebarMenuBadge>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          )}
        </>
      )}
    </SideColumn>
  );
}
