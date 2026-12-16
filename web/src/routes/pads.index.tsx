import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { PadsPage } from "../components/pads";
import { PhoneBar } from "../components/phone-bar";

export const Route = createFileRoute("/pads/")({
  component: PadsIndex,
  validateSearch: (search: Record<string, unknown>): { folder?: string } =>
    typeof search.folder === "string" && search.folder
      ? { folder: search.folder }
      : {},
});

// Scratchpads: every workspace's pads in a grid, the folder open in the address.
function PadsIndex() {
  const { folder = "" } = Route.useSearch();
  const navigate = useNavigate();
  const open = useCallback(
    (f: string) => navigate({ to: "/pads", search: f ? { folder: f } : {} }),
    [navigate]
  );
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Scratchpads" />
      <PadsPage folder={folder} open={open} />
    </div>
  );
}
