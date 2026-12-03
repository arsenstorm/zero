#!/bin/sh
# One time, by the user's word: the retired Zero's credentials (Keychain) into the new Zero's own files.
#
#   sh scripts/import-old-credentials.sh                 the probe: which items exist, by name; nothing is read
#   sh scripts/import-old-credentials.sh --apply         reads them and saves them; the new zerod stopped first
#   sh scripts/import-old-credentials.sh --self-check    the merge on made-up folders, no Keychain
#   [--from ~/.zero-old] [--to ~/.zero] [--leave-out ID]...   ID: one more MCP server to leave where it is
#
# What it takes: Slack's and Linear's tokens and Zero's sign-ins to MCP servers (one item, "Zero integrations"), with
# the connections they belong to (slack.json, linear.json), and the MCP servers' values ("Zero MCP"). It reads with
# macOS's `security`: for "Zero integrations", which only the retired zerod may read, the system asks for the login
# password, and that is the approval. A value goes from `security`'s output into the new Zero's file and nowhere else:
# never an argument, a variable of the shell, a log or this script's output, which says names and outcomes only.
# Left out: Claude, Codex and OpenCode sign-ins (signed in here already, or kept by their CLIs), the server amie (its
# token is revoked) and whatever --leave-out adds, this Mac's devices and mesh keys (the new Zero has its own), and the GitHub token ("Zero GitHub token"):
# this build of Zero has no place for it.
ZERO_IMPORT_SCRIPT="$0" exec /usr/bin/python3 - "$@" <<'PY'
import argparse
import fcntl
import json
import os
import subprocess
import sys

VAULT, VALUES, GITHUB = ("Zero integrations", "zerod"), "Zero MCP", ("Zero GitHub token", "agents")
SECURITY = "/usr/bin/security"
# Server ids left where they are, whole ids only. amie: its token leaked and is revoked. --leave-out adds more.
LEFT_OUT = ["amie"]
ME = os.path.abspath(os.environ.get("ZERO_IMPORT_SCRIPT", "scripts/import-old-credentials.sh"))


def exists(service, account):
    """Whether the Keychain has the item: its attributes are asked for and thrown away, its value isn't read."""
    return subprocess.run([SECURITY, "find-generic-password", "-s", service, "-a", account], capture_output=True).returncode == 0


def value(service, account):
    """The item's value, or None. Names only on the command line; the value comes back on a pipe."""
    done = subprocess.run([SECURITY, "find-generic-password", "-s", service, "-a", account, "-w"], capture_output=True)
    text = done.stdout.decode(errors="replace").rstrip("\n")
    return text if done.returncode == 0 and text else None


def blob(text):
    """The vault's JSON. `security -w` prints a value that isn't plain ASCII (a device's name) as hex."""
    try:
        return json.loads(text)
    except ValueError:
        return json.loads(bytes.fromhex(text))


def load(path, default):
    if not os.path.isfile(path):
        return default
    with open(path, "rb") as f:
        return json.load(f)


