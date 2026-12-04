// Runs `step` on each item in turn, each after the last one ended (src/lib/in-turn.ts, for these Node scripts).
export function inTurn(items, step) {
  const list = [...items];
  const from = async (at) => {
    if (at >= list.length) {
      return;
    }
    await step(list[at]);
    return from(at + 1);
  };
  return from(0);
}
