// /link (PLAN "add a new machine" 7): `zero login` shows a one-time code, as `gh auth login` does, and the user enters
// it here. The account server gives back the machine that registered it (POST /api/auth/zero/link/redeem); the page
// dials that machine with the code as its pair code, then Add's rows run on the page (add-machine.tsx). The code is
// never put in an address, a query or the history: it goes in a POST body and to the machine over Noise only.

/** The code's symbols, as the account server and zerod take it: the Secret Key's alphabet, no 0, 1, I, O or U. */
export const ALPHABET = "23456789ABCDEFGHJKLMNPQRSTVWXYZ";
const SPACES_DASHES = /[\s-]/gu;

/** The code as typed (any case, dashes and spaces dropped), as the 8 symbols the machine takes; null if it isn't one. */
export function canonical(typed: string): string | null {
  const code = typed.toUpperCase().replace(SPACES_DASHES, "");
  return code.length === 8 && [...code].every((c) => ALPHABET.includes(c))
    ? code
    : null;
}

export const codeProblem = (typed: string) =>
  canonical(typed)
    ? null
    : "Enter the 8 letters and digits your terminal shows, as WDJB-MJHT.";

/** A place as Cloudflare names it: the country's code, and the city when it knows. Null when unknown. */
export type Place = { country: string; city?: string | null } | null;

/** The machine as it registered its code: its name and kind come from it alone (unvouched), the time and the places
 *  from the account server. */
export interface Redeemed {
  from: Place;
  here: Place;
  kind: string;
  mac: string;
  madeAt: number;
  name: string;
  noise: string;
  relay: string;
  signing: string;
}

export type Redeem =
  | { ok: true; machine: Redeemed }
  | { ok: false; signIn: boolean; said: string };

export const USED = "That code was used. Run zero login again.";
export const UNKNOWN = "No machine has that code. Run zero login again.";
export const LIMITED = "Too many tries. Wait a minute, then try again.";
const UNREACHED =
  "Zero couldn't reach the account server. Check this device's connection, then try again.";

/** The account server's answer in the page's words. A session gone goes back to the sign-in. */
export function redeemAnswer(
  status: number,
  body: { code?: string; message?: string } | null
): Redeem | null {
  if (status === 200) {
    return null;
  }
  if (status === 401) {
    return {
      ok: false,
      signIn: true,
      said: "Sign in again to add the machine.",
    };
  }
  if (status === 429) {
    return { ok: false, signIn: false, said: LIMITED };
  }
  if (body?.code === "LINK_USED") {
    return { ok: false, signIn: false, said: USED };
  }
  if (body?.code === "LINK_UNKNOWN") {
    return { ok: false, signIn: false, said: UNKNOWN };
  }
  return {
    ok: false,
    signIn: false,
    said: body?.message ?? `The account server said no (${status}).`,
  };
}

/** The code redeemed by this session: the machine, or why not. Never throws. */
export async function redeem(
  code: string,
  post: typeof fetch = fetch
): Promise<Redeem> {
  try {
    const response = await post("/api/auth/zero/link/redeem", {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ code }),
    });
    const body = await response.json().catch(() => null);
    return (
      redeemAnswer(response.status, body) ?? {
        ok: true,
        machine: body as Redeemed,
      }
    );
  } catch {
    return { ok: false, signIn: false, said: UNREACHED };
  }
}

const countryName = (code: string) => {
  try {
    return new Intl.DisplayNames("en", { type: "region" }).of(code) ?? code;
  } catch {
    return code;
  }
};
const placeName = (p: NonNullable<Place>) => p.city || countryName(p.country);

const ago = (ms: number) => {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 5) {
    return "just now";
  }
  if (s < 60) {
    return `${s} seconds ago`;
  }
  const m = Math.round(s / 60);
  if (m < 60) {
    return m === 1 ? "a minute ago" : `${m} minutes ago`;
  }
  const h = Math.round(m / 60);
  if (h < 24) {
    return h === 1 ? "an hour ago" : `${h} hours ago`;
  }
  const d = Math.round(h / 24);
  return d === 1 ? "a day ago" : `${d} days ago`;
};

