#!/usr/bin/env python3
"""Copies what a zero-beta trial needs from the work Zero's folder into a zero-beta folder (switch-audit.md §3.1).

    scripts/copy-to-beta.py --to ~/.zero-beta [--from ~/.zero] [--lead ID]... [--replace] [--apply]
    scripts/copy-to-beta.py --self-check

A dry run by default: it prints what it would copy, as counts. --apply writes, then counts the copy again and fails if
the counts differ. It copies pads, Later, loops, workspaces, settings, git-signing-key, mcp-servers.json and the live
leads named by --lead (meta.json, transcript.jsonl, parked.json). It never copies follows, the inbox log, other
tasks or Keychain items, and never writes, locks or changes anything in --from: it only reads there.

Something already in --to is kept and reported, unless --replace: then it's moved to <to>/before-copy-<time>/ first,
under the same path. --apply refuses while a zerod runs on --to (it holds --to's zerod.lock while it copies).
It prints no file's content, pad title or secret: only counts, sizes and the names of the files below.
"""

import argparse
import fcntl
import json
import os
import shutil
import sys
import time

TREES = [("pads", "scratchpads"), ("later", "later"), ("loops", "loops")]
FILES = [("workspaces", "zerod/workspaces.json"), ("settings", "zerod/settings.json"),
         ("git-signing-key", "zerod/git-signing-key"), ("mcp-servers", "zerod/mcp-servers.json")]
# A lead's own files. Not pending.json (its queued messages: delivered in both Zeros), the held marker, stderr.log.
LEAD_FILES = ["meta.json", "transcript.jsonl", "parked.json"]
UNITS = {"pads": "pads", "later": "items", "loops": "loops", "workspaces": "workspaces", "mcp-servers": "servers", "lead": "files"}


def files_in(root):
    return [os.path.join(d, f) for d, _, fs in os.walk(root) for f in fs]


def size(paths):
    return sum(os.lstat(p).st_size for p in paths)


def mb(n):
    return f"{n / 1e6:.1f} MB"


def count(name, path):
    """What a reader counts in `path`: items, not files. None when it isn't there."""
    if not os.path.lexists(path):
        return None
    if name == "pads":
        return sum(1 for p in files_in(path) if p.endswith(".md") and f"{os.sep}.trash{os.sep}" not in p)
    if name == "later":
        return sum(1 for e in os.scandir(path) if e.is_dir() and not e.name.startswith(".") and os.path.isfile(os.path.join(e.path, "item.json")))
    if name == "loops":
        return sum(1 for e in os.scandir(path) if e.name.endswith(".md"))
    if name in ("workspaces", "mcp-servers"):
        with open(path, "rb") as f:
            return len(json.load(f))
    if name.startswith("lead "):
        return sum(1 for f in LEAD_FILES if os.path.isfile(os.path.join(path, f)))
    return 1


def same_file(a, b):
    if os.path.getsize(a) != os.path.getsize(b):
        return False
    with open(a, "rb") as x, open(b, "rb") as y:
        return x.read() == y.read()


def lead_problem(src, lead):
    meta_path = os.path.join(src, "zerod/sessions", lead, "meta.json")
    if not os.path.isfile(meta_path):
        return "isn't a live task (no sessions/<id>/meta.json)"
    with open(meta_path, "rb") as f:
        meta = json.load(f)
    if meta.get("provider") != "claude":
        return f"is a {meta.get('provider')} task: the trial is Claude only"
    if meta.get("parent"):
        return "is a worker, not a lead"
    return None


