#!/bin/sh
# Installs Zero's daemon (`zerod`) and the Rust `zero` from a folder of builds. Not published; fetches nothing.
#
#   sh scripts/install-zerod.sh DIR    DIR holds zero-<os>-<cpu> and zero-beta-<os>-<cpu> (os: linux|macos, cpu:
#                                     arm64|x86_64), or is `make standalone`'s build-beta (zero-beta, bin/zero)
#
# Puts them in ~/.local/share/zero (zerod, and bin/zero beside it, where zerod gives its agents their `zero`) and
# links ~/.local/bin/zerod. It links ~/.local/bin/zero too, unless another Zero's `zero` is there (a Mac with the
# retired app: scripts/switch-to-beta.sh moves that one first). Zero for Chrome's build (build-beta/chrome), where
# there is one, goes to ~/.local/share/zero/chrome, a folder that never moves, for Chrome to load unpacked once. On
# Linux it writes a systemd user unit (not enabled, not started). On a Mac it writes a launcher beside zerod (launch/zerod) for the LaunchAgent to name, and moves an
# agent that names zerod itself onto it, once; it writes no agent of its own (scripts/switch-to-beta.sh does, at the cut).
#
#   ZERO_SIGN="Developer ID Application: …"   on a Mac, signs both programs with that identity from your keychain,
#                                             under Zero's own identifiers. Unset, they stay as the build left them.
#   ZERO_RESTART=1                            last, the running zerod's graceful restart onto the build (`zerod
#                                             restart`), which prints whatever it didn't carry over and exits 2 if so.
#
# On Linux it also sets up bubblewrap, the sandbox tasks below Full access run in (crates/zerod/src/bwrap.rs): the
# distribution's package (with sudo) when it's missing, and Ubuntu's own AppArmor profile for it when the machine
# restricts user namespaces. Without it zerod starts tasks at Full access only, and says why.
#
# For a test: BIN, SHARE, AGENTS, UNIT_DIR, SYSTEMCTL and SUDO override where it writes and what it runs.
set -eu

from=${1:?usage: sh scripts/install-zerod.sh DIR}
port=${ZERO_PORT:-47300}
bin=${BIN:-$HOME/.local/bin}
share=${SHARE:-$HOME/.local/share/zero}

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) echo "install-zerod.sh: $(uname -s) isn't supported (Linux and macOS are)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  aarch64 | arm64) cpu=arm64 ;;
  x86_64 | amd64) cpu=x86_64 ;;
  *) echo "install-zerod.sh: $(uname -m) isn't supported (arm64 and x86_64 are)" >&2; exit 1 ;;
esac
[ "$os-$cpu" = macos-x86_64 ] && { echo "install-zerod.sh: no Intel Mac build yet" >&2; exit 1; }

if [ -f "$from/zero-beta" ] && [ -f "$from/bin/zero" ]; then
  zerod="$from/zero-beta" zero="$from/bin/zero"
else
  zerod="$from/zero-beta-$os-$cpu" zero="$from/zero-$os-$cpu"
fi
for file in "$zerod" "$zero"; do
  [ -f "$file" ] || { echo "install-zerod.sh: $file is missing" >&2; exit 1; }
done

mkdir -p "$bin" "$share/bin"
# Through a temporary name, so a running zerod keeps its file until the rename: `stage` copies one there, `put` moves
# it into place. On a Mac, signed while staged when an identity is given ($3 its identifier): one name and one signer
# for every build, where the linker's own signature names each build apart (zerod-<hash>, no signer). Both are staged
# before either is put, so a signing that fails installs neither.
stage() {
  cp "$1" "$2.new"
  chmod 755 "$2.new"
  if [ $os = macos ] && [ -n "${ZERO_SIGN:-}" ]; then
    codesign --force --sign "$ZERO_SIGN" --identifier "$3" "$2.new" || {
      rm -f "$share/zerod.new" "$share/bin/zero.new"
      echo "install-zerod.sh: couldn't sign $2 as $ZERO_SIGN: nothing was installed" >&2
      exit 1
    }
  fi
}
put() {
  mv -f "$1.new" "$1"
}
# Written only when its text differs: a file an install doesn't change keeps its inode and its time.
keep() {
  [ -f "$1" ] && [ "$(cat "$1")" = "$2" ] && return 1
  printf '%s\n' "$2" >"$1.new"
  mv -f "$1.new" "$1"
}
# A build from before the rename keeps its data in another folder: installed under these names it would start empty.
if grep -a -q '\.zero-beta' "$zerod"; then
  echo "install-zerod.sh: $zerod is a build from before the rename (it names ~/.zero-beta): build again" >&2
  exit 1
