#!/usr/bin/env bash
# Builds Sound Connect with Sound Lab, copies it to /Applications and opens it.
# Everything is logged to build.log next to this script.
cd "$(dirname "$0")"
exec > >(tee build.log) 2>&1
set -eo pipefail
echo "== $(date) macOS $(sw_vers -productVersion) $(uname -m)"
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Command Line Tools missing: a window will ask to install them. Run this script again afterwards."
  xcode-select --install || true
  exit 1
fi
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
if ! command -v cargo >/dev/null; then
  echo "Installing Rust (rustup)..."
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
  source "$HOME/.cargo/env"
fi
echo "== swift: $(swift --version 2>&1 | head -1)"
echo "== cargo: $(cargo --version)"
chmod +x scripts/macos.sh
# The build script's own relaunch can race the app quitting; carry on if it fails.
bash scripts/macos.sh app || echo "(quick relaunch failed, installing anyway)"
[ -d "dist/Sound Connect.app" ] || { echo "Build output missing"; exit 1; }
pkill -x SoundConnect || true
for i in $(seq 1 20); do pgrep -x SoundConnect >/dev/null || break; sleep 0.5; done
rm -rf "/Applications/Sound Connect.app"
cp -R "dist/Sound Connect.app" "/Applications/Sound Connect.app"
sleep 1
open "/Applications/Sound Connect.app" || { sleep 2; open "/Applications/Sound Connect.app"; }
echo "== BUILD OK: installed /Applications/Sound Connect.app"