def copy_lead(src_dir, dst_dir):
    os.makedirs(dst_dir)
    for name in LEAD_FILES:
        src = os.path.join(src_dir, name)
        if os.path.isfile(src):
            shutil.copy2(src, os.path.join(dst_dir, name))
    # The work Zero may be mid-line in it: up to the last whole line only. A parked.json that then disagrees with the
    # transcript's lines is ignored by zerod, which replays the transcript (Session::load).
    path = os.path.join(dst_dir, "transcript.jsonl")
    if os.path.isfile(path):
        with open(path, "r+b") as f:
            end = f.seek(0, os.SEEK_END)
            keep = end
            while keep > 0:
                step = min(keep, 1 << 16)
                f.seek(keep - step)
                chunk = f.read(step)
                at = chunk.rfind(b"\n")
                if at >= 0:
                    keep = keep - step + at + 1
                    break
                keep -= step
            if keep != end:
                f.truncate(keep)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--to", required=True, help="the zero-beta folder (its zerod home is <to>/zerod)")
    parser.add_argument("--from", dest="src", default=os.path.expanduser("~/.zero"), help="the work Zero's folder")
    parser.add_argument("--lead", action="append", default=[], help="a live lead's task id; repeat for more")
    parser.add_argument("--replace", action="store_true", help="set aside what --to already has, then copy")
    parser.add_argument("--apply", action="store_true", help="write; without it, a dry run")
    args = parser.parse_args()

    src, dst = os.path.realpath(os.path.expanduser(args.src)), os.path.realpath(os.path.expanduser(args.to))
    work = os.path.realpath(os.path.expanduser("~/.zero"))
    inside = lambda a, b: a == b or a.startswith(b + os.sep)
    if inside(dst, src) or inside(src, dst) or inside(dst, work):
        sys.exit(f"copy-to-beta: --to {dst} overlaps --from {src} or ~/.zero: refused")
    if not os.path.isdir(os.path.join(src, "zerod")):
        sys.exit(f"copy-to-beta: {src} has no zerod folder: not a Zero folder")
    for lead in args.lead:
        if problem := lead_problem(src, lead):
            sys.exit(f"copy-to-beta: {lead} {problem}")

    plan = [(name, rel, "tree") for name, rel in TREES] + [(name, rel, "file") for name, rel in FILES]
    plan += [(f"lead {lead}", f"zerod/sessions/{lead}", "lead") for lead in args.lead]

    lock = None
    if args.apply:
        os.makedirs(os.path.join(dst, "zerod"), exist_ok=True)
        lock = open(os.path.join(dst, "zerod/zerod.lock"), "w")
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            sys.exit(f"copy-to-beta: a zerod runs on {dst}: stop it first")

    print(f"copy-to-beta: {src} -> {dst} ({'applying' if args.apply else 'dry run; --apply writes'})")
    stamp = time.strftime("%Y%m%d-%H%M%S")
    mismatches = 0
    for name, rel, kind in plan:
        s, d = os.path.join(src, rel), os.path.join(dst, rel)
        if not os.path.lexists(s):
            print(f"  {name:<24} not in {src}")
            continue
        if kind == "lead":
            paths = [os.path.join(s, f) for f in LEAD_FILES if os.path.isfile(os.path.join(s, f))]
        else:
            paths = files_in(s) if kind == "tree" else [s]
        n = count(name, s)
        what = f"{n} {UNITS.get(name.split()[0], 'file')}"
        line = f"  {name:<24} {what:<14} {len(paths):>5} files {mb(size(paths)):>10}"
        exists = os.path.lexists(d) and not (kind == "tree" and os.path.isdir(d) and not os.listdir(d))
        if exists and kind == "file" and same_file(s, d):
            print(f"{line}  same as {dst}'s")
            continue
        if exists and not args.replace:
            print(f"{line}  KEPT: {dst} has its own (--replace sets it aside)")
            continue
        verb = "set aside theirs, " if exists else ""
        if not args.apply:
            print(f"{line}  would {verb}copy")
            continue
        if exists:  # out of sessions/ and the rest, where zerod would read it as its own
            aside = os.path.join(dst, f"before-copy-{stamp}", rel)
            os.makedirs(os.path.dirname(aside), exist_ok=True)
            os.rename(d, aside)
        os.makedirs(os.path.dirname(d), exist_ok=True)
        partial = f"{d}.copying"
        if os.path.lexists(partial):  # a run before that failed midway
            shutil.rmtree(partial) if os.path.isdir(partial) else os.remove(partial)
        try:
            if kind == "tree":
                if os.path.isdir(d):
                    os.rmdir(d)  # empty: a zerod made it
                shutil.copytree(s, partial, symlinks=True)
            elif kind == "lead":
                copy_lead(s, partial)
            else:
                shutil.copy2(s, partial)
        except (OSError, shutil.Error) as error:
            # Its message names files (a pad's title): the kind of error only. The partial copy stays for a look.
            print(f"{line}  FAILED ({type(error).__name__}): run it again; {partial} holds what was copied")
            mismatches += 1
            continue
        os.rename(partial, d)
        got = count(name, d)
        ok = got in (n, count(name, s))  # a pad the work Zero made or removed during the copy
        mismatches += not ok
        print(f"{line}  {verb}copied: {got} in {dst}{'' if ok else f' MISMATCH (source {n})'}")
    print("  not copied: follows, the inbox log, other tasks, Keychain items (re-enter Linear, Slack and MCP values in Settings)")
    if args.lead:
        print("  the leads stay in the work Zero too: resume each in one Zero only, never in both")
    if lock:
        lock.close()
    sys.exit(1 if mismatches else 0)


