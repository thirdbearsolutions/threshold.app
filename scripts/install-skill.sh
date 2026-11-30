#!/bin/bash
# Install the threshold-review skill from this checkout for Claude Code.
#
#   scripts/install-skill.sh [--check | --if-unedited | --force]
#
# Copies skills/threshold-review/ (SKILL.md and threshold-log) into
# ~/.claude/skills/threshold-review/, or $THRESHOLD_SKILL_DEST.
#
# --check        say whether the installed skill is this checkout's; exit 1 if not.
# --if-unedited  on main only: replace it if this script installed it and
#                nobody has edited it since, or it is an older version from
#                main's history. The commit hook uses this.
# --force        replace any copy with this checkout's.
#
# What is installed is the skill as committed at HEAD, never uncommitted
# edits. A symlink to a checkout is left alone, and --check says whether
# it points at this checkout's version.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${THRESHOLD_SKILL_DEST:-$HOME/.claude/skills/threshold-review}"
FILES="SKILL.md threshold-log"
# What this script wrote, so a copy it installed is known to be unedited
# whichever commit it came from.
MARKER=.threshold-installed

# The skill as committed at HEAD: work in progress is not installed.
SRC="$(mktemp -d)"
trap 'rm -rf "$SRC"' EXIT
for f in $FILES; do
  git -C "$ROOT" show "HEAD:skills/threshold-review/$f" > "$SRC/$f"
done

[ $# -le 1 ] || { echo "one option at most" >&2; exit 2; }
mode=install
case "${1:-}" in
  "") ;;
  --check) mode=check ;;
  --if-unedited) mode=if-unedited ;;
  --force) mode=force ;;
  -h|--help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac

# Whether $2 (a path in the repo) ever had the content of file $3, in
# the commits $1 selects: HEAD for this checkout's history, --all for
# every branch it knows.
in_history() {
  local blob
  blob="$(git -C "$ROOT" hash-object "$3")"
  git -C "$ROOT" rev-list "$1" -- "$2" | while read -r c; do
    git -C "$ROOT" rev-parse -q --verify "$c:$2" 2>/dev/null || true
  done | grep -qx "$blob"
}

# Whether every file in $DEST is the one this script recorded writing.
unedited_install() {
  [ -f "$DEST/$MARKER" ] || return 1
  local f want
  for f in $FILES; do
    want="$(awk -v f="$f" '$1 == f { print $2 }' "$DEST/$MARKER")"
    [ -n "$want" ] && [ -f "$DEST/$f" ] && [ "$(git -C "$ROOT" hash-object "$DEST/$f")" = "$want" ] || return 1
  done
}

# missing | notdir | linked | stalelink | broken | current | older | other | edited
state() {
  if [ -L "$DEST" ]; then
    if [ ! -f "$DEST/SKILL.md" ]; then echo broken; return; fi
    local f
    for f in $FILES; do cmp -s "$SRC/$f" "$DEST/$f" || { echo stalelink; return; }; done
    echo linked
    return
  fi
  if [ -e "$DEST" ] && [ ! -d "$DEST" ]; then echo notdir; return; fi
  local f any=0 same=1
  for f in $FILES; do [ -e "$DEST/$f" ] && any=1; done
  if [ "$any" = 0 ]; then echo missing; return; fi
  for f in $FILES; do
    if ! cmp -s "$SRC/$f" "$DEST/$f" || { [ "$f" = threshold-log ] && [ ! -x "$DEST/$f" ]; }; then same=0; fi
  done
  if [ "$same" = 1 ]; then echo current; return; fi
  if unedited_install; then echo older; return; fi
  # Older if every file there is one this checkout once shipped. A file
  # that is missing is older too: the skill had no script at first.
  local verdict=older
  for f in $FILES; do
    [ -f "$DEST/$f" ] && ! cmp -s "$SRC/$f" "$DEST/$f" || continue
    in_history HEAD "skills/threshold-review/$f" "$DEST/$f" && continue
    if in_history --all "skills/threshold-review/$f" "$DEST/$f"; then verdict=other; else echo edited; return; fi
  done
  echo "$verdict"
}

copy() {
  mkdir -p "$DEST"
  local f
  for f in $FILES; do
    cp "$SRC/$f" "$DEST/$f.installing"
    mv "$DEST/$f.installing" "$DEST/$f"
  done
  chmod 755 "$DEST/threshold-log"
  for f in $FILES; do echo "$f $(git -C "$ROOT" hash-object "$DEST/$f")"; done > "$DEST/$MARKER"
}

# The hook runs on every commit and checkout, on whatever branch is out.
# Only main's skill is the one every agent should get unasked.
if [ "$mode" = if-unedited ] && [ "$(git -C "$ROOT" symbolic-ref -q --short HEAD || true)" != main ]; then
  exit 0
fi

s="$(state)"
case "$mode:$s" in
  check:current) printf '%-12s current\n' skill ;;
  check:linked) printf '%-12s linked to %s\n' skill "$(readlink "$DEST")" ;;
  check:stalelink) printf '%-12s linked to %s, which is not this checkout'"'"'s version\n' skill "$(readlink "$DEST")"; exit 1 ;;
  check:broken) printf '%-12s linked to %s, which has no SKILL.md\n' skill "$(readlink "$DEST")"; exit 1 ;;
  check:notdir) printf '%-12s %s is not a folder\n' skill "$DEST"; exit 1 ;;
  check:missing) printf '%-12s not installed (scripts/install-skill.sh)\n' skill; exit 1 ;;
  check:older) printf '%-12s an older version (scripts/install-skill.sh)\n' skill; exit 1 ;;
  check:other) printf '%-12s a version from another branch, not this checkout'"'"'s (scripts/install-skill.sh --force replaces it)\n' skill; exit 1 ;;
  check:edited) printf '%-12s matches no version this checkout knows: edited, or from a newer checkout (scripts/install-skill.sh --force replaces it)\n' skill; exit 1 ;;
  *:current) ;;
  *:linked|*:stalelink|*:broken) case "$mode" in check|if-unedited) ;; *) echo "skill: $DEST is a symlink; left alone" >&2 ;; esac ;;
  *:notdir) echo "skill: $DEST is not a folder; left alone" >&2; exit 1 ;;
  if-unedited:older) copy; echo "skill: updated $DEST" ;;
  if-unedited:*) ;;
  install:edited|install:other)
    echo "skill: $DEST is not a version from this checkout's history (edited, newer, or from another branch); left alone (--force replaces it)" >&2
    exit 1 ;;
  *) copy; echo "skill: installed to $DEST" ;;
esac