fi
stage "$zerod" "$share/zerod" dev.withzero.zerod
stage "$zero" "$share/bin/zero" dev.withzero.zero
put "$share/zerod"
put "$share/bin/zero"
# A page published for an older build (publish-web.sh) would shadow this one's own.
rm -rf "$share/web"
ln -sf "$share/zerod" "$bin/zerod"
echo "Installed zerod and its zero in $share; $bin/zerod links to it"
if { [ ! -e "$bin/zero" ] && [ ! -L "$bin/zero" ]; } || [ "$(readlink "$bin/zero" 2>/dev/null)" = "$share/bin/zero" ]; then
  ln -sf "$share/bin/zero" "$bin/zero"
else
  echo "$bin/zero is another Zero's and stays: scripts/switch-to-beta.sh moves it"
fi
# Zero for Chrome's link build, at a folder that never moves: Chrome loads it unpacked from there once, and the
# extension reloads itself when zerod says it ships a newer one (apps/chrome-link/link.js). Copied beside it, then
# swapped in by renames, so Chrome never reads a half-copied folder.
if [ -d "$from/chrome" ]; then
  rm -rf "$share/chrome.new" "$share/chrome.old"
  cp -R "$from/chrome" "$share/chrome.new"
  [ -d "$share/chrome" ] && mv "$share/chrome" "$share/chrome.old"
  mv "$share/chrome.new" "$share/chrome"
  rm -rf "$share/chrome.old"
  echo "Zero for Chrome is in $share/chrome: Load unpacked that folder once in chrome://extensions; it reloads itself at updates"
fi
case ":$PATH:" in
  *":$bin:"*) ;;
  *) [ $os = linux ] && echo "Log in again to have $bin on PATH (Ubuntu's ~/.profile adds it once it exists)" ||
       echo "Add $bin to PATH in ~/.zprofile" ;;
esac

if [ $os = linux ]; then
  sudo=${SUDO:-sudo}
  bwrap=/usr/bin/bwrap
  view() { "$bwrap" --die-with-parent --new-session --unshare-pid --ro-bind / / --dev /dev --proc /proc -- /bin/true 2>/dev/null; }
  if [ ! -x "$bwrap" ]; then
    echo "Installing bubblewrap, the sandbox Zero holds tasks in (sudo)"
    if command -v apt-get >/dev/null; then $sudo apt-get install -y bubblewrap
    elif command -v dnf >/dev/null; then $sudo dnf install -y bubblewrap
    elif command -v pacman >/dev/null; then $sudo pacman -S --noconfirm bubblewrap
    elif command -v zypper >/dev/null; then $sudo zypper --non-interactive install bubblewrap
    fi || true
  fi
  if [ ! -x "$bwrap" ]; then
    echo "No bubblewrap, so tasks start at Full access only: install your distribution's bubblewrap, then restart zerod"
  elif ! view; then
    # Ubuntu 24.04 and later: the profile that lets bubblewrap make namespaces ships with AppArmor, not always loaded.
    [ -f /etc/apparmor.d/bwrap-userns-restrict ] && $sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict 2>/dev/null || true
    view || echo "This machine restricts user namespaces, so tasks start at Full access only. To allow bubblewrap: \
sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict (Ubuntu), or sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0"
  fi
  # The unit's environment, made here (empty) if it isn't: a task's view holds it read-only only where it's there.
  mkdir -p "$HOME/.config" && [ -e "$HOME/.config/zerod.env" ] || : >"$HOME/.config/zerod.env"
  units=${UNIT_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user}
  mkdir -p "$units"
  cat >"$units/zerod.service" <<EOF
