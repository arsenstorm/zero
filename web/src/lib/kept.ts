// What a task's page holds for one task (an error it said, a refusal, rows it read). The page is not made again as the
// task changes, so each is kept with the task it was for and read only for that one: nothing of the last task's shows
// on the next, and an answer late for a task left behind changes nothing on the one open.
export type Kept<T> = { id: string; value: T } | null;

export const forTask = <T>(kept: Kept<T>, id: string): T | null =>
  kept && kept.id === id ? kept.value : null;
