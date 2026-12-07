import { expect, test } from "bun:test";
import { linearUrl, refs, withRepos } from "./refs";

const teams = { ENG: "acme" };

test("a Linear id links by its team's workspace; an unknown team stays words", () => {
  expect(refs("Fix ENG-12 and OPS-3", { teams, github: [] })).toEqual([
    "Fix ",
    { text: "ENG-12", url: "https://linear.app/acme/issue/ENG-12" },
    " and OPS-3",
  ]);
  expect(linearUrl("OPS-3", teams)).toBeNull();
});

test("repo#N takes the one owner the task's links name, the exact address when known", () => {
  const github = ["https://github.com/acme/web/pull/20", "github/acme/web/7"];
  expect(refs("Merge web#20 (ENG-12)?", { teams, github })).toEqual([
    "Merge ",
    { text: "web#20", url: "https://github.com/acme/web/pull/20" },
    " (",
    { text: "ENG-12", url: "https://linear.app/acme/issue/ENG-12" },
    ")?",
  ]);
  expect(refs("web#21", { teams, github })).toEqual([
    { text: "web#21", url: "https://github.com/acme/web/issues/21" },
  ]);
});

test("repo#N with no owner known, or two, stays words", () => {
  expect(refs("web#20", { teams, github: [] })).toEqual(["web#20"]);
  const two = ["https://github.com/acme/web", "https://github.com/other/web"];
  expect(refs("web#20", { teams, github: two })).toEqual(["web#20"]);
});

test("owner/repo#N links on its own", () => {
  expect(refs("see acme/api#4.", { teams: {}, github: [] })).toEqual([
    "see ",
    { text: "acme/api#4", url: "https://github.com/acme/api/issues/4" },
    ".",
  ]);
});

test("never in code, an address or a longer word", () => {
  const known = {
    teams: { ENG: "acme", ABC: "acme" },
    github: ["github/acme/foo/1"],
  };
  for (const text of [
    "`ENG-12` and `foo#3`",
    "ENG-12x foo#12a xENG-1 foo#1#2",
    "https://linear.app/acme/issue/ENG-12",
    "https://github.com/acme/foo#12",
    "path/to/foo#1",
  ]) {
    expect(refs(text, known)).toEqual([text]);
  }
});

test("the connection's repos place repo#N; the task's own owner wins over a same-named one", () => {
  const none = {};
  expect(
    refs("see api#7", { teams: none, github: withRepos([], ["acme/api"]) })
  ).toEqual([
    "see ",
    { text: "api#7", url: "https://github.com/acme/api/issues/7" },
  ]);
  const own = ["https://github.com/me/api/pull/3"];
  expect(
    refs("see api#7", {
      teams,
      github: withRepos(own, ["acme/api", "acme/web"]),
    })
  ).toEqual([
    "see ",
    { text: "api#7", url: "https://github.com/me/api/issues/7" },
  ]);
  expect(withRepos(own, undefined)).toBe(own);
});
