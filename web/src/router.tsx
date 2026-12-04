import { createRouter, type ErrorComponentProps } from "@tanstack/react-router";
import { useCallback } from "react";
import { PhoneBar } from "./components/phone-bar";
import { primary } from "./components/ui/look";
import { routeTree } from "./routeTree.gen";

// A page that threw: said in the page's own place, the bar and the list still there, with the one way on.
function Broken({ error }: ErrorComponentProps) {
  const reload = useCallback(
    () =>
      window.zeroGuard?.missing(
        error instanceof Error ? error.message : String(error)
      )
        ? window.zeroGuard.reload()
        : location.reload(),
    [error]
  );
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Something went wrong" />
      <div
        className="flex flex-1 flex-col items-center justify-center gap-3 px-6 pb-16 text-center"
        role="alert"
      >
        <div className="flex flex-col items-center gap-0.5">
          <h2 className="text-[15px] font-medium md:text-sm">
            This page couldn't be shown
          </h2>
          <p className="text-muted max-w-[320px] text-[13px] text-pretty wrap-anywhere">
            {error instanceof Error ? error.message : String(error)}
          </p>
        </div>
        {/* A file gone: the reload that reads past the cache (a cached copy of a missing file would come back). */}
        <button className={primary} onClick={reload} type="button">
          Reload
        </button>
      </div>
    </div>
  );
}

export function getRouter() {
  return createRouter({
    routeTree,
    scrollRestoration: false,
    // A link's page code (and the root's loader) from the moment the pointer rests on it or it takes the focus, in
    // case the click comes before the idle load (__root.tsx) has it.
    defaultPreload: "intent",
    defaultErrorComponent: Broken,
  });
}

// A page's code gone from the server (a new version published since this one loaded) is public/guard.js's: it reads
// the page again past the cache and reloads once, then draws a plain page.
declare global {
  interface Window {
    zeroGuard?: { missing: (message: string) => boolean; reload: () => void };
  }
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}
