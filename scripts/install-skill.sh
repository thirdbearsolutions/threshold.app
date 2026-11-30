#!/bin/bash
# Install the threshold-review skill from this checkout for Claude Code.
#
#   scripts/install-skill.sh [--check | --if-unedited | --force]
#
# Copies skills/threshold-review/ (SKILL.md and threshold-log) into
# ~/.claude/skills/threshold-review/, or $THRESHOLD_SKILL_DEST.
#
# --check        say whether the installed skill is this checkout's; exit 1 if not.
# --if-unedited  replace it only if it is an older version from this repo's
#                history, never a copy someone edited. The commit hook uses this.
# --force        replace a copy that matches no version in this repo.
#
# A symlink to a checkout is left alone: it is always that checkout's skill.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/skills/threshold-review"
DEST="${THRESHOLD_SKILL_DEST:-$HOME/.claude/skills/threshold-review}"
FILES="SKILL.md threshold-log"

mode=install
case "${1:-}" in
  "") ;;
  --check) mode=check ;;
  --if-unedited) mode=if-unedited ;;
  --force) mode=force ;;
  -h|--help) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac

# Whether $1 (a path in the repo) ever had the content of file $2.
in_history() {
  local blob
  blob="$(git -C "$ROOT" hash-object "$2")"
  git -C "$ROOT" rev-list HEAD -- "$1" | while read -r c; do
    git -C "$ROOT" rev-parse -q --verify "$c:$1" 2>/dev/null || true
  done | grep -qx "$blob"
}

# missing | linked | current | older | edited
state() {
  if [ -L "$DEST" ]; then echo linked; return; fi
  if [ ! -f "$DEST/SKILL.md" ]; then echo missing; return; fi
  local f same=1
  for f in $FILES; do
    if ! cmp -s "$SRC/$f" "$DEST/$f" || { [ "$f" = threshold-log ] && [ ! -x "$DEST/$f" ]; }; then same=0; fi
  done
  if [ "$same" = 1 ]; then echo current; return; fi
  # Older if every file there is one this repo once shipped. A script
  # that is missing is older too: the skill had none at first.
  for f in $FILES; do
    if [ -f "$DEST/$f" ] && ! cmp -s "$SRC/$f" "$DEST/$f" && ! in_history "skills/threshold-review/$f" "$DEST/$f"; then
      echo edited; return
    fi
  done
  echo older
}

copy() {
  mkdir -p "$DEST"
  local f
  for f in $FILES; do
    cp "$SRC/$f" "$DEST/$f.installing"
    mv "$DEST/$f.installing" "$DEST/$f"
  done
  chmod 755 "$DEST/threshold-log"
}

s="$(state)"
case "$mode:$s" in
  check:current) printf '%-12s current\n' skill ;;
  check:linked) printf '%-12s linked to %s\n' skill "$(readlink "$DEST")" ;;
  check:missing) printf '%-12s not installed (scripts/install-skill.sh)\n' skill; exit 1 ;;
  check:older) printf '%-12s an older version (scripts/install-skill.sh)\n' skill; exit 1 ;;
  check:edited) printf '%-12s differs from every version in this repo (scripts/install-skill.sh --force replaces it)\n' skill; exit 1 ;;
  *:current|*:linked) ;;
  if-unedited:older) copy; echo "skill: updated $DEST" ;;
  if-unedited:*) ;;
  install:edited)
    echo "skill: $DEST differs from every version in this repo; left alone (--force replaces it)" >&2
    exit 1 ;;
  *) copy; echo "skill: installed to $DEST" ;;
esac
