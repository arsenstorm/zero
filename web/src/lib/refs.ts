// Issue and pull request ids in plain words ("ENG-12", "acme/web#20", "web#20"), each with its page where Zero
// knows it: a Linear id by its team's workspace (zerod's linearTeams), a GitHub one by the owner the task's own
// links name for that repo. One it can't place stays words: a wrong page is worse than none.

export interface Known {
  // GitHub addresses the task knows (its follows, attributes, issues' PRs, words): where a repo's owner comes from.
  github: string[];
  // Linear team key to workspace ("ENG" -> "acme").
  teams: Record<string, string>;
}
export type Piece = string | { text: string; url: string };

// A GitHub address, or a follow's topic ("github/owner/repo/N") on a line of its own.
const GITHUB =
  /(?:https:\/\/github\.com\/|^github\/)(?<owner>[\w.-]+)\/(?<repo>[\w.-]+)(?:\/(?:(?:pull|issues)\/)?(?<number>\d+))?/gmu;
// Not inside a longer word, a path or an address: nothing word-like, "/", ".", "#" or ":" just before, and no
// word character, "#" or "-" just after.
const REF =
  /(?<![\w./#:-])(?:(?:(?<owner>[A-Za-z\d][\w.-]*)\/)?(?<repo>[A-Za-z\d][\w.-]*)#(?<number>\d+)|(?<ticket>[A-Z][A-Z\d]*-\d+))(?![\w#-])/gu;
const CODE = /(?<ticks>`+)[^`]*?\k<ticks>/gu;

export const linearUrl = (
  ticket: string,
  teams: Record<string, string> | undefined
) => {
  const space = teams?.[ticket.split("-")[0]];
  return space ? `https://linear.app/${space}/issue/${ticket}` : null;
};

// The GitHub addresses and topics in these words, for Known's `github`.
export const githubIn = (texts: (string | null | undefined)[]) =>
  texts.flatMap((t) => (t ? [...t.matchAll(GITHUB)].map((m) => m[0]) : []));

// The task's own GitHub addresses, then the connection's repos ("owner/repo") for the names they don't already
// place: a task's own owner wins over a same-named repo (a fork) elsewhere.
export function withRepos(own: string[], seen: string[] | undefined) {
  if (!seen?.length) {
    return own;
  }
  const named = new Set(
    own.flatMap((t) =>
      [...t.matchAll(GITHUB)].map((m) => (m.groups?.repo ?? "").toLowerCase())
    )
  );
  const more = seen.filter(
    (r) => !named.has((r.split("/")[1] ?? "").toLowerCase())
  );
  return more.length
    ? [...own, ...more.map((r) => `https://github.com/${r}`)]
    : own;
}

interface Repo {
  // A known exact address by "owner/number".
  exact: Map<string, string>;
  owners: Set<string>;
}
// Read once per list: a reply's every text node asks with the same one.
const read = new WeakMap<string[], Map<string, Repo>>();
function repos(github: string[]) {
  const kept = read.get(github);
  if (kept) {
    return kept;
  }
  const byName = new Map<string, Repo>();
  read.set(github, byName);
  for (const text of github) {
    for (const m of text.matchAll(GITHUB)) {
      const { owner = "", repo = "", number } = m.groups ?? {};
      const name = repo.toLowerCase();
      const known = byName.get(name) ?? { owners: new Set(), exact: new Map() };
      byName.set(name, known);
      known.owners.add(owner.toLowerCase());
      if (number && m[0].startsWith("https:")) {
        known.exact.set(`${owner.toLowerCase()}/${number}`, m[0]);
      }
    }
  }
  return byName;
}

function githubUrl(
  byName: Map<string, Repo>,
  owner: string | undefined,
  repo: string,
  number: string
) {
  const known = byName.get(repo.toLowerCase());
  const exact = (o: string) => known?.exact.get(`${o.toLowerCase()}/${number}`);
  if (owner) {
    return (
      exact(owner) ?? `https://github.com/${owner}/${repo}/issues/${number}`
    );
  }
  if (known?.owners.size !== 1) {
    return null;
  }
  const [only] = known.owners;
  // GitHub sends an issue's address on to the pull request of that number.
  return exact(only) ?? `https://github.com/${only}/${repo}/issues/${number}`;
}

function refsIn(
  text: string,
  byName: Map<string, Repo>,
  teams: Known["teams"]
) {
  const pieces: Piece[] = [];
  let at = 0;
  for (const m of text.matchAll(REF)) {
    const { owner, repo, number, ticket } = m.groups ?? {};
    const url = ticket
      ? linearUrl(ticket, teams)
      : githubUrl(byName, owner, repo, number);
    if (url) {
      pieces.push(text.slice(at, m.index), { text: m[0], url });
      at = m.index + m[0].length;
    }
  }
  pieces.push(text.slice(at));
  return pieces;
}

// The words as pieces: plain words, and each id Zero can place as its words and page. Code spans stay words.
export function refs(text: string, known: Known): Piece[] {
  const byName = repos(known.github);
  const pieces: Piece[] = [];
  let at = 0;
  for (const m of text.matchAll(CODE)) {
    pieces.push(...refsIn(text.slice(at, m.index), byName, known.teams), m[0]);
    at = m.index + m[0].length;
  }
  pieces.push(...refsIn(text.slice(at), byName, known.teams));
  // Adjacent words joined, empty ones dropped: as few pieces as the links need.
  return pieces.reduce<Piece[]>((all, p) => {
    const last = all.at(-1);
    if (typeof p === "string" && typeof last === "string") {
      all[all.length - 1] = last + p;
    } else if (p !== "") {
      all.push(p);
    }
    return all;
  }, []);
}
