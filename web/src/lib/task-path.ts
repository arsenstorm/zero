// A task's page is /t/<id>: the id of the task a path opens, if it opens one.
const TASK_ID_PATH = /^\/t\/(?<task>[^/]+)/u;
export const taskIn = (path: string) => path.match(TASK_ID_PATH)?.[1];
