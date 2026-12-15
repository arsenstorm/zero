// A task's page is /t/<id>: the id of the task a path opens, if it opens one. The router writes a param's reserved
// characters encoded and reads its path back with decodeURI, which leaves them so: another machine's task
// (`<id>@<machine>`) comes as `<id>%40<machine>` unless the router lets `@` stand (router.tsx). Decoded here either way.
const TASK_ID_PATH = /^\/t\/(?<task>[^/]+)/u;
export const taskIn = (path: string) => {
  const id = path.match(TASK_ID_PATH)?.[1];
  try {
    return id && decodeURIComponent(id);
  } catch {
    return id;
  }
};
