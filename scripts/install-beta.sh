#!/bin/sh
# Installs zero-beta and the Rust `zero` from a folder of builds. Not published; fetches nothing.
#
#   sh scripts/install-beta.sh DIR    DIR holds zero-<os>-<cpu> and zero-beta-<os>-<cpu> (os: linux|macos, cpu:
#                                     arm64|x86_64), or is `make beta`'s build-beta (zero-beta, bin/zero)
#
# Puts them in ~/.local/share/zero-beta (zero-beta, and bin/zero beside it, where zero-beta gives its agents their
# `zero`) and links ~/.local/bin/zero-beta only: the `zero` on the user's PATH stays theirs (the Mac app's). On Linux
# it writes a systemd user unit (not enabled, not started). On a Mac it prints the LaunchAgent it would need and
# writes nothing there. Never touches ~/.zero (the Mac app's own Zero).
# For a test: BIN, SHARE, UNIT_DIR and SYSTEMCTL override where it writes and what it runs.
set -eu

from=${1:?usage: sh scripts/install-beta.sh DIR}
port=${ZERO_PORT:-47300}
bin=${BIN:-$HOME/.local/bin}
share=${SHARE:-$HOME/.local/share/zero-beta}

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) echo "install-beta.sh: $(uname -s) isn't supported (Linux and macOS are)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  aarch64 | arm64) cpu=arm64 ;;
  x86_64 | amd64) cpu=x86_64 ;;
  *) echo "install-beta.sh: $(uname -m) isn't supported (arm64 and x86_64 are)" >&2; exit 1 ;;
esac
[ "$os-$cpu" = macos-x86_64 ] && { echo "install-beta.sh: no Intel Mac build yet" >&2; exit 1; }

if [ -f "$from/zero-beta" ] && [ -f "$from/bin/zero" ]; then
  beta="$from/zero-beta" zero="$from/bin/zero"
else
  beta="$from/zero-beta-$os-$cpu" zero="$from/zero-$os-$cpu"
fi
for file in "$beta" "$zero"; do
  [ -f "$file" ] || { echo "install-beta.sh: $file is missing" >&2; exit 1; }
done

mkdir -p "$bin" "$share/bin"
# Through a temporary name, so a running zero-beta keeps its file until the rename.
put() {
  cp "$1" "$2.new"
  chmod 755 "$2.new"
  mv -f "$2.new" "$2"
}
put "$beta" "$share/zero-beta"
put "$zero" "$share/bin/zero"
# A page published for an older build (publish-beta-web.sh) would shadow this one's own.
rm -rf "$share/web"
ln -sf "$share/zero-beta" "$bin/zero-beta"
echo "Installed zero-beta and its zero in $share; $bin/zero-beta links to it"
case ":$PATH:" in
  *":$bin:"*) ;;
  *) [ $os = linux ] && echo "Log in again to have $bin on PATH (Ubuntu's ~/.profile adds it once it exists)" ||
       echo "Add $bin to PATH in ~/.zprofile" ;;
esac

if [ $os = linux ]; then
  units=${UNIT_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user}
  mkdir -p "$units"
  cat >"$units/zero-beta.service" <<EOF
[Unit]
Description=zero-beta: Zero's daemon and its web UI

[Service]
EnvironmentFile=-%h/.config/zero-beta.env
ExecStart=$share/zero-beta serve --port $port --code-file %h/.zero-beta/code \$FLAGS
# A graceful restart: turns pause between steps, the same process becomes the build on disk.
ExecReload=/bin/sh -c 'echo "{\\\\"op\\\\":\\\\"restart\\\\"}" | nc -NU %h/.zero-beta/zerod.sock'
Restart=on-failure

[Install]
WantedBy=default.target
EOF
  ${SYSTEMCTL:-systemctl} --user daemon-reload
  echo "Wrote $units/zero-beta.service. Start: systemctl --user start zero-beta"
  echo "At boot without a login: loginctl enable-linger \$USER; systemctl --user enable zero-beta"
  echo "Pairing code: cat ~/.zero-beta/code (or journalctl --user -u zero-beta)"
else
  cat <<EOF
On a Mac, zero-beta runs as a LaunchAgent. This script doesn't write one. To run it at login, save this as
~/Library/LaunchAgents/dev.withzero.beta.plist and run: launchctl bootstrap gui/\$(id -u) <that file>

<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>dev.withzero.beta</string>
  <key>ProgramArguments</key><array>
    <string>$share/zero-beta</string><string>serve</string><string>--port</string><string>$port</string>
    <string>--code-file</string><string>$HOME/.zero-beta/code</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>StandardErrorPath</key><string>$HOME/.zero-beta/zero-beta.log</string>
</dict></plist>

Stop: launchctl bootout gui/\$(id -u)/dev.withzero.beta
Graceful restart: echo '{"op":"restart"}' | nc -U ~/.zero-beta/zerod.sock
EOF
fi
