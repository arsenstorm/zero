import { Link, useRouterState } from "@tanstack/react-router";
import { answered } from "../lib/rail";
import { machineName, onMac } from "../lib/network";
import { askTask, nameOf, useZero, waiting } from "../lib/zero";
import { fades } from "./fades";
import { OnMac } from "./OnMac";
import { plain } from "./plain";
import { StateIcon } from "./StateIcon";
import { Icon } from "./ui/icon";
import { Sidebar, SidebarGroup, SidebarGroupLabel, SidebarHeader, SidebarMenu, SidebarMenuBadge, SidebarMenuButton, SidebarMenuItem } from "./ui/sidebar";

// The Inbox's own sidebar, as the Mac's: what waits on the user, what they answered, and each agent with asks waiting.
export function InboxSidebar() {
  const asks = useZero((s) => s.asks);
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const devices = useZero((s) => s.devices);
  const open = useRouterState({ select: (s) => s.location.search as { show?: string; agent?: string } });

  const pending = asks.filter(waiting);
  const agents = new Map<string, number>();
  for (const ask of pending) {
    const id = askTask(ask);
    if (id) agents.set(id, (agents.get(id) ?? 0) + 1);
  }
  const name = (id: string) => {
    const listed = tasks.find((t) => t.id === id);
    return rows.find((r) => r.session === id)?.task ?? (listed ? nameOf(listed) : "A task");
  };
  const mac = (id: string) => {
    const key = tasks.find((t) => t.id === id)?.device;
    return key ? machineName(key, devices) : null;
  };
  const state = (id: string) => {
    for (const lead of rows) {
      if (lead.session === id) return lead.own ?? lead.state;
      const member = lead.team?.find((m) => m.session === id);
      if (member) return member.state;
    }
    return "idle" as const;
  };
  const place = open.agent ? "agent" : open.show === "answered" ? "answered" : "waiting";

  return (
    <Sidebar collapsible="icon" render={<nav aria-label="Inbox" />} className="w-full shrink-0 overflow-hidden border-r border-stroke bg-sidebar max-md:hidden">
      <SidebarHeader>
        <h1 className="truncate text-[15px] font-semibold">Inbox</h1>
      </SidebarHeader>
      <SidebarGroup>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton tooltip="Waiting on you" isActive={place === "waiting"} render={<Link to="/inbox" search={{}} aria-current={place === "waiting" ? "page" : undefined} />}>
              <Icon name="hand-3" className="size-[17px]" />
              Waiting on you
            </SidebarMenuButton>
            {pending.length > 0 && <SidebarMenuBadge>{pending.length}</SidebarMenuBadge>}
          </SidebarMenuItem>
          {answered(asks).length > 0 && (
            <SidebarMenuItem>
              <SidebarMenuButton tooltip="Answered" isActive={place === "answered"} render={<Link to="/inbox" search={{ show: "answered" }} aria-current={place === "answered" ? "page" : undefined} />}>
                <Icon name="circle-check" className="size-[17px]" />
                Answered
              </SidebarMenuButton>
            </SidebarMenuItem>
          )}
        </SidebarMenu>
      </SidebarGroup>
      {agents.size > 0 && (
        <>
          <SidebarGroup className="mt-3 mb-0.5">
            <SidebarGroupLabel>Agents</SidebarGroupLabel>
          </SidebarGroup>
          <SidebarMenu ref={fades} aria-label="Agents" className="fades min-h-0 flex-1 overflow-y-auto px-2.5 pb-3">
            {[...agents].map(([id, count]) => (
              <SidebarMenuItem key={id}>
                <SidebarMenuButton
                  tooltip={plain(onMac(name(id), tasks.find((t) => t.id === id)?.device, devices))}
                  isActive={open.agent === id}
                  render={<Link to="/inbox" search={{ agent: id }} aria-current={open.agent === id ? "page" : undefined} />}
                  className="pr-[42px] pl-[39px]"
                >
                  <OnMac name={name(id)} mac={mac(id)} className="flex-1 icons:sr-only" />
                  <StateIcon state={state(id)} />
                </SidebarMenuButton>
                <SidebarMenuBadge>{count}</SidebarMenuBadge>
              </SidebarMenuItem>
            ))}
          </SidebarMenu>
        </>
      )}
    </Sidebar>
  );
}
