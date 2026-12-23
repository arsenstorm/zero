import { DropdownMenuItem, DropdownMenuSeparator } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

// The Tasks menu's items (tasks-menu.tsx has the menu and its dialogs): out of the first load, as no menu is open on
// the first screen. Which machine's tasks show is picked in the sidebar's title menu (sidebar.tsx TitleMenu).
export function TasksItems({
  running,
  paused,
  act,
  things,
  showLeft,
  showArchive,
}: {
  running: string[];
  paused: string[];
  act: (op: string, sessions: string[]) => () => void;
  // What settled tasks left running.
  things: number;
  showLeft: () => void;
  showArchive: () => void;
}) {
  // A separator only between groups shown: with nothing to pause, the menu opens on Left running or Archived tasks.
  const acting = running.length > 0 || paused.length > 0;
  return (
    <>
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
      {acting ? <DropdownMenuSeparator /> : null}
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
