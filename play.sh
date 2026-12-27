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

# The built page is in the repo, so Node is only needed after changing something under web/.
if [ "$(web/source-sum.sh)" != "$(cat web/dist.sum 2>/dev/null)" ]; then
  if command -v npm >/dev/null; then
    echo "The web page has changed. Rebuilding it."
    if ! (cd web && npm install --no-save --no-audit --no-fund --no-update-notifier && npm run --silent build); then
      echo "The web page didn't build, so the game wasn't started. The error is above."
      exit 1
    fi
  else
    echo "The web page has changed, but rebuilding it needs Node (https://nodejs.org)."
    echo "Starting with the last built page, so you won't see those changes."
  fi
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
