import { narrow as phone } from "../lib/media";
import type { Machine } from "../lib/network";
import {
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

// The Tasks menu's items (tasks-menu.tsx has the menu and its dialogs): out of the first load, as no menu is open on
// the first screen.
export function TasksItems({
  machine,
  machines,
  setMachine,
  running,
  paused,
  act,
  things,
  showLeft,
  showArchive,
}: {
  // "here", another machine's key, or null for every machine (lib/order.ts View).
  machine: string | null;
  machines: Machine[];
  setMachine: (machine: string | null) => void;
  running: string[];
  paused: string[];
  act: (op: string, sessions: string[]) => () => void;
  // What settled tasks left running.
  things: number;
  showLeft: () => void;
  showArchive: () => void;
}) {
  const narrow = (to: string | null) => () => setMachine(to);
  // Every machine, this one first; one picked that is no longer linked stays listed, so it can be put back.
  const choices: [string | null, string][] = [
    [null, "All machines"],
    ["here", "This machine"],
    ...machines.map((m): [string, string] => [m.key, m.name]),
  ];
  if (machine && !choices.some(([key]) => key === machine)) {
    choices.push([machine, "The other machine"]);
  }
  // A separator only between groups shown: with one machine and nothing to pause, the menu opens on Archived tasks.
  // On a wider screen the machine is picked in the sidebar's title menu (sidebar.tsx TitleMenu).
  const picking = phone() && (choices.length > 3 || Boolean(machine));
  const acting = running.length > 0 || paused.length > 0;
  return (
    <>
      {picking ? (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Icon name="monitor" />
            Machine
          </DropdownMenuSubTrigger>
          <DropdownMenuContent
            align="start"
            className="max-h-80 max-w-72 overflow-y-auto"
            side="right"
            sideOffset={4}
          >
            {choices.map(([key, name]) => (
              <DropdownMenuItem
                data-current={machine === key || undefined}
                key={key ?? "all"}
                onClick={narrow(key)}
              >
                <span className="truncate">{name}</span>
                {machine === key && <Icon className="ml-auto" name="check" />}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenuSub>
      ) : null}
      {picking && acting ? <DropdownMenuSeparator /> : null}
      {running.length > 0 && (
        <DropdownMenuItem onClick={act("pause", running)}>
          <Icon name="circle-pause" />
          Pause all tasks
        </DropdownMenuItem>
      )}
      {paused.length > 0 && (
        <DropdownMenuItem onClick={act("unpause", paused)}>
          <Icon name="media-play" />
          Resume paused tasks
        </DropdownMenuItem>
      )}
      {picking || acting ? <DropdownMenuSeparator /> : null}
      {things > 0 && (
        <DropdownMenuItem onClick={showLeft}>
          <Icon name="server" />
          Left running
          <span className="text-muted ml-auto pl-4 tabular-nums">{things}</span>
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={showArchive}>
        <Icon name="layers" />
        Archived tasks
      </DropdownMenuItem>
    </>
  );
}
