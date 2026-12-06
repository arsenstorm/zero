import { expect, test } from "bun:test";
import { whileInReach } from "./reach";

// An IntersectionObserver as the browser's: observe() reports the mark at once, even on one disconnected before.
class Watch {
  static inReach = true;
  static readonly live = new Set<Watch>();
  readonly report: (entries: { isIntersecting: boolean }[]) => void;
  constructor(report: (entries: { isIntersecting: boolean }[]) => void) {
    this.report = report;
  }
  observe() {
    Watch.live.add(this);
    queueMicrotask(() => {
      if (Watch.live.has(this)) {
        this.report([{ isIntersecting: Watch.inReach }]);
      }
    });
  }
  unobserve() {
    Watch.live.delete(this);
  }
  disconnect() {
    Watch.live.delete(this);
  }
}
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
const mark = {} as Element;

test("a page that lands after its watch was stopped doesn't watch again", async () => {
  Watch.inReach = true;
  let reads = 0;
  const pending: ((again: boolean) => void)[] = [];
  const load = () => {
    reads += 1;
    return new Promise<boolean>((resolve) => pending.push(resolve));
  };
  const as = Watch as unknown as typeof IntersectionObserver;
  // The page's effect: a page asked, then the effect replaced (its `earlier` changed) while the page comes in.
  const stop = whileInReach(mark, mark, "600px", load, as);
  await tick();
  expect(reads).toBe(1);
  stop();
  const next = whileInReach(mark, mark, "600px", load, as);
  await tick();
  expect(reads).toBe(2);
  // The first page lands: only the live watch asks for the next one.
  pending[0](true);
  await tick();
  expect(reads).toBe(2);
  pending[1](true);
  await tick();
  expect(reads).toBe(3);
  // Out of reach: no more.
  Watch.inReach = false;
  pending[2](true);
  await tick();
  expect(reads).toBe(3);
  next();
});

test("a page that failed isn't asked again until the page says so", async () => {
  Watch.inReach = true;
  let reads = 0;
  const stop = whileInReach(
    mark,
    mark,
    "600px",
    () => {
      reads += 1;
      return Promise.resolve(false);
    },
    Watch as unknown as typeof IntersectionObserver
  );
  await tick();
  await tick();
  expect(reads).toBe(1);
  stop();
});
