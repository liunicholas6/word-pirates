#!/usr/bin/env bash
# Build Word Pirates if needed, then run it. Options are passed on: try ./play.sh --help
set -euo pipefail
cd "$(dirname "$0")"

[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
if ! command -v cargo >/dev/null; then
  echo "Word Pirates needs Rust. Install it from https://rustup.rs, then run this again."
  exit 1
fi
minor=$(rustc --version | sed -E 's/^rustc 1\.([0-9]+).*/\1/')
if [ "$minor" -lt 80 ] 2>/dev/null; then
  echo "Word Pirates needs Rust 1.80 or newer, and you have $(rustc --version | cut -d' ' -f2)."
  echo "Run this, then try again:  rustup update stable"
  exit 1
fi

[ -x target/release/word-pirates ] || echo "Building the game. The first time takes a minute or two."
cargo build --release --locked --quiet

# On a Mac, ask for the Wi-Fi address directly. A VPN can otherwise hide it.
args=()
if [ "$(uname)" = Darwin ] && [[ " $* " != *" --lan-ip "* ]]; then
  for port in en0 en1; do
    if ip=$(ipconfig getifaddr "$port" 2>/dev/null); then args=(--lan-ip "$ip"); break; fi
  done
fi

if [ "$(uname)" = Darwin ]; then
  if [[ " $* " == *" --tunnel "* ]] && ! command -v cloudflared >/dev/null; then
    echo "The public link needs a small program from Cloudflare. No account needed."
    echo "Install it with this, then run ./play.sh --tunnel again:"
    echo
    echo "  brew install cloudflared"
    echo
    exit 1
  fi
  # The game stops if the Mac falls asleep, so keep it awake while this runs. Closing the lid still
  # puts it to sleep.
  caffeinate -i -w $$ &
fi
exec ./target/release/word-pirates ${args[@]+"${args[@]}"} "$@"
