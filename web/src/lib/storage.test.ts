import { expect, test } from "bun:test";
import { amount, byProject, clearConfirm, removeConfirm, type Worktree } from "./storage";

test("a clear's confirm names what goes, its size and what stays", () => {
  const uploads = { kind: "uploads", count: 3, size: 600, clear: { count: 1, size: 200, loses: "Archived tasks' pictures and files" }, keeps: { count: 2, size: 400, why: "Named by a live task, or from the last hour" } };
  expect(clearConfirm(uploads)).toEqual({ title: "Clear 1 file, 200 bytes?", detail: "Archived tasks' pictures and files. 2 files stay: named by a live task, or from the last hour." });
  const snapshots = { kind: "snapshots", count: 5, size: null, clear: { count: 3, size: null, loses: "Archived tasks lose rewind." }, keeps: { count: 0, size: null, why: "Live tasks rewind with them" } };
  expect(clearConfirm(snapshots)).toEqual({ title: "Clear 3 snapshots?", detail: "Archived tasks lose rewind." });
  expect(amount(snapshots, "snapshots")).toBe("5 snapshots");
  expect(amount(uploads, "uploads")).toBe("600 bytes");
});

test("a worktree's confirm names its folder, size, lost changes and the branch that stays", () => {
  const w: Worktree = { path: "/r/.claude/worktrees/fix", project: "/r", branch: "fix", tasks: [], size: 2048, dirty: true, unpushed: 1, removable: true, force: true, why: null };
  expect(removeConfirm(w)).toEqual({
    title: "Remove the worktree fix, 2 KB?",
    detail: "Its folder goes: /r/.claude/worktrees/fix. Its uncommitted changes and new files go with it. The branch fix stays, with its commits.",
  });
  const unknown = { ...w, dirty: false, unpushed: null, why: "Couldn't tell what's only here: removed only with force" };
  expect(removeConfirm(unknown).detail).toBe("Its folder goes: /r/.claude/worktrees/fix. Couldn't tell what's only here: removed only with force. The branch fix stays, with its commits.");
  expect(byProject([w, { ...w, path: "/s/x", project: "/s" }, { ...w, path: "/r/y" }]).map(([p, l]) => [p, l.length])).toEqual([["/r", 2], ["/s", 1]]);
});
