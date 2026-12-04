#!/usr/bin/env python3
"""Copies what a zero-beta trial needs from the work Zero's folder into a zero-beta folder (switch-audit.md §3.1).

    scripts/copy-to-beta.py --to ~/.zero-beta [--from ~/.zero] [--lead ID]... [--replace] [--apply]
    scripts/copy-to-beta.py --follows --from ~/.zero-old --to ~/.zero [--apply]    the retired Zero's follows (below)
    scripts/copy-to-beta.py --task ID [--task ID] [--workspaces] --from ~/.zero-old --to ~/.zero [--apply]
    scripts/copy-to-beta.py --list --from ~/.zero-old                              its live tasks, to name one
    scripts/copy-to-beta.py --self-check

A dry run by default: it prints what it would copy, as counts. --apply writes, then counts the copy again and fails if
the counts differ. It copies pads, Later, loops, workspaces, settings, git-signing-key, mcp-servers.json and the live
leads named by --lead (meta.json, transcript.jsonl, parked.json). It never copies follows, the inbox log, other
tasks or Keychain items, and never writes, locks or changes anything in --from: it only reads there.

Something already in --to is kept and reported, unless --replace: then it's moved to <to>/before-copy-<time>/ first,
under the same path. --apply refuses while a zerod runs on --to (it holds --to's zerod.lock while it copies).
It prints no file's content, pad title or secret: only counts, sizes and the names of the files below.

--follows is the other copy, after the cut: the retired Zero's follows, with the live Claude tasks that own them, their
watches and schedules, added to --to (which may be ~/.zero). The readings aren't carried: see `carry`. --task carries
one task by id the same way, live or archived, whatever it follows; --workspaces adds the workspaces --to doesn't have.
scripts/carry.sh runs these with zerod stopped and started again around the copy.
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


def copy_lead(src_dir, dst_dir, files=LEAD_FILES):
    os.makedirs(dst_dir)
    for name in files:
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


# ---- --follows: the retired Zero's follows, each with the live task that owns it (following.rs: a follow goes with
# its session, and one whose session is gone is dropped at the first poll). Only added to --to: its own tasks, follows,
# watches and schedules stay, and a task already there (a lead carried at the cut) gets its follows and nothing else.



def load(path, default):
    if not os.path.isfile(path):
        return default
    with open(path, "rb") as f:
        return json.load(f)


def tasks_in(root):
    return {e.name for e in os.scandir(root) if os.path.isfile(os.path.join(e.path, "meta.json"))} if os.path.isdir(root) else set()


def poll_key(topic):
    """following.rs `poll_key`, where a topic's reading is kept: a Linear thread is read with its issue."""
    return "/".join(topic.split("/")[:2]) if topic.startswith("linear/") else topic


def sign_in_map(src, dst):
    """The retired Zero's sign-in ids to --to's, by CLI and account label; and how many have no twin."""
    rows = lambda home: [(s.get("id"), s.get("cli"), s.get("label")) for s in load(os.path.join(home, "zerod/signins.json"), {}).get("signins", [])]
    theirs = {(cli, label): i for i, cli, label in rows(dst)}
    mapped = {i: theirs[(cli, label)] for i, cli, label in rows(src) if (cli, label) in theirs}
    return mapped, sum(1 for i, _, _ in rows(src) if i not in mapped)


def map_sign_ins(task_dir, mapped):
    """Renames the sign-in in a copied task: its transcript's signedIn changes and its parked summary. Whether it named
    one (0 or 1), and whether one with no twin. Only a line that is itself that change, never text inside a message."""
    named = unknown = False
    path = os.path.join(task_dir, "transcript.jsonl")
    if os.path.isfile(path):
        with open(path, "rb") as f, open(path + ".mapping", "wb") as out:
            for row in f:
                if b'"signedIn"' in row:
                    try:
                        change = json.loads(row).get("change") or {}
                    except (ValueError, AttributeError):
                        change = {}
                    old = change.get("signin") if change.get("type") == "signedIn" else None
                    if old:
                        named = True
                        unknown |= old not in mapped
                        if old in mapped:  # the line otherwise as it was, byte for byte
                            row = row.replace(b'"signin":' + json.dumps(old).encode(), b'"signin":' + json.dumps(mapped[old]).encode(), 1)
                out.write(row)
        shutil.copystat(path, path + ".mapping")
        os.replace(path + ".mapping", path)
    parked = os.path.join(task_dir, "parked.json")
    try:
        state = load(parked, {})
        old = state.get("summary", {}).get("signin")
    except (ValueError, AttributeError):
        old = None
    if old in mapped:
        state["summary"]["signin"] = mapped[old]
        times = os.stat(parked)
        with open(parked, "w") as f:
            json.dump(state, f, separators=(",", ":"), ensure_ascii=False)
        os.utime(parked, (times.st_atime, times.st_mtime))
    return named or bool(old), unknown or bool(old) and old not in mapped


