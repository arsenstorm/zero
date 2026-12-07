import { useSyncExternalStore } from "react";

// Where a service's links open: the browser, or the service's own app by its URL scheme. Kept per browser (each device
// has its own apps), as Appearance is. The services Zero knows, each with the one link form its app documents taking;
// a link no app takes stays an https link for the browser.

export type Service = "linear" | "slack" | "github";
export type OpensIn = "browser" | "app";

export interface SlackWorkspace {
  domain: string;
  id: string;
}

interface Known {
  /** Settings' choice for the app: "Linear app". */
  choice: string;
  /** A link's menu item: "Open in Linear". */
  item: string;
  /** The app's address for an https link, or null when the app doesn't take it. */
  to: (url: URL, slack: SlackWorkspace[]) => string | null;
}

// Linear's pages in a workspace: /<workspace>/<kind>/…; its other pages (the site, docs, changelog) are the browser's.
const LINEAR_PAGE =
  /^\/[^/]+\/(?:issue|project|projects|view|team|initiative|document|inbox|my-issues)(?:\/|$)/u;
const SLACK_HOST = /^(?<domain>[^.]+)\.slack\.com$/u;
const SLACK_CHANNEL = /^\/archives\/(?<channel>[A-Z0-9]+)(?:\/|$)/u;
const GITHUB_REPO = /^\/(?<owner>[\w.-]+)\/(?<repo>[\w.-]+?)(?:\.git)?\/?$/u;
// github.com's own two-part paths that are no repository.
const GITHUB_NOT_OWNERS = new Set([
  "settings",
  "orgs",
  "organizations",
  "marketplace",
  "notifications",
  "explore",
  "topics",
  "sponsors",
  "apps",
  "features",
  "collections",
  "enterprise",
  "pulls",
  "issues",
  "search",
  "login",
  "users",
]);

export const services: Record<Service, Known> = {
  // linear.app/docs/get-the-app: "linear:// followed by the rest of the URL", as linear://linear.app/issue/ENG-123.
  linear: {
    choice: "Linear app",
    item: "Open in Linear",
    to: (url) =>
      url.host === "linear.app" && LINEAR_PAGE.test(url.pathname)
        ? `linear://${url.host}${url.pathname}${url.search}${url.hash}`
        : null,
  },
  // docs.slack.dev/interactivity/deep-linking: slack://channel?team={TEAM_ID}&id={CHANNEL_ID}, the team's id required
  // (a link names its workspace by domain: a connected one gives the id). No message form is documented: a message's
  // permalink opens its channel.
  slack: {
    choice: "Slack app",
    item: "Open in Slack",
    to: (url, slack) => {
      const domain = SLACK_HOST.exec(url.host)?.groups?.domain;
      const channel = SLACK_CHANNEL.exec(url.pathname)?.groups?.channel;
      const team = slack.find((w) => w.domain === domain)?.id;
      return team && channel
        ? `slack://channel?team=${encodeURIComponent(team)}&id=${encodeURIComponent(channel)}`
        : null;
    },
  },
  // GitHub Desktop's openRepo (desktop/desktop app/src/lib/parse-app-url.ts): x-github-client://openRepo/<repo URL>.
  // It clones or opens a repository; pull requests, issues and files have no app.
  github: {
    choice: "GitHub Desktop, for repositories",
    item: "Open in GitHub Desktop",
    to: (url) => {
      const repo = GITHUB_REPO.exec(url.pathname)?.groups;
      return url.host === "github.com" &&
        repo &&
        !GITHUB_NOT_OWNERS.has(repo.owner)
        ? `x-github-client://openRepo/https://github.com/${repo.owner}/${repo.repo}`
        : null;
    },
  },
};

export const serviceIds = Object.keys(services) as Service[];

/** The app a link can open in, whatever the choice: its service and the app's address; null for the browser's alone. */
export function appLink(
  href: string,
  slack: SlackWorkspace[] = []
): { service: Service; href: string } | null {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  if (url.protocol !== "https:") {
    return null;
  }
  for (const service of serviceIds) {
    const to = services[service].to(url, slack);
    if (to) {
      return { service, href: to };
    }
  }
  return null;
}

const KEY = "zero.openLinks";
const CHANGED = "zero-open-links";

function kept(): Partial<Record<Service, OpensIn>> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
}

export const opensIn = (service: Service): OpensIn =>
  kept()[service] === "app" ? "app" : "browser";

export function setOpensIn(service: Service, where: OpensIn) {
  const all = { ...kept(), [service]: where };
  if (where === "browser") {
    delete all[service];
  }
  localStorage.setItem(KEY, JSON.stringify(all));
  dispatchEvent(new Event(CHANGED));
}

/** The app's address when the user chose its app for this link's service, else null (the browser). */
export function appFor(href: string, slack: SlackWorkspace[] = []) {
  const app = appLink(href, slack);
  return app && opensIn(app.service) === "app" ? app.href : null;
}

/** The choices as a string, to redraw on: the same string while nothing changed. */
export function useOpenLinks(): string {
  return useSyncExternalStore(
    (changed) => {
      addEventListener(CHANGED, changed);
      addEventListener("storage", changed);
      return () => {
        removeEventListener(CHANGED, changed);
        removeEventListener("storage", changed);
      };
    },
    () => localStorage.getItem(KEY) ?? "",
    () => ""
  );
}
