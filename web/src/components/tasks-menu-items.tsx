import type { Machine } from "../lib/network";
import type { Sort } from "../lib/order";
import {
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

// As the Mac's: by state, by name, or as dragged (a lead's row dragged picks it too).
const sorts = [
  ["state", "State", "circle-check"],
  ["name", "Name", "sort-alpha-ascending"],
  ["manual", "Manual (drag to arrange)", "ordered-list"],
] as const;

// The Tasks menu's items (tasks-menu.tsx has the menu and its dialogs): out of the first load, as no menu is open on
// the first screen.
export function TasksItems({
  sort,
  setSort,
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
  sort: Sort;
  setSort: (sort: Sort) => void;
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
  const pick = (to: Sort) => () => setSort(to);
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
  return (
    <>
      {sorts.map(([s, title, icon]) => (
        <DropdownMenuItem
          data-current={sort === s || undefined}
          key={s}
          onClick={pick(s)}
        >
          <Icon name={icon} />
          {title}
          {sort === s && <Icon className="ml-auto" name="check" />}
        </DropdownMenuItem>
      ))}
      {choices.length > 3 || machine ? (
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
      {(running.length > 0 || paused.length > 0) && <DropdownMenuSeparator />}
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
      <DropdownMenuSeparator />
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