def self_check():
    """`copy-to-beta.py --self-check`: the copy between two made-up folders, nothing of the user's."""
    import subprocess
    import tempfile
    root = tempfile.mkdtemp()
    src, dst = os.path.join(root, "work"), os.path.join(root, "beta")

    def put(rel, data=b"{}"):
        os.makedirs(os.path.dirname(os.path.join(src, rel)), exist_ok=True)
        with open(os.path.join(src, rel), "wb") as f:
            f.write(data)

    put("scratchpads/A.md", b"# A"), put("scratchpads/Tasks/t/B.md", b"# B"), put("scratchpads/.trash/C.md"), put("scratchpads/.index.json")
    put("later/x1/item.json"), put("later/x1/artifact.md", b"n"), put("loops/review.md", b"r"), put("loops/uses.jsonl", b"")
    put("zerod/workspaces.json", b"[{}, {}]"), put("zerod/settings.json"), put("zerod/git-signing-key", b"k"), put("zerod/mcp-servers.json", b"[{}]")
    put("zerod/following.json"), put("asks.jsonl", b"{}\n")
    put("zerod/sessions/lead1/meta.json", json.dumps({"provider": "claude", "parent": None}).encode())
    put("zerod/sessions/lead1/transcript.jsonl", b'{"a":1}\n{"b":2}\n{"torn'), put("zerod/sessions/lead1/pending.json", b"[]")
    put("zerod/sessions/work1/meta.json", json.dumps({"provider": "claude", "parent": "lead1"}).encode())
    run = lambda *a: subprocess.run([sys.executable, __file__, "--from", src, "--to", dst, *a], capture_output=True, text=True)
    assert run("--lead", "lead1").returncode == 0 and not os.path.exists(dst), "a dry run writes nothing"
    assert run("--lead", "work1", "--apply").returncode == 1 and not os.path.exists(dst), "a worker is refused"
    out = run("--lead", "lead1", "--apply")
    assert out.returncode == 0 and "MISMATCH" not in out.stdout, out.stdout + out.stderr
    for name, n in [("pads", 2), ("later", 1), ("loops", 1), ("workspaces", 2), ("mcp-servers", 1)]:
        assert f"copied: {n} in" in next(l for l in out.stdout.splitlines() if l.split()[0] == name), name
    has = lambda rel: os.path.exists(os.path.join(dst, rel))
    assert not has("zerod/following.json") and not has("asks.jsonl") and not has("zerod/sessions/lead1/pending.json")
    assert not has("zerod/sessions/work1") and has("scratchpads/.trash/C.md")
    with open(os.path.join(dst, "zerod/sessions/lead1/transcript.jsonl"), "rb") as f:
        assert f.read() == b'{"a":1}\n{"b":2}\n', "the torn last line is left out"
    assert oct(os.stat(os.path.join(dst, "zerod/git-signing-key")).st_mode & 0o777) == oct(os.stat(os.path.join(src, "zerod/git-signing-key")).st_mode & 0o777)
    os.remove(os.path.join(dst, "zerod/settings.json"))
    again = run("--lead", "lead1", "--apply", "--replace")
    assert again.returncode == 0 and any(os.path.isfile(os.path.join(dst, n, "zerod/sessions/lead1/meta.json")) for n in os.listdir(dst) if n.startswith("before-copy-")), again.stdout
    assert "copied" in next(l for l in again.stdout.splitlines() if l.split()[0] == "settings")
    assert os.listdir(os.path.join(dst, "zerod/sessions")) == ["lead1"], "nothing set aside where zerod reads tasks"
    with open(os.path.join(dst, "zerod/zerod.lock"), "w") as held:
        fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
        assert run("--apply").returncode != 0, "refused while a zerod holds the lock"
    shutil.rmtree(root)
    print("copy-to-beta: self-check passed")


if __name__ == "__main__":
    self_check() if sys.argv[1:] == ["--self-check"] else main()
