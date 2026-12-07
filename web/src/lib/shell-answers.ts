import { haptic } from "./app-shell";
import { keepClose } from "./closes";
import { errorText, zero } from "./zero";

// A notification's answer or reply, made in the page: Zero for iPhone's and Zero for Mac's (lib/app-only.ts,
// lib/mac-only.ts), each loaded only in its app. The app sends {type:'answer', ask, option | text} or
// {type:'reply', session, text}; nothing is brought forward and the page stays where it is.
interface Said {
  ask?: unknown;
  option?: unknown;
  session?: unknown;
  text?: unknown;
}

// Once the link is up: the app's events come before it is, from a notification that opened the app.
const linked = () =>
  new Promise<void>((resolve) => {
    if (zero.state.status === "ready") {
      return resolve();
    }
    const off = zero.subscribe(() => {
      if (zero.state.status === "ready") {
        off();
        resolve();
      }
    });
  });

/** A notification's answer as the card makes it: an option picked, an option's words, or a reply alone. */
export function answerCall(
  option: unknown,
  text: unknown
):
  | { op: "choose"; option: number }
  | { op: "answer"; option: number; text: string }
  | { op: "reply"; text: string }
  | null {
  const words = typeof text === "string" ? text.trim() : "";
  if (typeof option === "number" && Number.isInteger(option) && option >= 0) {
    return words
      ? { op: "answer", option, text: words }
      : { op: "choose", option };
  }
  return words ? { op: "reply", text: words } : null;
}

/** The id as this page knows it: a notification comes from the task's own Mac, the page may see it mirrored
 *  (`<id>@<that Mac>`) through another. */
export const pageId = (id: string, known: string[]) =>
  known.includes(id) ? id : (known.find((k) => k.startsWith(`${id}@`)) ?? id);

function sendAnswer(
  id: string,
  call: NonNullable<ReturnType<typeof answerCall>>
) {
  switch (call.op) {
    case "choose":
      return zero.choose(id, call.option);
    case "answer":
      return zero.answer(id, call.option, call.text);
    default:
      return zero.reply(id, call.text);
  }
}

export async function answered({ ask, option, text }: Said) {
  const call = answerCall(option, text);
  if (!(call && typeof ask === "string" && ask)) {
    return keepClose(
      `A notification's answer wasn't sent: no ask or answer in it`
    );
  }
  await linked();
  const id = pageId(
    ask,
    zero.state.asks.map((a) => a.id)
  );
  sendAnswer(id, call).then(
    () => haptic("success"),
    (e) =>
      keepClose(`A notification's answer to ${id} was refused: ${errorText(e)}`)
  );
}

export async function replied({ session, text }: Said) {
  const words = typeof text === "string" ? text.trim() : "";
  if (!(typeof session === "string" && session && words)) {
    return keepClose(
      `A notification's reply wasn't sent: no task or words in it`
    );
  }
  await linked();
  const { tasks, rows } = zero.state;
  const id = pageId(session, [
    ...tasks.map((t) => t.id),
    ...rows.map((r) => r.session),
  ]);
  zero.queue(id, words).then(
    () => haptic("success"),
    (e) =>
      keepClose(`A notification's reply to ${id} was refused: ${errorText(e)}`)
  );
}
