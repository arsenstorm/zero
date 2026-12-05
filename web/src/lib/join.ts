// A signed-in browser joins one of the account's machines (build-dev/web/accounts-plan.md, section 3): by the Secret
// Key (3a) or by a member's approval (3b), through the machine's relay. The account's list says where the machine is;
// it is not trusted, and the account server sees nothing of the join. Joined, the browser keeps the pairing as a pair
// link leaves it (remote-link.ts), and the page opens the machine's tasks.

import {
  dropKeys,
  keptKey,
  type Machine,
  machines,
  passkeyKeeps,
  secretKeyLine,
  session as signedIn,
} from "./account";
import { browserName } from "./browser-name";
import { must } from "./must";
import { JOINED } from "./remote";
import { keep, newKey, pairing, session } from "./remote-link";
import { symbolsOf } from "./secret-key";
import { fromBase64 } from "./signing";
import { linkLost, zero } from "./zero";

const ERROR = /^Error: /u;
const HTTP_URL = /^http/u;
const TRAILING_SLASH = /\/$/u;
const WS_URL = /^ws/u;

/** The Secret Key as typed, checked for its shape before anything is dialled. */
export const keyProblem = (typed: string) => {
  if (symbolsOf(typed)) {
    return null;
  }
  return starts(typed, "ZB")
    ? // The account's other secret, in the same shape (apps/account newCode): said as what it is, with the way on.
      "That is your backup code (ZB-). It signs you in to your account if you lose your passkeys, and never joins a machine. Your Secret Key starts with Z1- and is in your Zero Secret Key file. Lost it? Ask on a machine already in; then, on your account page there, choose New Secret Key."
    : "That isn't a Secret Key: Z1- and then 26 letters and digits, as your Zero Secret Key file has it.";
};
const starts = (typed: string, mark: string) =>
  typed.toUpperCase().replace(/[\s-]/gu, "").startsWith(mark);

/** A Secret Key typed where the backup code goes: stopped here, as the account server must never have one. Anything
 *  else is the server's to check. */
export const codeProblem = (typed: string) =>
  starts(typed, "Z1")
    ? "That is your Secret Key (Z1-). It joins a machine, and never signs you in. Your backup code starts with ZB- and is in the file Zero backup code."
    : null;

// The checks' switch, in a dev build only (as zero.checks.relayed): the join answered by the mock's ops (`mockJoin`,
// `mockJoinState`), then paired by the mock's code. A production build drops it.
const checks = () =>
  import.meta.env.DEV && localStorage.getItem("zero.checks.join") === "1";

async function mock<T>(
  op: string,
  fields: Record<string, unknown>
): Promise<T> {
  const answer = await (
    await fetch("/op", {
      method: "POST",
      body: JSON.stringify({ op, ...fields }),
    })
  ).json();
  if (!answer.ok) {
    throw new Error(String(answer.error).replace(ERROR, ""));
  }
  return answer.result as T;
}

/** The machine's words for a key it didn't take (the close after message 3). */
export const KEY_REFUSED =
  "The machine didn't take that Secret Key: check it against your Zero Secret Key file";

/** Joined with the Secret Key the signed-in passkey keeps for the machine (design-passkey-join.md, step 2). Not
 *  opened: no proof is sent. Refused by the machine: its blob is dropped, never tried again (zerod counts failed
 *  proofs). A timeout or a relay out of reach drops nothing. Failed, the page asks for the key as before. */
export async function joinKept(
  machine: Machine,
  join: (machine: Machine, typed: string) => Promise<void> = joinByKey
): Promise<void> {
  const typed = await keptKey(machine.signing);
  if (!typed) {
    throw new Error(
      "Your passkey couldn't open this machine's Secret Key. Type it instead"
    );
  }
  try {
    await join(machine, typed);
  } catch (e) {
    if (e instanceof Error && e.message === KEY_REFUSED) {
      await dropKeys(machine.signing, true);
      throw new Error(
        "The machine didn't take the Secret Key your passkey kept. Type the one in your Zero Secret Key file",
        { cause: e }
      );
    }
    throw e;
  }
}