def in_a_repo(folder):
    while folder != os.path.dirname(folder):
        if os.path.lexists(os.path.join(folder, ".git")):
            return True
        folder = os.path.dirname(folder)
    return False


def facts(task_dir):
    """A task's state, label, folder and workspace, for --list: from its parked summary, else its transcript's changes."""
    try:
        summary = load(os.path.join(task_dir, "parked.json"), {}).get("summary") or {}
    except (ValueError, AttributeError):
        summary = {}
    got = {"status": summary.get("status"), "label": summary.get("label") or summary.get("title"), "workspace": summary.get("workspace")}
    path = os.path.join(task_dir, "transcript.jsonl")
    if not summary and os.path.isfile(path):
        kinds = (b'"type":"status"', b'"type":"named"', b'"type":"title"', b'"type":"placed"')
        with open(path, "rb") as f:
            for row in f:
                if not any(k in row for k in kinds):
                    continue
                try:
                    change = json.loads(row).get("change") or {}
                except (ValueError, AttributeError):
                    continue
                kind = change.get("type")
                if kind == "status":
                    got["status"] = change.get("status")
                elif kind in ("named", "title"):
                    got["label"] = change.get("label") or change.get("title") or got["label"]
                elif kind == "placed":
                    got["workspace"] = change.get("workspace")
    return got


def list_tasks(src):
    """--list: the live tasks of `src`, for the user to name one. Labels are theirs to read: this is the one output
    that says more than counts and ids."""
    root = os.path.join(src, "zerod/sessions")
    for i in sorted(tasks_in(root)):
        meta, got = load(os.path.join(root, i, "meta.json"), {}), facts(os.path.join(root, i))
        worker = " (a worker)" if meta.get("parent") else ""
        print(f"{i}  {got['status'] or '?':<8} {got['workspace'] or 'zero':<22} {got['label'] or '(no label)'}{worker}  {meta.get('cwd') or ''}")
    print(f"{len(tasks_in(root))} live tasks, {len(tasks_in(os.path.join(src, 'zerod/archive')))} archived (not listed; --task takes those by id too)")


