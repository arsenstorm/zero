import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { pages, SettingsList } from "../components/Settings";

// On a phone, Settings is its list of pages; wider, the sidebar lists them, so it opens on the first.
function SettingsIndex() {
  const navigate = useNavigate();
  useEffect(() => {
    if (matchMedia("(min-width: 768px)").matches) navigate({ to: pages[0].to, replace: true });
  }, [navigate]);
  return <SettingsList />;
}

export const Route = createFileRoute("/settings/")({ component: SettingsIndex });