/** The machine this browser joined last (its signing key, public), so a passkey sign-in joins that one again. */
export const LAST_JOINED = "zero.lastJoined";

/** After a passkey sign-in: joined at once, with no Join click. The user's target (2026-12-05: "sign in with a passkey
 *  = in"), over the design's one-click rule. Only with the passkey's PRF (its kept keys: none without it). Every listed
 *  machine it keeps a key for and this browser has no pairing with, one after another; the one this browser joined
 *  last before goes last, so it ends in use (each join's pairing is put in use as it is kept). Over a link that is in,
 *  the others are joined and the one in use, and the last joined, are put back: null, nothing to open. Else "in" once
 *  any one joined; none: the first that failed and why, for its Join screen; nothing to join: null. */
export async function joinAfterPasskey(
  join: (machine: Machine, typed: string) => Promise<void> = joinByKey,
  store: Pick<typeof pairing, "all" | "get" | "use"> = pairing
): Promise<"in" | { machine: Machine; said: string } | null> {
  const s = zero.state;
  const wasIn = s.status !== "pairing" && !linkLost(s);
  // In without the relay (zerod's own page): its link isn't a pairing, and one kept here would take its place.
  if (wasIn && !s.relayed) {
    return null;
  }
  const [have, now] = await Promise.all([
    store.all().catch(() => []),
    wasIn ? store.get() : undefined,
  ]);
  const paired = new Set(have.map((p) => p.mac));
  const last = localStorage.getItem(LAST_JOINED);
  const kept = (await machines())
    .filter((m) => passkeyKeeps(m.signing) && !paired.has(m.mac))
    .sort((a, b) => Number(a.signing === last) - Number(b.signing === last));
  let joined = false;
  let failed: { machine: Machine; said: string } | null = null;
  const tryJoin = async (machine: Machine) => {
    try {
      await joinKept(machine, join);
      joined = true;
    } catch (e) {
      failed ??= { machine, said: e instanceof Error ? e.message : String(e) };
    }
  };
  // One after another: each its own link to its machine's relay, and the pairing in use is the last one kept.
  await kept.reduce(
    (before, machine) => before.then(() => tryJoin(machine)),
    Promise.resolve()
  );
  if (wasIn) {
    if (joined && now) {
      await store.use(now.mac).catch(() => null);
    }
    if (last) {
      localStorage.setItem(LAST_JOINED, last);
    }
    return null;
  }
  return joined ? "in" : failed;
}

/** 3a: in once the machine has checked the proof made from the key. The key never leaves this page. */
export async function joinByKey(
  machine: Machine,
  typed: string
): Promise<void> {
  const symbols = symbolsOf(typed);
  if (!symbols) {
    throw new Error(keyProblem(typed) ?? "That isn't a Secret Key");
  }
  if (checks()) {
    const { code } = await mock<{ code: string }>("mockJoin", {
      way: "key",
      mac: machine.mac,
      symbols,
    });
    return zero.pair(code);
  }
  await dial(machine, 0, symbols, {
    refused: KEY_REFUSED,
    // In, the machine is handed the key with its pair (the pair it holds: kept at once, no Allow), so a passkey signed
    // in on a browser already in can seal it later (accountKey). Signed out, it is handed nothing.
    hand: () =>
      signedIn().then((s) =>
        s ? secretKeyLine(symbols, machine.signing, s.user.email) : null
      ),
    // Closed after message 1: zerod keeps no Secret Key on a Mac until a page sets it there, or 10 asks and failed
    // proofs were made there in the past hour (PROTOCOL.md).
    early:
      "That machine didn't answer: it is off, keeps no Secret Key yet (set it on that machine's account page), or had too many tries in the past hour. Ask on it instead, or try again later",
  });
}

/**
 * 3b: a request in the machine's inbox; `shown` gets the code this page shows, which the member types there to admit.
 * In once a member admits it; refused, or the signal aborted, it ends.
 */