def carry(src, dst, apply, follows_too=False, named=(), workspaces=False):
    """Adds to --to from the retired Zero: with `follows_too` every follow and its live task; the `named` tasks, live
    or archived; with `workspaces` the workspaces --to lacks. Nothing --to has is changed or removed."""
    home, to = os.path.join(src, "zerod"), os.path.join(dst, "zerod")
    follows = load(os.path.join(home, "following.json"), {}).get("follows", [])
    live, there = tasks_in(os.path.join(home, "sessions")), tasks_in(os.path.join(to, "sessions"))
    archived = tasks_in(os.path.join(to, "archive"))  # carried once and archived here since: not a second time
    old_archive = tasks_in(os.path.join(home, "archive")) - live
    named = list(dict.fromkeys(named))
    if missing := [i for i in named if i not in live | old_archive]:
        sys.exit(f"copy-to-beta: no task {', '.join(missing)} in {src} (--list names its live ones)")
    where = lambda i: "sessions" if i in live else "archive"
    meta = {i: load(os.path.join(home, where(i), i, "meta.json"), {}) for i in live | set(named)}
    owners = {f["session"] for f in follows} if follows_too else set()
    others = sorted(i for i in owners & live if meta[i].get("provider") != "claude")
    carried = ((owners & live) - set(others) | set(named)) - archived
    leads = set()
    for i in sorted(carried):  # a worker's lead comes too: it's who the worker reports to
        while (i := meta[i].get("parent")) in live and i not in carried | leads and meta[i].get("provider") == "claude" and i not in archived:
            leads.add(i)
    carried |= leads
    orphans = sum(1 for i in carried if (p := meta[i].get("parent")) and p not in carried | there)
    ours_w = load(os.path.join(to, "workspaces.json"), [])
    new_w = [w for w in load(os.path.join(home, "workspaces.json"), []) if w.get("id") not in {o.get("id") for o in ours_w}] if workspaces else []

    kept = load(os.path.join(to, "following.json"), {})
    has = {(f["session"], f["topic"]) for f in kept.get("follows", [])}
    new = [f for f in follows if f["session"] in carried and (f["session"], f["topic"]) not in has]
    # A reading of its own for each, empty: the first poll after the start is then what later ones are told against
    # (following.rs `apply` tells nothing of a thing it has no reading of), so no carried task wakes for what
    # happened while no Zero polled. A follow with no reading entry at all would never be polled.
    targets = {poll_key(f["topic"]) for f in new} - set(kept.get("targets", {}))
    lists = {}
    for name in ("watches", "schedules"):
        ours = load(os.path.join(to, f"{name}.json"), [])
        ids = {row.get("id") for row in ours}
        lists[name] = (ours, [r for r in load(os.path.join(home, f"{name}.json"), []) if r.get("session") in carried and r.get("id") not in ids])
    overdue = sum(1 for r in lists["schedules"][1] if r.get("at", 0) <= time.time())
    quiet = sum(1 for r in lists["watches"][1] if r.get("quiet"))
    queued = sum(1 for i in carried - there if os.path.isfile(os.path.join(home, where(i), i, "pending.json")))
    mapped, unmatched = sign_in_map(src, dst)
    folders = {meta[i].get("cwd") or "" for i in carried - there}
    again_cmd = " ".join(["--follows"] * follows_too + ["--workspaces"] * workspaces + [f"--task {i}" for i in named])
    by_source = {}
    for f in new:
        by_source[f["topic"].split("/")[0]] = by_source.get(f["topic"].split("/")[0], 0) + 1

    verb = "carried" if apply else "would carry"
    if workspaces:
        print(f"  workspaces   {'added' if apply else 'would add'} {len(new_w)}{': ' + ', '.join(str(w.get('id')) for w in new_w) if new_w else ''}; the {len(ours_w)} here stay as they are")
    for i in named:
        place = "already here (archived): skipped" if i in archived else "already here: its follows only" if i in there else verb
        placed = facts(os.path.join(home, where(i), i))["workspace"]
        has_it = not placed or placed in {w.get("id") for w in ours_w + new_w}
        under = sorted(w for w in live if meta[w].get("parent") == i and w not in carried | there)
        print(f"  task {i}  {'live' if i in live else 'archived'} in {src}, {meta[i].get('provider')}: {place}"
              f"{'' if meta[i].get('provider') == 'claude' else '; its ' + str(meta[i].get('provider')) + ' conversation is not carried, only what Zero kept of it'}"
              f"{'' if has_it else '; its workspace is not here (--workspaces adds it): it would show in Zero' + chr(39) + 's own'}"
              f"{'; ' + str(len(under)) + ' live workers under it stay behind (name them with --task): ' + ', '.join(under) if under else ''}")
    print(f"  tasks        {verb} {len(carried - there)} (of them {len(leads - there)} the leads of carried workers); {len(carried & there)} already in {dst}: their follows only")
    print(f"  follows      {verb} {len(new)} ({', '.join(f'{n} {s}' for s, n in sorted(by_source.items())) or 'none'}); {len(targets)} things to poll anew")
    print(f"  watches      {verb} {len(lists['watches'][1])} ({quiet} tell their task when their file stays quiet); schedules {len(lists['schedules'][1])}, {overdue} overdue: each of those wakes its task at the start, said late")
    print(f"  skipped      {len(owners - live)} followers archived or gone; {len(owners & live & archived)} archived in {dst}; {len(others)} Codex or OpenCode tasks{': ' + ', '.join(others) if others else ''}")
    print(f"  sign-ins     {len(mapped)} of the retired Zero's map to an account here by label; {unmatched} don't")
    print(f"  folders      {sum(1 for c in folders if not os.path.isdir(c))} of {len(folders)} are gone; {sum(1 for c in folders if os.path.isdir(c) and not in_a_repo(c))} are in no repository")
    if queued:
        print(f"  note         {queued} tasks have messages queued in {src} (pending.json): not carried, they would wake them at the start")
    if orphans:
        print(f"  note         {orphans} workers' leads aren't live in {src}: carried without one")
    if not apply:
        print("  first poll   quiet: each thing is read once and nothing is told; what changed while no Zero polled is never told")
        print("  --apply needs this Zero's zerod stopped (every task idle first: stopping it stops their turns):")
        print("    launchctl bootout gui/$(id -u)/dev.withzero.zerod")
        print(f"    python3 {os.path.abspath(__file__)} {again_cmd} --from {src} --to {dst} --apply")
        print(f"  or all three in one, from a run card: sh {os.path.join(os.path.dirname(os.path.abspath(__file__)), 'carry.sh')} {again_cmd} --apply")
        print("    launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.withzero.zerod.plist")
        return 0

    stamp = os.path.join(dst, f"before-copy-{time.strftime('%Y%m%d-%H%M%S')}", "zerod")
    os.makedirs(stamp, exist_ok=True)

    def write(name, value):
        path = os.path.join(to, name)
        if os.path.isfile(path) and not os.path.exists(os.path.join(stamp, name)):  # a second run in the same second
            shutil.copy2(path, os.path.join(stamp, name))
        with open(path + ".copying", "w") as f:
            json.dump(value, f, separators=(",", ":"), ensure_ascii=False)
        os.replace(path + ".copying", path)

    signed = strangers = 0
    for i in sorted(carried - there):
        # Where it was: a live task live, an archived one in the archive with its marker (zerod indexes it at its start).
        os.makedirs(os.path.join(to, where(i)), exist_ok=True)
        # Made beside the tasks' folders and moved in whole: zerod takes every folder in them for a task, a half-made
        # one too (carry.sh starts zerod again whatever became of the copy).
        d, making = os.path.join(to, where(i), i), os.path.join(to, "carrying", i)
        if os.path.lexists(making):  # a run before that failed midway
            shutil.rmtree(making)
        os.makedirs(os.path.dirname(making), exist_ok=True)
        copy_lead(os.path.join(home, where(i), i), making, LEAD_FILES + ["archived.json"] * (where(i) == "archive"))
        named_one, unknown = map_sign_ins(making, mapped)
        signed, strangers = signed + named_one, strangers + unknown
        os.rename(making, d)
    # The tasks first: a follow written before its task would be dropped by a zerod that started in between.
    kept["follows"] = kept.get("follows", []) + new
    kept["targets"] = {**{key: {} for key in targets}, **kept.get("targets", {})}
    write("following.json", kept)
    for name, (ours, theirs) in lists.items():
        if theirs:
            write(f"{name}.json", ours + theirs)
    if new_w:
        write("workspaces.json", ours_w + new_w)

    # The self-check: the copy as a zerod will read it, counted again. Nothing is started.
    now = tasks_in(os.path.join(to, "sessions")) | tasks_in(os.path.join(to, "archive"))
    again = load(os.path.join(to, "following.json"), {})
    got = [f for f in again["follows"] if f["session"] in carried]
    want = [f for f in follows if f["session"] in carried]
    polled = all(poll_key(f["topic"]) in again["targets"] for f in got)
    spaces = {w.get("id") for w in load(os.path.join(to, "workspaces.json"), [])}
    ok = carried <= now and len(got) == len(want) and polled and all(w.get("id") in spaces for w in new_w)
    print(f"  in {dst} now: {len(carried & now)} of {len(carried)} tasks, {len(got)} of {len(want)} follows, each with a reading to poll: {'yes' if polled else 'NO'}{'' if ok else '  MISMATCH'}")
    print(f"  {signed} of the {len(carried - there)} copied tasks name a sign-in; {signed - strangers} run on an account here")
    if strangers:
        print(f"  {strangers} tasks name a sign-in with no account here: each runs on this Mac's own ~/.claude until given an account from its menu")
    print(f"  what {dst} had (following.json, watches.json, schedules.json, workspaces.json) is in {os.path.dirname(stamp)}")
    print("  start it again: launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.withzero.zerod.plist")
    return 0 if ok else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--to", help="the zero-beta folder (its zerod home is <to>/zerod)")
    parser.add_argument("--from", dest="src", default=os.path.expanduser("~/.zero"), help="the work Zero's folder")
    parser.add_argument("--lead", action="append", default=[], help="a live lead's task id; repeat for more")
    parser.add_argument("--follows", action="store_true", help="the retired Zero's follows and their tasks, added to --to")
    parser.add_argument("--task", action="append", default=[], help="a task of --from, live or archived, added to --to; repeat for more")
    parser.add_argument("--workspaces", action="store_true", help="the workspaces of --from that --to doesn't have, added")
    parser.add_argument("--list", action="store_true", help="the live tasks of --from: id, state, workspace, label, folder")
    parser.add_argument("--replace", action="store_true", help="set aside what --to already has, then copy")
    parser.add_argument("--apply", action="store_true", help="write; without it, a dry run")
    args = parser.parse_args()
    if args.list:
        return list_tasks(os.path.realpath(os.path.expanduser(args.src)))
    if not args.to:
        parser.error("--to is required")
    adding = args.follows or args.task or args.workspaces
    if adding and (args.lead or args.replace):
        parser.error("--lead and --replace are the trial copy's: not with --follows, --task or --workspaces")

    src, dst = os.path.realpath(os.path.expanduser(args.src)), os.path.realpath(os.path.expanduser(args.to))
    work = os.path.realpath(os.path.expanduser("~/.zero"))
    inside = lambda a, b: a == b or a.startswith(b + os.sep)
    if inside(dst, src) or inside(src, dst) or (inside(dst, work) and not adding):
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
    if adding:
        sys.exit(carry(src, dst, args.apply, args.follows, args.task, args.workspaces))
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
                map_sign_ins(partial, sign_in_map(src, dst)[0])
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
    follows_check()
    carry_check()
    print("copy-to-beta: self-check passed")


