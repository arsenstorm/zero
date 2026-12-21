import { expect, test } from "bun:test";
import { appFor, appLink, opensIn, setOpensIn } from "./open-with";

const slack = [{ id: "T024BE7LD", domain: "acme" }];

test("Linear's workspace pages open as linear:// and the rest of the address", () => {
  expect(appLink("https://linear.app/acme/issue/ENG-12/fix-it")).toEqual({
    service: "linear",
    href: "linear://linear.app/acme/issue/ENG-12/fix-it",
  });
  expect(appLink("https://linear.app/acme/project/launch-1a2b")?.href).toBe(
    "linear://linear.app/acme/project/launch-1a2b"
  );
  expect(appLink("https://linear.app/acme/view/mine-9f")?.href).toBe(
    "linear://linear.app/acme/view/mine-9f"
  );
  expect(appLink("https://linear.app/acme/team/ENG/active")?.href).toBe(
    "linear://linear.app/acme/team/ENG/active"
  );
  // Linear's site and docs are pages of the browser.
  expect(appLink("https://linear.app/docs/get-the-app")).toBeNull();
  expect(appLink("https://linear.app/")).toBeNull();
});

test("a Slack link opens its channel in a connected workspace, at its message and thread", () => {
  expect(
    appLink("https://acme.slack.com/archives/C0123ABC/p1712345678901234", slack)
  ).toEqual({
    service: "slack",
    href: "slack://channel?team=T024BE7LD&id=C0123ABC&message=1712345678.901234",
  });
  // A reply's permalink names its thread too: opened in it, not at the channel's newest.
  expect(
    appLink(
      "https://acme.slack.com/archives/C0123ABC/p1797582652640339?thread_ts=1797582652.640339&cid=C0123ABC",
      slack
    )?.href
  ).toBe(
    "slack://channel?team=T024BE7LD&id=C0123ABC&message=1797582652.640339&thread_ts=1797582652.640339"
  );
  expect(appLink("https://acme.slack.com/archives/C0123ABC", slack)?.href).toBe(
    "slack://channel?team=T024BE7LD&id=C0123ABC"
  );
  // A workspace not connected has no id to open by; nor has a page that is no channel.
  expect(
    appLink("https://other.slack.com/archives/C0123ABC/p1", slack)
  ).toBeNull();
  expect(appLink("https://acme.slack.com/apps", slack)).toBeNull();
});

test("only a GitHub repository opens in GitHub Desktop", () => {
  expect(appLink("https://github.com/owner/repo")).toEqual({
    service: "github",
    href: "x-github-client://openRepo/https://github.com/owner/repo",
  });
  expect(appLink("https://github.com/owner/repo.git")?.href).toBe(
    "x-github-client://openRepo/https://github.com/owner/repo"
  );
  expect(appLink("https://github.com/owner/repo/")?.href).toBe(
    "x-github-client://openRepo/https://github.com/owner/repo"
  );
  expect(appLink("https://github.com/owner/repo/pull/12")).toBeNull();
  expect(appLink("https://github.com/owner/repo/issues/3")).toBeNull();
  expect(appLink("https://github.com/owner/repo/blob/main/a.ts")).toBeNull();
  expect(appLink("https://github.com/settings/profile")).toBeNull();
  expect(appLink("https://github.com/owner")).toBeNull();
});

test("other sites, plain http and words that are no address stay the browser's", () => {
  expect(appLink("https://example.com/acme/issue/ENG-1")).toBeNull();
  expect(appLink("http://linear.app/acme/issue/ENG-1")).toBeNull();
  expect(appLink("not a link")).toBeNull();
});

test("the browser until the user picks the app, per service, kept in this browser", () => {
  const kept = new Map<string, string>();
  Object.assign(globalThis, {
    localStorage: {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => kept.set(k, v),
    },
  });
  try {
    const issue = "https://linear.app/acme/issue/ENG-1";
    expect(opensIn("linear")).toBe("browser");
    expect(appFor(issue)).toBeNull();
    setOpensIn("linear", "app");
    expect(appFor(issue)).toBe("linear://linear.app/acme/issue/ENG-1");
    expect(appFor("https://github.com/owner/repo")).toBeNull();
    setOpensIn("linear", "browser");
    expect(appFor(issue)).toBeNull();
    expect(kept.get("zero.openLinks")).toBe("{}");
  } finally {
    Reflect.deleteProperty(globalThis, "localStorage");
  }
});
