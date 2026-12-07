import { useNavigate } from "@tanstack/react-router";
import {
  type ComponentProps,
  type MouseEvent,
  useCallback,
  useMemo,
} from "react";
import { linkOf } from "../../lib/links";
import { appFor, type SlackWorkspace, useOpenLinks } from "../../lib/open-with";
import { useZero } from "../../lib/zero";

const none: SlackWorkspace[] = [];
/** The connected Slack workspaces, whose links the Slack app opens by their ids. */
export function useSlackWorkspaces() {
  const slack = useZero((s) => s.integrations?.slack);
  const hinted = useZero((s) => s.linkHints?.slackTeams);
  return useMemo(
    () => slack?.map((w) => w.team) ?? hinted ?? none,
    [slack, hinted]
  );
}

// Every link whose address comes from data: where it opens is lib/links' to say, never the caller's. Another site in
// a new tab, or its app when the user chose it for that service (lib/open-with: the app's address in this tab, so the
// browser asks once to open the app; the https link kept in data-web for the link's menu); one of Zero's pages here,
// by the router (a ⌘-click, the browser's own); an address that is neither, its words alone.
export function Anchor({
  href,
  onClick,
  target: _,
  rel: __,
  ...rest
}: ComponentProps<"a">) {
  const navigate = useNavigate();
  const link = linkOf(href, location.origin);
  const slack = useSlackWorkspaces();
  useOpenLinks();
  const app = link?.place === "tab" ? appFor(link.href, slack) : null;
  const to = link?.place === "page" ? link.to : null;
  const open = useCallback(
    (e: MouseEvent<HTMLAnchorElement>) => {
      onClick?.(e);
      if (
        !to ||
        e.defaultPrevented ||
        e.metaKey ||
        e.ctrlKey ||
        e.shiftKey ||
        e.altKey
      ) {
        return;
      }
      e.preventDefault();
      navigate({ href: to });
    },
    [onClick, navigate, to]
  );
  if (!link) {
    return <span {...(rest as ComponentProps<"span">)} />;
  }
  if (app && link.place === "tab") {
    return <a {...rest} data-web={link.href} href={app} onClick={onClick} />;
  }
  if (link.place === "tab") {
    return (
      <a
        {...rest}
        href={link.href}
        onClick={onClick}
        rel="noopener noreferrer"
        target="_blank"
      />
    );
  }
  if (link.place === "anchor") {
    return <a {...rest} href={link.href} onClick={onClick} />;
  }
  return <a {...rest} href={link.to} onClick={open} />;
}
