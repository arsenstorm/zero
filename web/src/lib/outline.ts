// The conversation's outline (the Mac's MessageRail): a tick for each message of the user's, from zerod's `outline`.

export type Mark = { id: string; text: string; answer?: string | null };

// Ten px apart, down to seven when there are many; past that, each tick stands for a run of messages, and moving
// within a tick's zone goes through its run. `height`: the rail's; the ticks take 80% of it, centred.
export function layout(count: number, height: number) {
  const room = height * 0.8;
  const stride = Math.max(1, Math.ceil((count * 7) / Math.max(room, 1)));
  const groups: [number, number][] = [];
  for (let start = 0; start < count; start += stride) groups.push([start, Math.min(start + stride, count)]);
  const pitch = Math.max(7, Math.min(10, room / Math.max(groups.length, 1)));
  const top = (height - pitch * groups.length) / 2;
  return { groups, pitch, top };
}

// Under the pointer at `y`: the tick (its index in `groups`) and the message of its run, or null off the ticks.
export function pointAt(y: number, { groups, pitch, top }: ReturnType<typeof layout>) {
  if (!groups.length || y < top - pitch || y > top + pitch * (groups.length + 1)) return null;
  const tick = Math.min(Math.max(Math.floor((y - top) / pitch), 0), groups.length - 1);
  const [start, end] = groups[tick];
  const within = Math.min(Math.max((y - (top + pitch * tick)) / pitch, 0), 0.999);
  return { tick, mark: start + Math.floor(within * (end - start)) };
}