export async function joinByAsk(
  machine: Machine,
  shown: (code: string) => void,
  signal: AbortSignal
): Promise<void> {
  if (checks()) {
    const { ask, check } = await mock<{ ask: string; check: string }>(
      "mockJoin",
      { way: "ask", mac: machine.mac }
    );
    shown(check);
    // Asked again half a second after each answer, until the machine answers or the page gives up.
    const untilAnswered = async (): Promise<void> => {
      if (signal.aborted) {
        await mock("mockJoinState", { ask, cancel: true });
        throw new DOMException("Cancelled", "AbortError");
      }
      const state = await mock<{ state: string; code?: string }>(
        "mockJoinState",
        { ask }
      );
      if (state.state === "admitted") {
        return zero.pair(must(state.code, "The admitted join's code"));
      }
      if (state.state === "refused") {
        throw new Error("The machine refused this browser");
      }
      await new Promise((done) => setTimeout(done, 500));
      return untilAnswered();
    };
    return untilAnswered();
  }
  await dial(machine, 1, "", {
    shown,
    refused:
      "The machine refused this browser, or no one answered in 5 minutes. Ask again, or join with your Secret Key",
    // Closed after message 1: one request is open on it already, or 10 were made in the past hour.
    early:
      "That machine didn't answer: it is off, or has a request open already, or had too many. Try again later",
    signal,
  });
}

const UNREACHED =
  "Zero couldn't reach that machine's relay: check this device's connection, then try again";

/** How long a step of the join waits for the machine's word, in ms: then it ends saying so, to be tried again. An ask
 *  waits for a member's answer, which the machine gives up on after 5 minutes. */
export const WAIT = { answer: 20_000, ask: 6 * 60_000 };

/** How long a join waits for the machine's answer to the key it was handed, in ms: then it is in all the same. */
const HANDED = 5000;

interface Way {
  // Closed after message 1, with no message 2: the machine is off, or won't take this way now.
  early: string;
  // By the Secret Key: the line that hands the machine the key once in, or null for none.
  hand?: () => Promise<Record<string, unknown> | null>;
  refused: string;
  // 3b: the six digits, once message 3 is sent.
  shown?: (code: string) => void;
  signal?: AbortSignal;
}

/**
 * The join's Noise XX to the machine through its relay (web/PROTOCOL.md, "Joining by the Secret Key or a member's
 * approval"). The wasm (web/noise) pins the machine's Noise key and network from the list and checks its record in
 * message 2; by the Secret Key it derives the admit key, signs P and checks E, so neither the key nor the handshake
 * hash leaves it. In once the first line says so; kept as a pair link's pairing (no code), then the page reaches it
 * as any paired browser does.
 */
