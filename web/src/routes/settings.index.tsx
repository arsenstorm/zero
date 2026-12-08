import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { firstPage, SettingsList } from "../components/settings";
import { narrow } from "../lib/media";

// On a phone, Settings is its list of pages; wider, the sidebar lists them, so it opens on the first.
function SettingsIndex() {
  const navigate = useNavigate();
  useEffect(() => {
    if (!narrow()) {
      navigate({ to: firstPage, replace: true });
    }
  }, [navigate]);
  return <SettingsList />;
}

export const Route = createFileRoute("/settings/")({
  component: SettingsIndex,
});