def follows_check():
    import subprocess
    import tempfile
    root = tempfile.mkdtemp()
    src, dst = os.path.join(root, "old"), os.path.join(root, "new")

    def put(home, rel, value):
        os.makedirs(os.path.dirname(os.path.join(home, rel)), exist_ok=True)
        with open(os.path.join(home, rel), "wb") as f:
            f.write(value if isinstance(value, bytes) else json.dumps(value, separators=(",", ":")).encode())

    task = lambda home, i, provider="claude", parent=None, where="sessions": put(home, f"zerod/{where}/{i}/meta.json", {"provider": provider, "parent": parent, "cwd": root})
    follow = lambda i, topic: {"session": i, "topic": topic, "mine": False, "about": [], "at": 1}
    signed = lambda i: b'{"at":31,"change":{"signin":"' + i.encode() + b'","type":"signedIn"}}\n'
    task(src, "lead"), task(src, "worker", parent="lead"), task(src, "plain"), task(src, "codex", provider="codex")
    task(src, "quiet"), task(src, "archived", where="archive"), task(src, "both")
    put(src, "zerod/sessions/plain/transcript.jsonl", signed("old1") + b'{"text":"{\\"signin\\":\\"old1\\",\\"type\\":\\"signedIn\\"}"}\n' + signed("old9"))
    put(src, "zerod/sessions/plain/parked.json", {"summary": {"signin": "old1"}})
    put(src, "zerod/sessions/plain/pending.json", [])
    put(src, "zerod/signins.json", {"signins": [{"id": "old1", "cli": "claude", "label": "a"}, {"id": "old9", "cli": "claude", "label": "z"}]})
    put(dst, "zerod/signins.json", {"signins": [{"id": "newer1", "cli": "claude", "label": "a"}]})
    put(src, "zerod/following.json", {"follows": [follow("worker", "github/o/r/1"), follow("plain", "linear/U-1/thread"), follow("plain", "slack/C1"),
        follow("codex", "github/o/r/2"), follow("archived", "github/o/r/3"), follow("both", "github/o/r/4"), follow("quiet2", "github/o/r/5")],
        "targets": {"github/o/r/1": {"state": {"old": 1}}}, "seen": {"plain": ["x"]}})
    put(src, "zerod/schedules.json", [{"id": "s1", "session": "plain", "at": 1, "text": "t"}, {"id": "s2", "session": "quiet", "at": 1, "text": "t"}])
    put(src, "zerod/watches.json", [{"id": "w1", "session": "worker", "file": "/x"}])
    task(dst, "own"), task(dst, "both"), task(dst, "quiet2", where="archive"), task(src, "quiet2")
    put(dst, "zerod/sessions/both/transcript.jsonl", b"theirs\n")
    put(dst, "zerod/following.json", {"follows": [follow("own", "slack/C1")], "targets": {"slack/C1": {"state": {"ts": "9"}}}})
    put(dst, "zerod/schedules.json", [{"id": "s0", "session": "own", "at": 5, "text": "t"}])
    before = {p: open(p, "rb").read() for p in files_in(src)}
    run = lambda *a: subprocess.run([sys.executable, __file__, "--follows", "--from", src, "--to", dst, *a], capture_output=True, text=True)
    dry = run()
    assert dry.returncode == 0 and "would carry 3 " in dry.stdout and "codex" in dry.stdout, dry.stdout + dry.stderr
    assert not os.path.exists(os.path.join(dst, "zerod/sessions/plain")), "a dry run writes nothing"
    out = run("--apply")
    assert out.returncode == 0 and "MISMATCH" not in out.stdout and "1 of the 3 copied tasks name a sign-in" in out.stdout and "1 tasks name a sign-in with no" in out.stdout, out.stdout + out.stderr
    assert tasks_in(os.path.join(dst, "zerod/sessions")) == {"own", "both", "lead", "worker", "plain"}, "not the Codex, quiet or archived one"
    got = load(os.path.join(dst, "zerod/following.json"), {})
    assert len(got["follows"]) == 5 and "seen" not in got
    assert got["targets"] == {"slack/C1": {"state": {"ts": "9"}}, "github/o/r/1": {}, "github/o/r/4": {}, "linear/U-1": {}}, got["targets"]
    assert [r["id"] for r in load(os.path.join(dst, "zerod/schedules.json"), [])] == ["s0", "s1"]
    assert [r["id"] for r in load(os.path.join(dst, "zerod/watches.json"), [])] == ["w1"]
    with open(os.path.join(dst, "zerod/sessions/plain/transcript.jsonl"), "rb") as f:
        assert f.read() == signed("newer1") + b'{"text":"{\\"signin\\":\\"old1\\",\\"type\\":\\"signedIn\\"}"}\n' + signed("old9"), "only Zero's own lines, only a sign-in with a twin"
    assert load(os.path.join(dst, "zerod/sessions/plain/parked.json"), {})["summary"]["signin"] == "newer1"
    assert not os.path.exists(os.path.join(dst, "zerod/sessions/plain/pending.json")) and "1 tasks have messages queued" in dry.stdout
    with open(os.path.join(dst, "zerod/sessions/both/transcript.jsonl"), "rb") as f:
        assert f.read() == b"theirs\n", "a task already there keeps its own files"
    assert before == {p: open(p, "rb").read() for p in files_in(src)}, "the retired Zero's folder is only read"
    again = run("--apply")
    assert again.returncode == 0 and "carried 0 " in again.stdout and len(load(os.path.join(dst, "zerod/following.json"), {})["follows"]) == 5, again.stdout
    shutil.rmtree(root)


