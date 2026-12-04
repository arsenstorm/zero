// The checks' waits, one after another by nature: a poll looks again only after the last look, a stream gives its next
// chunk only after the last one, and steps spaced in time go in turn. No Bun here: Playwright's specs run under Node.

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** Looks every `every` ms until `done()` holds; past `ms`, fails with `late`. */
export async function pollUntil(
  done: () => boolean | Promise<boolean>,
  ms: number,
  { every = 20, late = "Not in time" } = {}
): Promise<void> {
  const end = Date.now() + ms;
  const look = async (): Promise<void> => {
    if (await done()) {
      return;
    }
    if (Date.now() > end) {
      throw new Error(late);
    }
    await sleep(every);
    return look();
  };
  return look();
}

/** Reads `reader` until the text read so far is `enough`; a stream that ends first fails, with what it said. */
export async function readUntil(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  enough: (text: string) => boolean,
  text = ""
): Promise<string> {
  if (enough(text)) {
    return text;
  }
  const { value, done } = await reader.read();
  if (done) {
    throw new Error(`The mock ended: ${text}`);
  }
  return readUntil(reader, enough, text + new TextDecoder().decode(value));
}

/** Runs `step` on each item in turn, each after the last one ended. */
export function inTurn<T>(
  items: Iterable<T>,
  step: (item: T) => Promise<unknown>
): Promise<void> {
  const list = [...items];
  const from = async (at: number): Promise<void> => {
    if (at >= list.length) {
      return;
    }
    await step(list[at] as T);
    return from(at + 1);
  };
  return from(0);
}

/** 0, 1, … `count - 1`. */
export const upTo = (count: number, from = 0) =>
  Array.from({ length: count - from }, (_, i) => from + i);

/** Looks up to `tries` times, `every` ms apart, until `done()`; it never fails itself: the check after it says why. */
export async function lookFor(
  done: () => boolean,
  tries: number,
  every: number
): Promise<void> {
  if (tries <= 0 || done()) {
    return;
  }
  await sleep(every);
  return lookFor(done, tries - 1, every);
}