[Unit]
Description=zerod: Zero's daemon and its web UI

[Service]
EnvironmentFile=-%h/.config/zerod.env
ExecStart=$share/zerod serve --port $port --code-file %h/.zero/code \$FLAGS
# A graceful restart: turns pause between steps, the same process becomes the build on disk.
ExecReload=/bin/sh -c 'echo "{\\\\"op\\\\":\\\\"restart\\\\"}" | nc -NU %h/.zero/zerod.sock'
Restart=on-failure
# One process's OOM kill (a task's build) ends only that process, never zerod and every task with it; zerod raises its
# tasks' OOM scores above its own (process.rs expendable), so it is the last of them the kernel picks.
OOMPolicy=continue
# zerod puts each task in a cgroup of its own under the unit's, all under the memory budget (cgroup.rs): the groups
# under it are zerod's to make, which systemd then leaves alone.
Delegate=memory pids

[Install]
WantedBy=default.target
EOF
  ${SYSTEMCTL:-systemctl} --user daemon-reload
  echo "Wrote $units/zerod.service. Start: systemctl --user start zerod"
  echo "At boot without a login: loginctl enable-linger \$USER; systemctl --user enable zerod"
  echo "Pairing code: cat ~/.zero/code (or journalctl --user -u zerod)"
else
  # macOS tells the user of a background item again ("zerod" can run in the background) whenever the LaunchAgent's
  # plist, or the file its ProgramArguments name, is another file than the one it recorded: with zerod itself named
  # there, at every update. So the agent names this launcher, which no update touches, and it becomes the zerod
  # installed beside it (the same process, started by its own plain path: launchd, the restart op and what zerod
  # hands its agents are as before).
  mkdir -p "$share/launch"
  if keep "$share/launch/zerod" '#!/bin/sh
# Zero'"'"'s LaunchAgent runs this file, which an update never changes (scripts/install-zerod.sh says why).
exec "$(cd "${0%/*}/.." && pwd)/zerod" "$@"'; then
    chmod 755 "$share/launch/zerod"
  fi
  agent=${AGENTS:-$HOME/Library/LaunchAgents}/dev.withzero.zerod.plist
  if [ -f "$agent" ] && grep -q -F "<string>$share/zerod</string>" "$agent"; then
    # Once. The loaded agent goes on as it is (no bootout: that would end every task); launchd reads this at the next
    # login, and macOS, which reads the file, tells of the item one last time.
    moved=$(awk -v from="<string>$share/zerod</string>" -v to="<string>$share/launch/zerod</string>" '{
      at = index($0, from)
      if (at) $0 = substr($0, 1, at - 1) to substr($0, at + length(from))
      print
    }' "$agent")
    keep "$agent" "$moved" && echo "Moved the LaunchAgent onto $share/launch/zerod: macOS says \"zerod can run in the background\" one more time, then no more at updates."
  fi
  [ -n "${ZERO_SIGN:-}" ] && echo "Signed zerod and zero as $ZERO_SIGN" ||
    echo "Not signed with an identity (ZERO_SIGN=\"Developer ID Application: …\" signs them): they stay as the build left them."
  echo "On a Mac, zerod runs as the LaunchAgent dev.withzero.zerod, which scripts/switch-to-beta.sh writes at the cut."
  echo "After an install: launchctl kickstart -k gui/$(id -u)/dev.withzero.zerod, or the graceful restart below."
fi

if [ -z "${ZERO_RESTART:-}" ]; then
  echo "The graceful restart onto it, checked for anything not carried over: $share/zerod restart (or ZERO_RESTART=1 here)"
elif [ -S "$HOME/.zero/zerod.sock" ]; then
  "$share/zerod" restart
else
  echo "No zerod running to restart: start it (it runs this build)"
fi
