/** Runs `step` on each item in turn, each after the last one ended: for steps that must not overlap. */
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
