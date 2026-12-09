import {
  createFileRoute,
  Outlet,
  useRouterState,
} from "@tanstack/react-router";
import { lazy, Suspense, useEffect } from "react";
import { setSettingsQuery, useSettingsQuery } from "../lib/settings-query";

const AllSettings = lazy(() => import("../components/settings-search"));

export const Route = createFileRoute("/settings")({
  component: SettingsLayout,
});

// Settings' pages, or while the search holds words, what it finds on all of them. Another page opened ends the search.
// A phone's list (the index) shows what's found under its own field, which stays as it's typed in.
function SettingsLayout() {
  const query = useSettingsQuery();
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => {
    if (path) {
      setSettingsQuery("");
    }
  }, [path]);
  const list = path === "/settings" || path === "/settings/";
  return query.trim() && !list ? (
    <Suspense fallback={null}>
      <AllSettings />
    </Suspense>
  ) : (
    <Outlet />
  );
}
