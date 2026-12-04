// React keys for a list whose items have no id of their own: each item's text, after how many times the same text
// came before it, so equal items stay apart and an item keeps its key when others come or go before a later twin.
export function withKeys<T>(
  items: readonly T[],
  text: (item: T) => string = String
): { key: string; item: T }[] {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const t = text(item);
    const before = seen.get(t) ?? 0;
    seen.set(t, before + 1);
    return { key: `${before}:${t}`, item };
  });
}
