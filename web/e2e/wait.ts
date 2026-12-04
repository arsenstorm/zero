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
export async function inTurn<T>(
  items: readonly T[],
  step: (item: T) => Promise<unknown>
): Promise<void> {
  const [first, ...rest] = items;
  if (items.length === 0) {
    return;
  }
  await step(first as T);
  return inTurn(rest, step);
}

/** 0, 1, … `count - 1`. */
export const upTo = (count: number, from = 0) =>
  Array.from({ length: count - from }, (_, i) => from + i);
