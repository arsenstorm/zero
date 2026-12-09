import type { ComponentType } from "react";
import { pageTitles } from "../lib/settings-index";
import { useSettingsQuery } from "../lib/settings-query";
import { AgentsSettings } from "./agents-settings";
import { BrowsersSettings } from "./browsers-settings";
import { CommandsSettings } from "./commands-settings";
import { DevicesSettings, MachinesSettings } from "./devices-settings";
import {
  AdvancedSettings,
  GeneralSettings,
  ShortcutsSettings,
} from "./general-settings";
import { McpSettings } from "./mcp-settings";
import {
  AppsSettings,
  Frame,
  NotificationsSettings,
  PartOf,
  ProjectsSettings,
} from "./settings";
import { DiskSettings } from "./storage-settings";
import { ZeroAccount } from "./zero-account";

// Every page, in the sidebar's order: the search draws each as a part of one page.
const pages: [string, ComponentType][] = [
  ["/settings/account", ZeroAccount],
  ["/settings/general", GeneralSettings],
  ["/settings/notifications", NotificationsSettings],
  ["/settings/devices", DevicesSettings],
  ["/settings/agents", AgentsSettings],
  ["/settings/machines", MachinesSettings],
  ["/settings/browsers", BrowsersSettings],
  ["/settings/apps", AppsSettings],
  ["/settings/tools", McpSettings],
  ["/settings/commands", CommandsSettings],
  ["/settings/projects", ProjectsSettings],
  ["/settings/disk", DiskSettings],
  ["/settings/advanced", AdvancedSettings],
  ["/settings/shortcuts", ShortcutsSettings],
];

// Settings' search: what's typed keeps, from every page, the rows that match (or all of a section or page whose name
// does), each still working where it stands. Loaded on the search's first focus, not with Settings.
export function Found() {
  const query = useSettingsQuery();
  return (
    <div className="filtering flex flex-col gap-10">
      {pages.map(([path, Page]) => (
        <PartOf.Provider
          key={path}
          value={{ depth: 0, path, query, title: pageTitles[path] }}
        >
          <Page />
        </PartOf.Provider>
      ))}
      <p className="no-match text-muted text-sm">
        No setting's name has these words.
      </p>
    </div>
  );
}

// In the page's place, beside the sidebar's field.
export default function AllSettings() {
  return (
    <Frame title="Search">
      <Found />
    </Frame>
  );
}