/** "Code made 40 seconds ago from London". */
export const madeWords = (madeAt: number, from: Place, now = Date.now()) =>
  `Code made ${ago(now - madeAt)}${from ? ` from ${placeName(from)}` : ""}`;

/** Whether the code came from another network than this page's: a country, or a city both name, differ. Unknown
 *  (either place missing) isn't a difference. */
export const otherNetwork = (from: Place, here: Place) =>
  !!(from && here) &&
  (from.country !== here.country ||
    (!!from.city && !!here.city && from.city !== here.city));

/** The page's steps. Each event moves it on; `reload` is where the one real reload goes: after a sign-in here (back to
 *  the code), and after Add is done (into the app). Never on a refused code, a Cancel or a row that failed. */
export type Step =
  | { kind: "signIn" }
  | { kind: "code"; said?: string }
  | { kind: "pairing"; machine: Redeemed }
  | { kind: "add"; machine: Redeemed };
export type Event =
  | { type: "signedIn" }
  | { type: "redeemed"; answer: Redeem }
  | { type: "paired" }
  | { type: "pairRefused"; said: string }
  | { type: "cancel" }
  | { type: "done" };

export function next(
  step: Step,
  event: Event
): { step: Step; reload?: "/link" | "/" } {
  switch (event.type) {
    case "signedIn":
      return { step: { kind: "code" }, reload: "/link" };
    case "redeemed": {
      const { answer } = event;
      if (answer.ok) {
        return { step: { kind: "pairing", machine: answer.machine } };
      }
      return {
        step: answer.signIn
          ? { kind: "signIn" }
          : { kind: "code", said: answer.said },
      };
    }
    case "paired":
      return step.kind === "pairing"
        ? { step: { kind: "add", machine: step.machine } }
        : { step };
    case "pairRefused":
      return { step: { kind: "code", said: event.said } };
    case "cancel":
      return { step: { kind: "code" } };
    case "done":
      return step.kind === "add" ? { step, reload: "/" } : { step };
    default:
      return { step };
  }
}

/** This browser taken off a machine it was paired with by the code, so a machine not added keeps nothing of it.
 *  Never fails: the pairing here is dropped after it either way. */
export async function forgetHere(n: {
  call: (op: string, fields?: Record<string, unknown>) => Promise<unknown>;
}) {
  try {
    const rows = ((await n.call("devices")) ?? []) as {
      key: string;
      you: boolean;
    }[];
    const me = rows.find((r) => r.you);
    if (me) {
      await n.call("removeDevice", { key: me.key });
    }
  } catch {
    // Not reached: its pairing waits there until the code's 5 minutes end, then zerod drops it.
  }
}

/** The reload, once a page's life: a second ask (a double click on Done) does nothing. */
export function once(go: (to: string) => void) {
  let gone = false;
  return (to: string) => {
    if (!gone) {
      gone = true;
      go(to);
    }
  };
}

/** Until the page's link is up on the machine (`on`, the short of its Noise key; null: any), or refused (the link's words), or
 *  `ms` go by (a machine waiting on the user's Allow holds up to 5 minutes). */
export function untilPaired(
  store: {
    state: { status: string; on?: string; refused?: string };
    subscribe: (listener: () => void) => () => unknown;
  },
  want: string | null,
  ms: number
): Promise<void> {
  return new Promise((paired, refused) => {
    let stop = () => undefined as unknown;
    const timer = setTimeout(() => {
      stop();
      refused(new Error("The machine didn't answer. Run zero login again."));
    }, ms);
    const look = () => {
      const s = store.state;
      if (s.status === "ready" && (want === null || s.on === want)) {
        clearTimeout(timer);
        stop();
        paired();
      } else if (s.refused) {
        clearTimeout(timer);
        stop();
        refused(new Error(s.refused));
      }
    };
    stop = store.subscribe(look);
    look();
  });
}
