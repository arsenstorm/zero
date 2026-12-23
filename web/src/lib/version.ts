// A newer build of the page is live: the build writes /version.json naming its entry script (vite.config.ts), and the
// page compares that with the entry script it loaded. Asked when the page comes back in front and every few minutes,
// never more; the page never reloads by itself (the sidebar's Update card offers it).
import { useSyncExternalStore } from "react";

const QUERY_OR_HASH = /[?#]/u;
const PLAIN_NAME = /^[\w.@+-]{1,120}$/u;

/** The build an entry script's address names: its file's name ("index-W_Ws6SuJ.js"). */
export const buildOf = (src: string | null | undefined) =>
  src?.split(QUERY_OR_HASH)[0].split("/").pop() || null;

/** The live build, from /version.json's answer: only `{ "build": "<name>" }` counts. HTML (a page with no such file
 *  answers its own index), a 404's body or any other shape is no answer. */
export function liveOf(answer: unknown): string | null {
  const build = (answer as { build?: unknown } | null)?.build;
  return typeof build === "string" && PLAIN_NAME.test(build) ? build : null;
}

/** Whether to offer the update: both known, and not the same. */
export const newer = (was: string | null, now: string | null) =>
  !!was && !!now && was !== now;

const EVERY = 5 * 60_000;
const SOONEST = 60_000;
/** Whether to ask now: every five minutes by the clock, and on coming back in front if a minute has passed. */
export const due = (now: number, last: number, why: "clock" | "front") =>
  now - last >= (why === "front" ? SOONEST : EVERY);

// The build this page runs: its entry script's, read once. A dev server has none ("dev", as the mock answers).
const loaded = () => {
  if (typeof document === "undefined") {
    return null;
  }
  return import.meta.env.DEV
    ? "dev"
    : buildOf(
        document
          .querySelector('script[type="module"][src^="/assets/"]')
          ?.getAttribute("src")
      );
};

let live: string | null = null;
let asked = 0;
let started = false;
const listeners = new Set<() => void>();

async function ask(why: "clock" | "front") {
  if (document.visibilityState !== "visible" || !due(Date.now(), asked, why)) {
    return;
  }
  asked = Date.now();
  try {
    // A query of its own each time: past any cache between here and the file.
    const answer = await fetch(`/version.json?${Date.now()}`, {
      cache: "no-store",
    });
    if (
      !(
        answer.ok && (answer.headers.get("content-type") ?? "").includes("json")
      )
    ) {
      return;
    }
    const build = liveOf(await answer.json());
    if (!build || build === live) {
      return;
    }
    live = build;
    for (const listener of listeners) {
      listener();
    }
  } catch {
    // Offline, or no such file here: asked again later.
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!started) {
    started = true;
    // Not at load: the page just came from the server. The first ask is the first time it comes back in front.
    asked = Date.now();
    document.addEventListener("visibilitychange", () => {
      ask("front");
    });
    addEventListener("focus", () => {
      ask("front");
    });
    setInterval(() => {
      ask("clock");
    }, EVERY);
  }
  return () => listeners.delete(listener);
}

// A live build the user put away ("Not now"): not offered again until a newer one is live. Kept in this browser.
const DISMISSED = "zero.update.dismissed";
const dismissed = () => {
  try {
    return localStorage.getItem(DISMISSED);
  } catch {
    return null;
  }
};

/** Whether to offer the update: a newer build is live and it isn't the one put away. */
export const offered = (
  loadedBuild: string | null,
  liveBuild: string | null,
  away: string | null
) => newer(loadedBuild, liveBuild) && liveBuild !== away;

/** Whether a newer build than this page's is live, and not put away. */
export const useUpdate = () =>
  useSyncExternalStore(
    subscribe,
    () => offered(loaded(), live, dismissed()),
    () => false
  );

/** "Not now": this live build is not offered again in this browser; a newer one is. */
export function dismiss() {
  try {
    if (live) {
      localStorage.setItem(DISMISSED, live);
    }
  } catch {
    // A browser that keeps nothing: it goes for this page only.
  }
  for (const listener of listeners) {
    listener();
  }
}

/** The new build's own files, as its page names them: the entry script, its preloads and its stylesheets, each an
 *  absolute path under /assets/. Read from the new index.html, so the reload finds them in the cache. */
export function filesOf(html: string): string[] {
  const files = new Set<string>();
  for (const match of html.matchAll(ASSET)) {
    if (match.groups?.file) {
      files.add(match.groups.file);
    }
  }
  return [...files];
}
const ASSET = /(?:src|href)="(?<file>\/assets\/[^"]+\.(?:js|css))"/gu;
// At most this long warming: a slow link never holds the update.
const WARM = 3000;

/** To the new build, warm: the new page's files read first (the unchanged ones are in the cache already, the new
 *  ones are fetched once), then a plain reload. index.html is never cached, so the reload gets the new build. Never
 *  /refresh here: that drops the whole site's cache (the guard's, for a file really gone). */
export async function update() {
  try {
    const page = await fetch("/", { cache: "no-store" });
    const files = page.ok ? filesOf(await page.text()) : [];
    await Promise.race([
      Promise.all(files.map((file) => fetch(file).catch(() => undefined))),
      new Promise((done) => setTimeout(done, WARM)),
    ]);
  } catch {
    // Offline or refused: the reload says so itself.
  }
  location.reload();
}