def save(path, data):
    """Readable by the user alone from the moment it's made, and whole or not at all."""
    if os.path.lexists(path + ".importing"):  # a run that stopped midway: its file's mode isn't known
        os.unlink(path + ".importing")
    fd = os.open(path + ".importing", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as f:
        json.dump(data, f, separators=(",", ":"), ensure_ascii=False)
    os.replace(path + ".importing", path)


def left_out(server):
    return (server or "").lower() in LEFT_OUT


def keychain_values(servers):
    """(server, value's name, its row) for each value a server's file says the Keychain holds."""
    return [(s, v.get("name"), v) for s in servers if not left_out(s.get("id"))
            for field in ("env", "headers") for v in s.get(field) or [] if v.get("from", "keychain") == "keychain"]


def probe(src, dst):
    said = lambda label, found: print(f"  {label:<44} {'found' if found else 'not found'}")
    said("Zero integrations (Slack, Linear, MCP sign-ins)", exists(*VAULT))
    slack = load(os.path.join(src, "slack.json"), [])
    print(f"  {'the connections the tokens are for':<44} {len(slack) if isinstance(slack, list) else 1} Slack workspaces, Linear {'connected' if os.path.isfile(os.path.join(src, 'linear.json')) else 'not connected'}")
    for server, name, _ in keychain_values(load(os.path.join(src, "mcp-servers.json"), [])):
        said(f"MCP value {server.get('name')} {name}", exists(VALUES, f"{server.get('id')}.{name}"))
    if exists(*GITHUB):
        print(f"  {'Zero GitHub token':<44} found, not imported: this Zero has no place for it; gh's own sign-in is what tasks use")
    print("  nothing was read. --apply reads and saves them, with this Zero's zerod stopped (every task idle first):")
    print("    launchctl bootout gui/$(id -u)/dev.withzero.zerod")
    print(f"    sh {ME} --apply{''.join(' --leave-out ' + n for n in LEFT_OUT[1:])}     (macOS asks for the login password once: Allow, never Always Allow)")
    print("    launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.withzero.zerod.plist")


def merge(src, dst, read):
    """The import, given `read(service, account)`: what it did, as (label, outcome) lines."""
    said = []
    theirs = read(*VAULT)
    theirs = blob(theirs) if theirs else {}
    ours = load(os.path.join(dst, "secrets.json"), {})
    changed = False

    slack = load(os.path.join(dst, "slack.json"), [])
    slack = slack if isinstance(slack, list) else [slack]
    old = load(os.path.join(src, "slack.json"), [])
    for account in old if isinstance(old, list) else [old]:
        team = account.get("team", {}).get("id")
        label = f"Slack workspace {team}"
        if ours.get("slack", {}).get(team):
            said.append((label, "already here"))
        elif token := theirs.get("slack", {}).get(team):
            ours.setdefault("slack", {})[team] = token
            slack = [a for a in slack if a.get("team", {}).get("id") != team] + [{k: v for k, v in account.items() if k != "token"}]
            said.append((label, "imported"))
            changed = True
        else:
            said.append((label, "needs sign-in"))

    account = load(os.path.join(src, "linear.json"), None)
    linear = load(os.path.join(dst, "linear.json"), None)
    if ours.get("linear") and linear:
        said.append(("Linear", "already here"))
    elif account and theirs.get("linear"):
        # Tokens a linear.json from before the vault may still hold stay behind: the vault's are the ones in use.
        ours["linear"], linear = theirs["linear"], {k: v for k, v in account.items() if k not in ("access", "refresh")}
        said.append(("Linear", "imported"))
        changed = True
    else:
        said.append(("Linear", "needs sign-in" if account else "not found"))

    servers = load(os.path.join(dst, "mcp-servers.json"), [])
    ids = {s.get("id") for s in servers}
    for server, token in sorted(theirs.get("mcp", {}).items()):
        if left_out(server):
            said.append((f"MCP sign-in {server}", "left out"))
            continue
        label = f"MCP sign-in {server}"
        if server in ours.get("mcp", {}):
            said.append((label, "already here"))
        elif server not in ids:
            said.append((label, "not imported: this Zero has no such server"))
        else:
            ours.setdefault("mcp", {})[server] = token
            said.append((label, "imported"))
            changed = True

    values = False
    rows = {(server.get("id"), name): row for server, name, row in keychain_values(servers)}
    for server, name, _ in keychain_values(load(os.path.join(src, "mcp-servers.json"), [])):
        label, row = f"MCP value {server.get('name')} {name}", rows.get((server.get("id"), name))
        if server.get("id") not in ids:
            said.append((label, "not imported: this Zero has no such server"))
        elif row is None:
            said.append((label, "already here"))  # the server here keeps that value itself, or has none of the name
        elif found := read(VALUES, f"{server.get('id')}.{name}"):
            row["value"], row["from"] = found, "file"  # this build reads no Keychain: a value it's given is in its file
            said.append((label, "imported"))
            values = True
        else:
            said.append((label, "not found: enter it in Settings"))

    if changed:
        save(os.path.join(dst, "secrets.json"), ours)
        if slack:
            save(os.path.join(dst, "slack.json"), slack)
        if linear:
            save(os.path.join(dst, "linear.json"), linear)
    if values:
        save(os.path.join(dst, "mcp-servers.json"), servers)
    return said


def self_check():
    import tempfile
    root = tempfile.mkdtemp()
    src, dst = os.path.join(root, "old"), os.path.join(root, "new")
    os.makedirs(src), os.makedirs(dst)
    put = lambda home, name, data: json.dump(data, open(os.path.join(home, name), "w"))
    put(src, "slack.json", [{"team": {"id": "T1"}, "userId": "U", "channels": {}}, {"team": {"id": "T2"}, "userId": "U", "channels": {}}])
    put(src, "linear.json", {"name": "n", "url_key": "k", "expires": 0, "access": "left-over", "refresh": "left-over"})
    put(dst, "secrets.json", {"devices": [{"id": "d"}], "tunnel": {"k": 1}, "slackWrites": True, "mcp": {"kept": {"resource": "mine"}}})
    old = [{"id": "notion", "name": "Notion", "env": [{"name": "KEY"}, {"name": "CMD", "from": "command"}], "headers": [{"name": "GONE"}]},
           {"id": "amie", "name": "amie", "env": [{"name": "TOKEN"}]}, {"id": "lost", "name": "Lost", "env": [{"name": "K"}]}]
    put(src, "mcp-servers.json", old)
    put(dst, "mcp-servers.json", [{"id": "notion", "name": "Notion", "env": [{"name": "KEY"}, {"name": "CMD", "from": "command"}], "headers": [{"name": "GONE"}]},
                                  {"id": "amie", "name": "amie", "env": [{"name": "TOKEN"}]}, {"id": "kept", "name": "kept"}])
    vault = {"slack": {"T1": "slack-one"}, "linear": ["access", "refresh"], "devices": [{"id": "old"}], "tunnel": {"k": 9},
             "mcp": {"notion": {"resource": "r"}, "amie": {"resource": "a"}, "kept": {"resource": "old"}, "nowhere": {"resource": "x"}}}
    before = {n: open(os.path.join(src, n), "rb").read() for n in os.listdir(src)}
    items = {VAULT: json.dumps(vault).encode().hex(), (VALUES, "notion.KEY"): "value-one", (VALUES, "amie.TOKEN"): "leaked"}
    said = dict(merge(src, dst, lambda service, account: items.get((service, account))))
    assert said == {"Slack workspace T1": "imported", "Slack workspace T2": "needs sign-in", "Linear": "imported", "MCP sign-in notion": "imported",
                    "MCP sign-in kept": "already here", "MCP sign-in amie": "left out", "MCP sign-in nowhere": "not imported: this Zero has no such server",
                    "MCP value Notion KEY": "imported", "MCP value Notion GONE": "not found: enter it in Settings",
                    "MCP value Lost K": "not imported: this Zero has no such server"}, said
    got = load(os.path.join(dst, "secrets.json"), {})
    assert got == {"devices": [{"id": "d"}], "tunnel": {"k": 1}, "slackWrites": True, "slack": {"T1": "slack-one"}, "linear": ["access", "refresh"],
                   "mcp": {"kept": {"resource": "mine"}, "notion": {"resource": "r"}}}, "this Zero's devices, keys and switches stay; no amie"
    assert [a["team"]["id"] for a in load(os.path.join(dst, "slack.json"), [])] == ["T1"] and os.path.isfile(os.path.join(dst, "linear.json"))
    servers = load(os.path.join(dst, "mcp-servers.json"), [])
    assert servers[0]["env"][0] == {"name": "KEY", "value": "value-one", "from": "file"} and "value" not in servers[1]["env"][0]
    assert "left-over" not in open(os.path.join(dst, "linear.json")).read(), "a token left in the old linear.json stays there"
    assert all(os.stat(os.path.join(dst, n)).st_mode & 0o777 == 0o600 for n in ("secrets.json", "slack.json", "linear.json", "mcp-servers.json"))
    assert not any(v in f"{said}" for v in ("slack-one", "access", "value-one")), "no value in what is said"
    again = dict(merge(src, dst, lambda service, account: items.get((service, account))))
    assert again["Slack workspace T1"] == again["Linear"] == again["MCP sign-in notion"] == "already here" and again["MCP value Notion KEY"] == "already here", again
    assert before == {n: open(os.path.join(src, n), "rb").read() for n in os.listdir(src)}, "the retired Zero's folder is only read"
    import shutil
    shutil.rmtree(root)
    print("import-old-credentials: self-check passed")


def main():
    if sys.argv[1:] == ["--self-check"]:
        return self_check()
    parser = argparse.ArgumentParser(prog="import-old-credentials.sh")
    parser.add_argument("--from", dest="src", default="~/.zero-old")
    parser.add_argument("--to", default="~/.zero")
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--leave-out", action="append", default=[], metavar="NAME")
    args = parser.parse_args()
    LEFT_OUT.extend(n.lower() for n in args.leave_out)
    src, dst = (os.path.join(os.path.realpath(os.path.expanduser(p)), "zerod") for p in (args.src, args.to))
    if not os.path.isdir(src) or not os.path.isdir(dst) or src == dst:
        sys.exit(f"import-old-credentials: {src} and {dst} must be two Zero folders")
    print(f"import-old-credentials: {src} -> {dst} ({'applying' if args.apply else 'the probe; --apply imports'})")
    if not args.apply:
        return probe(src, dst)
    lock = open(os.path.join(dst, "zerod.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit("import-old-credentials: a zerod runs on it (it would write its own tokens over these): stop it first\n"
                 "  launchctl bootout gui/$(id -u)/dev.withzero.zerod")
    print("  macOS now asks for the login password, for \"Zero integrations\": press Allow, never Always Allow")
    print("  (Always Allow would let every later `security` call read the item with no prompt, a task's too)")
    try:
        said = merge(src, dst, value)
    except Exception as error:  # its message may quote what was read: the kind of error only
        sys.exit(f"import-old-credentials: failed ({type(error).__name__}); nothing more was written")
    for label, outcome in said:
        print(f"  {label:<44} {outcome}")
    print("  start it again: launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.withzero.zerod.plist")
    print("  The retired Zero's items are still in the Keychain. Once Slack, Linear and the MCP servers work here, delete")
    print("  them yourself (a step of its own; ~/.zero-old stays). \"Zero MCP\" items are read with no prompt by any `security`:")
    print("    security delete-generic-password -s \"Zero integrations\" -a zerod")
    for server, name, _ in keychain_values(load(os.path.join(src, "mcp-servers.json"), [])):
        if exists(VALUES, f"{server.get('id')}.{name}"):
            print(f"    security delete-generic-password -s \"Zero MCP\" -a \"{server.get('id')}.{name}\"")


main()
PY