def carry_check():
    """--task, --workspaces, --list, --lead's sign-in, and scripts/carry.sh with a made-up launchctl."""
    import subprocess
    import tempfile
    root = tempfile.mkdtemp()
    src, dst = os.path.join(root, "old"), os.path.join(root, "new")

    def put(home, rel, value):
        os.makedirs(os.path.dirname(os.path.join(home, rel)), exist_ok=True)
        with open(os.path.join(home, rel), "wb") as f:
            f.write(value if isinstance(value, bytes) else json.dumps(value, separators=(",", ":")).encode())

    task = lambda home, i, where="sessions", **more: put(home, f"zerod/{where}/{i}/meta.json", {"provider": "claude", "parent": None, "cwd": root, **more})
    signed = b'{"at":31,"change":{"signin":"old1","type":"signedIn"}}\n'
    task(src, "wanted"), task(src, "helper", parent="wanted"), task(src, "other"), task(src, "put-away", where="archive"), task(src, "twice"), task(dst, "twice"), task(dst, "own")
    put(src, "zerod/sessions/wanted/transcript.jsonl", signed + b'{"at":32,"change":{"type":"placed","workspace":"work"}}\n')
    put(src, "zerod/sessions/wanted/parked.json", {"summary": {"signin": "old1", "label": "The wanted one", "workspace": "work", "status": "offline"}})
    put(src, "zerod/sessions/other/transcript.jsonl", b'{"at":1,"change":{"type":"named","label":"Another"}}\n{"at":2,"change":{"status":"idle","type":"status"}}\n')
    put(src, "zerod/archive/put-away/archived.json", {"task": "Put away", "at": 5}), put(src, "zerod/archive/put-away/transcript.jsonl", signed)
    put(dst, "zerod/sessions/twice/transcript.jsonl", b"theirs\n")
    put(src, "zerod/signins.json", {"signins": [{"id": "old1", "cli": "claude", "label": "a"}]})
    put(dst, "zerod/signins.json", {"signins": [{"id": "new1", "cli": "claude", "label": "a"}]})
    put(src, "zerod/workspaces.json", [{"id": "zero", "name": "Theirs"}, {"id": "work", "name": "Work", "glyph": "g"}])
    put(dst, "zerod/workspaces.json", [{"id": "zero", "name": "Mine"}])
    follow = lambda i, topic: {"session": i, "topic": topic, "mine": False, "about": [], "at": 1}
    put(src, "zerod/following.json", {"follows": [follow("wanted", "github/o/r/1"), follow("other", "github/o/r/2")], "targets": {"github/o/r/1": {"state": {"old": 1}}}})
    before = {p: open(p, "rb").read() for p in files_in(src)}
    run = lambda *a: subprocess.run([sys.executable, __file__, "--from", src, "--to", dst, *a], capture_output=True, text=True)
    read = lambda rel: open(os.path.join(dst, rel), "rb").read()

    listed = subprocess.run([sys.executable, __file__, "--from", src, "--list"], capture_output=True, text=True).stdout
    assert "The wanted one" in listed and "Another" in listed and "idle" in listed and "put-away" not in listed and "4 live tasks, 1 archived" in listed, listed
    assert run("--task", "nobody", "--apply").returncode != 0 and tasks_in(os.path.join(dst, "zerod/sessions")) == {"twice", "own"}, "an unknown id copies nothing"
    dry = run("--task", "wanted")
    assert dry.returncode == 0 and "its workspace is not here" in dry.stdout and "1 live workers under it stay behind" in dry.stdout and "The wanted" not in dry.stdout, dry.stdout + dry.stderr
    assert not os.path.exists(os.path.join(dst, "zerod/sessions/wanted")), "a dry run writes nothing"
    out = run("--task", "wanted", "--task", "put-away", "--task", "twice", "--workspaces", "--apply")
    assert out.returncode == 0 and "MISMATCH" not in out.stdout and "already here: its follows only" in out.stdout, out.stdout + out.stderr
    assert "its workspace is not here" not in out.stdout and "added 1: work" in out.stdout, out.stdout
    assert sorted(os.listdir(os.path.join(dst, "zerod/sessions"))) == ["own", "twice", "wanted"] and not os.listdir(os.path.join(dst, "zerod/carrying")), "nothing half-made where zerod reads tasks"
    assert tasks_in(os.path.join(dst, "zerod/sessions")) == {"twice", "own", "wanted"} and tasks_in(os.path.join(dst, "zerod/archive")) == {"put-away"}
    assert read("zerod/sessions/wanted/transcript.jsonl").startswith(b'{"at":31,"change":{"signin":"new1",') and read("zerod/sessions/twice/transcript.jsonl") == b"theirs\n"
    assert json.loads(read("zerod/archive/put-away/archived.json"))["task"] == "Put away" and b'"new1"' in read("zerod/archive/put-away/transcript.jsonl")
    assert json.loads(read("zerod/workspaces.json")) == [{"id": "zero", "name": "Mine"}, {"id": "work", "name": "Work", "glyph": "g"}], "theirs added whole, ours as it was"
    got = json.loads(read("zerod/following.json"))
    assert [f["session"] for f in got["follows"]] == ["wanted"] and got["targets"] == {"github/o/r/1": {}}, "its own follows, read anew; no other task's"
    again = run("--task", "wanted", "--task", "put-away", "--workspaces", "--apply")
    assert again.returncode == 0 and "added 0" in again.stdout and "carried 0 " in again.stdout and "already here (archived): skipped" in again.stdout, again.stdout
    assert len(json.loads(read("zerod/following.json"))["follows"]) == 1 and len(json.loads(read("zerod/workspaces.json"))) == 2, "nothing twice"

    # The trial copy's --lead maps its sign-in too.
    trial = os.path.join(root, "trial")
    put(trial, "zerod/signins.json", {"signins": [{"id": "new1", "cli": "claude", "label": "a"}]})
    assert subprocess.run([sys.executable, __file__, "--from", src, "--to", trial, "--lead", "wanted", "--apply"], capture_output=True).returncode == 0
    assert open(os.path.join(trial, "zerod/sessions/wanted/transcript.jsonl"), "rb").read().startswith(b'{"at":31,"change":{"signin":"new1",')

    # carry.sh: zerod is stopped, the copy made, and its LaunchAgent loaded again; also when the copy fails.
    calls, plist, log = os.path.join(root, "calls"), os.path.join(root, "agent.plist"), os.path.join(root, "carry.log")
    fake = os.path.join(root, "launchctl")
    # As launchd: loaded until a bootout, which takes a moment (one more `print` still finds it); a bootstrap fails once.
    put(root, "loaded", b"")
    with open(fake, "w") as f:
        f.write(f"""#!/bin/sh
echo "$1" >> "{calls}"
case $1 in
  bootout) echo 1 > "{root}/going" ;;
  print) [ -f "{root}/going" ] && {{ rm "{root}/going" "{root}/loaded"; exit 0; }}; [ -f "{root}/loaded" ] ;;
  bootstrap) [ -f "{root}/failed-once" ] || {{ : > "{root}/failed-once"; exit 5; }}; rm "{root}/failed-once"; : > "{root}/loaded" ;;
esac
""")
    os.chmod(fake, 0o755)
    open(plist, "w").close()
    carry_sh = os.path.join(os.path.dirname(os.path.abspath(__file__)), "carry.sh")
    env = {**os.environ, "ZERO_CARRY_FROM": src, "ZERO_CARRY_TO": dst, "ZERO_CARRY_LOG": log, "ZERO_CARRY_LAUNCHCTL": fake, "ZERO_CARRY_PLIST": plist, "ZERO_CARRY_WAIT": "0", "ZERO_CARRY_STEP": "0.1"}
    sh = lambda *a: subprocess.run(["/bin/sh", carry_sh, *a], capture_output=True, text=True, env=env)

    def logged(word):
        for _ in range(200):
            if os.path.isfile(log) and word in open(log).read():
                return open(log).read()
            time.sleep(0.1)
        raise AssertionError(f"never logged {word!r}: {open(log).read() if os.path.isfile(log) else 'no log'}")

    dry = sh("--task", "other")
    assert dry.returncode == 0 and "EVERY running turn" in dry.stdout and not os.path.exists(calls), "a dry run stops nothing: " + dry.stdout + dry.stderr
    assert "bootstrap" in dry.stdout and plist in dry.stdout, "the way back is said before anything stops"
    assert sh("--task", "nobody", "--apply").returncode != 0 and not os.path.exists(calls), "a copy that would fail stops nothing"
    assert sh("--list", "--apply").returncode != 0 and sh("--apply").returncode != 0 and not os.path.exists(calls), "nothing to carry stops nothing"
    started = sh("--task", "other", "--apply")
    assert started.returncode == 0 and "started" in started.stdout, started.stdout + started.stderr
    text = logged("loaded again")
    assert "the copy is made" in text and "task other" in text and "Another" not in text, text
    assert open(calls).read().split() == ["bootout", "print", "print", "bootstrap", "print", "bootstrap"], open(calls).read()
    assert "other" in tasks_in(os.path.join(dst, "zerod/sessions"))
    # The copy failing after the stop (zerod's lock held by another): still started again.
    os.remove(calls)
    with open(os.path.join(dst, "zerod/zerod.lock"), "w") as held:
        fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
        assert sh("--workspaces", "--apply").returncode == 0
        text = logged("loaded again")
    assert "the copy FAILED" in text and open(calls).read().split()[-1] == "bootstrap", text
    os.remove(plist)
    assert sh("--workspaces", "--apply").returncode != 0, "no LaunchAgent to start again: nothing is stopped"
    assert before == {p: open(p, "rb").read() for p in files_in(src)}, "the retired Zero's folder is only read"
    shutil.rmtree(root)


if __name__ == "__main__":
    self_check() if sys.argv[1:] == ["--self-check"] else main()
