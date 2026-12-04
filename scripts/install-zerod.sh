#!/bin/sh
# Installs Zero's daemon (`zerod`) and the Rust `zero` from a folder of builds. Not published; fetches nothing.
#
#   sh scripts/install-zerod.sh DIR    DIR holds zero-<os>-<cpu> and zero-beta-<os>-<cpu> (os: linux|macos, cpu:
#                                     arm64|x86_64), or is `make standalone`'s build-beta (zero-beta, bin/zero)
#
# Puts them in ~/.local/share/zero (zerod, and bin/zero beside it, where zerod gives its agents their `zero`) and
# links ~/.local/bin/zerod. It links ~/.local/bin/zero too, unless another Zero's `zero` is there (a Mac with the
# retired app: scripts/switch-to-beta.sh moves that one first). On Linux it writes a systemd user unit (not enabled,
# not started). On a Mac it prints the LaunchAgent it would need and writes nothing there.
# For a test: BIN, SHARE, UNIT_DIR and SYSTEMCTL override where it writes and what it runs.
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
# Through a temporary name, so a running zerod keeps its file until the rename.
put() {
  cp "$1" "$2.new"
  chmod 755 "$2.new"
  mv -f "$2.new" "$2"
}
# A build from before the rename keeps its data in another folder: installed under these names it would start empty.
if grep -a -q '\.zero-beta' "$zerod"; then
  echo "install-zerod.sh: $zerod is a build from before the rename (it names ~/.zero-beta): build again" >&2
  exit 1
fi
put "$zerod" "$share/zerod"
put "$zero" "$share/bin/zero"
# A page published for an older build (publish-web.sh) would shadow this one's own.
rm -rf "$share/web"
ln -sf "$share/zerod" "$bin/zerod"
echo "Installed zerod and its zero in $share; $bin/zerod links to it"
if { [ ! -e "$bin/zero" ] && [ ! -L "$bin/zero" ]; } || [ "$(readlink "$bin/zero" 2>/dev/null)" = "$share/bin/zero" ]; then
  ln -sf "$share/bin/zero" "$bin/zero"
else
  echo "$bin/zero is another Zero's and stays: scripts/switch-to-beta.sh moves it"
fi
case ":$PATH:" in
  *":$bin:"*) ;;
  *) [ $os = linux ] && echo "Log in again to have $bin on PATH (Ubuntu's ~/.profile adds it once it exists)" ||
       echo "Add $bin to PATH in ~/.zprofile" ;;
esac

if [ $os = linux ]; then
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

[Install]
WantedBy=default.target
EOF
  ${SYSTEMCTL:-systemctl} --user daemon-reload
  echo "Wrote $units/zerod.service. Start: systemctl --user start zerod"
  echo "At boot without a login: loginctl enable-linger \$USER; systemctl --user enable zerod"
  echo "Pairing code: cat ~/.zero/code (or journalctl --user -u zerod)"
else
  echo "On a Mac, zerod runs as the LaunchAgent dev.withzero.zerod, which scripts/switch-to-beta.sh writes at the cut."
  echo "After an install: launchctl kickstart -k gui/$(id -u)/dev.withzero.zerod, or the graceful restart:"
  echo "echo '{\"op\":\"restart\"}' | nc -U ~/.zero/zerod.sock"
fi
