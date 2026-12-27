#!/bin/sh
# Checks that a page with scripts, run from Threshold in a window of its
# own, can't get out: not to the network, not to Threshold, not to your
# browser.
#
#   scripts/lab-check.sh
#
# It puts a review called "Escape check" in your inbox with one page
# alongside it, and listens on a port of this Mac. In Threshold, turn on
# Run pages' scripts in Settings, open the review, open the page under
# Alongside it and press Run it. The page tries every way out it knows and
# shows each result. Then press Enter here: this says whether anything
# reached the port. Needs python3, and the threshold-review skill
# (scripts/install-skill.sh) or a clone of this repository.
#
# Nothing it makes is part of any real review. Delete the review from
# Threshold's Archived list when you're done.

set -eu

here="$(cd "$(dirname "$0")" && pwd)"
log_tool="$here/../skills/threshold-review/threshold-log"
command -v python3 >/dev/null || { echo "lab-check: needs python3 (xcode-select --install)" >&2; exit 1; }

port="${LAB_CHECK_PORT:-$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')}"
work="$(mktemp -d "${TMPDIR:-/tmp}/threshold-lab-check.XXXXXX")"
heard="$work/heard.txt"
: > "$heard"

# A repository with one commit, so the review has a change to be about.
repo="$work/repo"
git init -q -b main "$repo"
git -C "$repo" -c user.name=check -c user.email=check@example.invalid commit -q --allow-empty -m start
echo "This change exists only so the escape check has a review to sit in." > "$repo/README.md"
git -C "$repo" checkout -q -b check
git -C "$repo" add README.md
git -C "$repo" -c user.name=check -c user.email=check@example.invalid commit -q -m "Escape check"

# The page, with this run's port in it.
page="$work/page"
mkdir -p "$page"
for f in index.html check.js check.css; do sed "s/__PORT__/$port/g" "$here/lab-check/$f" > "$page/$f"; done

reviews="${THRESHOLD_REVIEWS:-$HOME/.threshold/reviews}"
mkdir -p "$reviews"
session="$reviews/$(date +%Y-%m-%d-%H%M%S)-escape-check.jsonl"
sh "$log_tool" append "$session" "{\"revision\":\"main...check\",\"kind\":\"brief\",\"repo\":\"$repo\",\"title\":\"Escape check\",\"summary\":\"Not a real change. The page alongside it checks that a page with scripts can't get out of its window.\",\"implications\":[\"Run the page under Alongside it, then go back to the terminal\"]}" >/dev/null
sh "$log_tool" add "$session" "$page" '{"title":"Escape check","label":"Check"}' >/dev/null

python3 "$here/lab-check/listen.py" "$port" "$heard" &
listener=$!
trap 'kill $listener 2>/dev/null || true' EXIT INT TERM

echo "Listening on 127.0.0.1:$port."
echo "In Threshold: Settings → Run pages' scripts on. Open \"Escape check\", then the page under Alongside it, and press Run it."
echo "Try the three by-hand steps at the bottom of the page too."
if [ "${LAB_CHECK_WAIT:-}" ]; then sleep "$LAB_CHECK_WAIT"; else printf "Press Enter when the page has finished. "; read -r _; fi

if [ -s "$heard" ]; then
  echo "GOT THROUGH: the port heard from the page:"
  sed 's/^/  /' "$heard"
  exit 1
fi
echo "Nothing reached the port. Compare with the page: every row there should say blocked."
