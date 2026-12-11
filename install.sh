#!/bin/sh
# Installs (or reinstalls) the latest yesyesyes release on macOS or Linux, then starts it:
#   curl -fsSL https://raw.githubusercontent.com/jacopoRufini/yesyesyes/main/install.sh | sh
# macOS: /Applications/yesyesyes.app (~/Applications if /Applications is not writable).
# Linux: ~/.local/bin/yesyesyes.
# Downloaded with curl, the app is not quarantined: macOS opens it without the "unverified" warning.
set -eu

base=https://github.com/jacopoRufini/yesyesyes/releases/latest/download
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

case "$(uname -s)" in
Darwin)
  dir=/Applications
  [ -w "$dir" ] || { dir="$HOME/Applications"; mkdir -p "$dir"; }
  echo "Downloading yesyesyes for macOS…"
  curl -fL --progress-bar -o "$tmp/yesyesyes.zip" "$base/yesyesyes-macos-universal.zip"
  ditto -x -k "$tmp/yesyesyes.zip" "$tmp"
  pkill -x yesyesyes 2>/dev/null && sleep 1 || true
  rm -rf "$dir/yesyesyes.app"
  mv "$tmp/yesyesyes.app" "$dir/"
  open "$dir/yesyesyes.app"
  echo "Installed $dir/yesyesyes.app: look for the Y in the menu bar."
  echo "For notifications, allow it in System Settings → Privacy & Security → Accessibility."
  ;;
Linux)
  [ "$(uname -m)" = x86_64 ] || { echo "No release build for $(uname -m): build it from source (see the README)." >&2; exit 1; }
  dir="$HOME/.local/bin"
  mkdir -p "$dir"
  echo "Downloading yesyesyes for Linux…"
  curl -fL --progress-bar -o "$tmp/yesyesyes.tar.gz" "$base/yesyesyes-linux-x86_64.tar.gz"
  tar -xzf "$tmp/yesyesyes.tar.gz" -C "$tmp"
  pkill -x yesyesyes 2>/dev/null && sleep 1 || true
  mv "$tmp/yesyesyes" "$dir/yesyesyes"
  nohup "$dir/yesyesyes" >/dev/null 2>&1 &
  echo "Installed $dir/yesyesyes and started it: look for the Y in the tray."
  ;;
*)
  echo "This script is for macOS and Linux. On Windows, download the zip from the Releases page." >&2
  exit 1
  ;;
esac