async function dial(
  machine: Machine,
  way: 0 | 1,
  symbols: string,
  then: Way
): Promise<void> {
  // As this browser keeps it (remote-link.ts newKey); `privateKey` a non-extractable handle for this handshake.
  const { publicKey, kept, privateKey } = await newKey();
  const x = await session();
  const relay = machine.relay
    .replace(HTTP_URL, "ws")
    .replace(TRAILING_SLASH, "");
  const put = (data: Uint8Array) => {
    const at = x.alloc(Math.max(data.length, 1));
    new Uint8Array(x.memory.buffer, at, data.length).set(data);
    return [at, data.length] as const;
  };
  const out = (len: number) =>
    len < 0
      ? null
      : new Uint8Array(x.memory.buffer, x.noise_out(), len).slice();
  const notListed = () =>
    new Error("That machine isn't the one your account lists");
  // Given up while the key was made (the page left): nothing is dialled, so no ask reaches the machine.
  if (then.signal?.aborted) {
    throw new DOMException("Cancelled", "AbortError");
  }
  return new Promise<void>((resolve, reject) => {
    const socket = new WebSocket(`${relay}/phone/${machine.mac}`);
    socket.binaryType = "arraybuffer";
    let step = 0;
    let ended = false;
    // Joined but not kept: why, while the Mac is asked to forget this browser.
    let leaving: string | null = null;
    const unkept = (forgotten: boolean) =>
      new Error(
        `${leaving}. ${forgotten ? "Your machine has forgotten this browser" : "Remove this browser in Devices on your machine"}`
      );
    let quiet: ReturnType<typeof setTimeout> | undefined;
    const waitFor = (ms: number, why: string) => {
      clearTimeout(quiet);
      quiet = setTimeout(() => end(new Error(why)), ms);
    };
    const silent =
      "That machine didn't answer in time: it may be busy, or its link stalled. Try again";
    const end = (error?: Error) => {
      if (ended) {
        return;
      }
      ended = true;
      clearTimeout(quiet);
      socket.close();
      if (error) {
        reject(error);
      } else {
        resolve();
      }
    };
    // A line to the Mac on the joined session, in the wasm's frames (as remote-link.ts's `say`).
    const say = (request: Record<string, unknown>) => {
      const all = out(
        x.noise_seal(...put(new TextEncoder().encode(JSON.stringify(request))))
      );
      if (!all) {
        return;
      }
      const view = new DataView(all.buffer);
      for (let at = 0; at < all.length; ) {
        const n = view.getUint32(at);
        socket.send(all.slice(at + 4, at + 4 + n));
        at += 4 + n;
      }
    };
    waitFor(WAIT.answer, UNREACHED);
    then.signal?.addEventListener("abort", () =>
      end(new DOMException("Cancelled", "AbortError"))
    );
    socket.onopen = () => {
      const [mine] = put(fromBase64(publicKey));
      const [ephemeral] = put(crypto.getRandomValues(new Uint8Array(32)));
      // A listed key that is no base64 throws here, outside any catch: said now, not after the wait as the relay's.
      let listed: [number, number];
      try {
        listed = [
          put(fromBase64(machine.noise))[0],
          put(fromBase64(machine.signing))[0],
        ];
      } catch {
        return end(notListed());
      }
      const [pinned, network] = listed;
      const first = out(
        x.noise_join_start(mine, ephemeral, pinned, network, way)
      );
      if (!first) {
        return end(notListed());
      }
      step = 1;
      socket.send(first);
      waitFor(WAIT.answer, silent);
    };
    // Message 2 in, message 3 out: the machine's record checked, then this browser's name and the symbols.
    const answerSecond = async (frame: Uint8Array) => {
      step = 2;
      const re = out(x.noise_join_second(...put(frame)));
      if (!re) {
        return end(notListed());
      }
      const theirs = await crypto.subtle.importKey(
        "raw",
        re,
        { name: "X25519" },
        false,
        []
      );
      const se = new Uint8Array(
        await crypto.subtle.deriveBits(
          { name: "X25519", public: theirs },
          privateKey,
          256
        )
      );
      const third = out(
        x.noise_join_third(
          put(se)[0],
          ...put(new TextEncoder().encode(browserName(navigator.userAgent))),
          ...put(new TextEncoder().encode(symbols))
        )
      );
      if (!third) {
        return end(new Error(then.refused));
      }
      socket.send(third);
      step = 3;
      waitFor(
        then.shown ? WAIT.ask : WAIT.answer,
        then.shown ? then.refused : silent
      );
      if (then.shown) {
        const code = out(x.noise_join_code());
        if (!code) {
          return end(new Error("The machine's join code couldn't be read"));
        }
        then.shown(new TextDecoder().decode(code));
      }
    };
    // By the Secret Key, the machine proves it is in the network the key opens; by approval there is nothing to prove.
    const endorsed = (joined: { endorsement?: unknown }) =>
      way !== 0 ||
      (typeof joined.endorsement === "string" &&
        x.noise_join_endorsed(...put(fromBase64(joined.endorsement))) === 0);
    // In once the first line says so (and, by the Secret Key, the machine is endorsed).
    // Kept and read back before the page navigates: a write left uncommitted, or a key the browser gives back empty,
    // would bounce it to the Pair screen with the Mac keeping a Work browser that never comes back.
    const keepJoined = async (joined?: { endorsement?: unknown }) => {
      if (!joined) {
        throw new Error(then.refused);
      }
      if (!endorsed(joined)) {
        throw new Error(
          "That machine isn't in the network your Secret Key opens"
        );
      }
      step = 4;
      leaving = await keep({
        relay,
        mac: machine.mac,
        macKey: machine.noise,
        publicKey,
        ...kept,
      });
      if (!leaving) {
        localStorage.setItem(JOINED, publicKey);
        localStorage.setItem(LAST_JOINED, machine.signing);
        return handKey();
      }
      say({ op: "removeDevice", key: publicKey, id: 1 });
      setTimeout(() => end(unkept(false)), 5000);
    };
    // In: the key handed on the joined session, then done once the machine answers or after HANDED, whatever it says
    // (refused, it only keeps no copy). Never fails the join.
    const handKey = async () => {
      step = 5;
      const line = await then.hand?.().catch(() => null);
      if (!line) {
        return end();
      }
      say({ ...line, id: 2 });
      clearTimeout(quiet);
      quiet = setTimeout(() => end(), HANDED);
    };
    // A line on the joined session; null for a frame that holds none yet (empty, or the part of one).
    const lineIn = (frame: Uint8Array) => {
      if (!frame.length) {
        return null;
      }
      const n = x.noise_open(...put(frame));
      if (n === -2) {
        return null;
      }
      const line = out(n);
      if (!line) {
        throw new Error(then.refused);
      }
      return JSON.parse(new TextDecoder().decode(line)) as {
        joined?: { endorsement?: unknown };
        id?: unknown;
        ok?: boolean;
      };
    };
    // Past the first line, only an answer counts (events may come first): to forgetting this browser (id 1), or to the
    // key handed (id 2).
    const answered = (said: { id?: unknown; ok?: boolean }) => {
      if (leaving && said.id === 1) {
        end(unkept(!!said.ok));
      } else if (step === 5 && said.id === 2) {
        end();
      }
    };
    socket.onmessage = async (event) => {
      const frame = new Uint8Array(event.data as ArrayBuffer);
      try {
        if (step === 1) {
          return await answerSecond(frame);
        }
        const said = lineIn(frame);
        if (!said) {
          return;
        }
        if (step >= 4) {
          return answered(said);
        }
        await keepJoined(said.joined);
      } catch (error) {
        end(error instanceof Error ? error : new Error(String(error)));
      }
    };
    // Refused before it opened: the relay answers a machine not connected with an HTTP error the page can't read, as it
    // does nothing for a relay out of reach. Its status page, reached or not, tells which.
    let refused = false;
    socket.onerror = () => {
      // Once open, the close that follows says which step it ended at.
      if (step > 0) {
        return;
      }
      refused = true;
      fetch(`${relay.replace(WS_URL, "http")}/status`, {
        mode: "no-cors",
        cache: "no-store",
      }).then(
        // Opaque (no-cors): only that the relay answered at all, never its status, so the words claim no more.
        () =>
          end(
            new Error(
              "The relay answered but wouldn't link to that machine: most likely it is off or asleep, or Zero isn't running on it. Try again once it is"
            )
          ),
        () => end(new Error(UNREACHED))
      );
    };
    // The step a close came at says why: the relay unreached, the link ended early, or refused. Once the key was
    // handed, the join is in whatever comes.
    const closedAt = () => {
      if (leaving) {
        // After removeDevice, the link closed is its answer (zerod sends a removed device nothing more): forgotten.
        return unkept(true);
      }
      if (step === 5) {
        return;
      }
      if (step === 0) {
        return new Error(UNREACHED);
      }
      return new Error(step === 1 ? then.early : then.refused);
    };
    socket.onclose = () => refused || end(closedAt());
  });
}
