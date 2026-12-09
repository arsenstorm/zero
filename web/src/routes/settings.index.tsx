import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { Frame, firstPage, SettingsList } from "../components/settings";
import { narrow } from "../lib/media";
import { rowHref } from "../lib/settings-index";

// The line a link to a setting that's no longer there (renamed, moved) gets, over Settings' list.
const moved = "That setting has moved. Find it in the list, or search for it.";

// On a phone, Settings is its list of pages; wider, the sidebar lists them, so it opens on the first.
// ?row=<id> (a settings-index key, the form agents send) opens that row's page at the row, lit for a moment.
function SettingsIndex() {
  const navigate = useNavigate();
  const { row } = Route.useSearch();
  const to = row ? rowHref(row) : null;
  useEffect(() => {
    if (to) {
      navigate({ href: to, replace: true });
    } else if (!(row || narrow())) {
      navigate({ to: firstPage, replace: true });
    }
  }, [navigate, row, to]);
  if (to) {
    return null;
  }
  if (row && !narrow()) {
    return (
      <Frame title="Settings">
        <p className="text-muted text-sm">{moved}</p>
      </Frame>
    );
  }
  return <SettingsList notice={row ? moved : undefined} />;
}

export const Route = createFileRoute("/settings/")({
  component: SettingsIndex,
  validateSearch: (s: Record<string, unknown>): { row?: string } =>
    typeof s.row === "string" && s.row ? { row: s.row } : {},
});
