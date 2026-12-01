// A signed-in browser joins one of the account's machines (build-dev/web/accounts-plan.md, section 3): by the Secret
// Key (3a) or by a member's approval (3b), through the machine's relay. The account's list says where the machine is;
// it is not trusted, and the account server sees nothing of the join. Joined, the browser keeps the pairing as a pair
// link leaves it (remote-link.ts), and the page opens the machine's tasks.

import type { Machine } from "./account";
import { symbolsOf } from "./secret-key";
import { zero } from "./zero";

/** The Secret Key as typed, checked for its shape before anything is dialled. */
export const keyProblem = (typed: string) =>
  symbolsOf(typed) ? null : "That isn't a Secret Key: Z1- and then 26 letters and digits, as your Emergency Kit has it.";

// The checks' switch, in a dev build only (as zero.checks.relayed): the join answered by the mock's ops (`mockJoin`,
// `mockJoinState`), then paired by the mock's code. A production build drops it.
const checks = () => import.meta.env.DEV && localStorage.getItem("zero.checks.join") === "1";

async function mock<T>(op: string, fields: Record<string, unknown>): Promise<T> {
  const answer = await (await fetch("/op", { method: "POST", body: JSON.stringify({ op, ...fields }) })).json();
  if (!answer.ok) throw new Error(String(answer.error).replace(/^Error: /, ""));
  return answer.result as T;
}

/** 3a: in once the machine has checked the proof made from the key. The key never leaves this page. */
export async function joinByKey(machine: Machine, typed: string): Promise<void> {
  const symbols = symbolsOf(typed);
  if (!symbols) throw new Error(keyProblem(typed)!);
  if (checks()) {
    const { code } = await mock<{ code: string }>("mockJoin", { way: "key", mac: machine.mac, symbols });
    return zero.pair(code);
  }
  throw new Error("This zero-beta doesn't take a join yet");
}

/**
 * 3b: the request shown on the machine with a code; `shown` gets the code this page shows, for the user to compare.
 * In once a member admits it; refused, or the signal aborted, it ends.
 */
export async function joinByAsk(machine: Machine, shown: (code: string) => void, signal: AbortSignal): Promise<void> {
  if (checks()) {
    const { ask, check } = await mock<{ ask: string; check: string }>("mockJoin", { way: "ask", mac: machine.mac });
    shown(check);
    while (!signal.aborted) {
      const state = await mock<{ state: string; code?: string }>("mockJoinState", { ask });
      if (state.state === "admitted") return zero.pair(state.code!);
      if (state.state === "refused") throw new Error("The machine refused this browser");
      await new Promise((done) => setTimeout(done, 500));
    }
    await mock("mockJoinState", { ask, cancel: true });
    throw new DOMException("Cancelled", "AbortError");
  }
  throw new Error("This zero-beta doesn't take a join yet");
}
