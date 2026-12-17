#!/bin/bash
# Build Threshold from HEAD and install it into /Applications.
#
#   scripts/install.sh [--check] [--allow-dirty] [--stage] [--finish] [threshold]
#
# Threshold is the only app; naming it is optional. --check builds nothing: it reports
# whether each installed app was built from the newest commit touching it,
# and whether the threshold-review skill in ~/.claude/skills is this
# checkout's (scripts/install-skill.sh). Installing also installs the skill.
# --stage builds, but leaves a running app alone: the new build waits in
# the staging directory until --finish installs it once the app has quit.
#
# Each install records the commit it was built from (and a hash of the
# installed binary) under ~/Library/Application Support/threshold/installed/, so
# --check can tell "installed from HEAD" apart from "installed a while ago".

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ALL_APPS="threshold"
LEDGER="$HOME/Library/Application Support/threshold/installed"
# Builds waiting for their app to quit, one bundle and one record per app.
# The record is "<commit>\t<repo root>\t<subject>", read by the app itself
# to offer a restart into the new build.
STAGED="$HOME/Library/Application Support/threshold/staged"
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

check=0
allow_dirty=0
stage=0
finish=0
apps=""
for arg in "$@"; do
  case "$arg" in
    --check) check=1 ;;
    --allow-dirty) allow_dirty=1 ;;
    --stage) stage=1 ;;
    --finish) finish=1 ;;
    -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "unknown option: $arg" >&2; exit 2 ;;
    *)
      case " $ALL_APPS " in
        *" $arg "*) apps="$apps $arg" ;;
        *) echo "unknown app: $arg (expected one of: $ALL_APPS)" >&2; exit 2 ;;
      esac ;;
  esac
done
[ -n "$apps" ] || apps="$ALL_APPS"

app_dir() {
  echo "$ROOT/app"
}

# Everything an app's build reads from, relative to the repo root.
app_sources() {
  # The skill is compiled into the app, which offers to install it.
  echo "app crates/$1-core skills/threshold-review Cargo.toml Cargo.lock"
}

conf() { # conf <app> <key> -> value of a top-level string key in tauri.conf.json
  sed -n "s/^  \"$2\": \"\(.*\)\",\{0,1\}$/\1/p" "$(app_dir "$1")/src-tauri/tauri.conf.json"
}

binary_name() {
  sed -n '/^\[\[bin\]\]$/,/^name = /s/^name = "\(.*\)"$/\1/p' "$(app_dir "$1")/src-tauri/Cargo.toml"
}

# Newest commit that touched any of the app's sources.
latest_commit() {
  # shellcheck disable=SC2046
  git -C "$ROOT" log -1 --format=%H -- $(app_sources "$1")
}

report() { # report <app>: one line saying whether the installed app is current
  local app="$1" name bin installed record rec_commit rec_hash latest behind
  name="$(conf "$app" productName)"
  bin="$(binary_name "$app")"
  installed="/Applications/$name.app/Contents/MacOS/$bin"
  record="$LEDGER/$app"

  if [ ! -x "$installed" ]; then
    printf '%-12s not installed\n' "$app"; return 1
  fi
  if [ ! -f "$record" ]; then
    printf '%-12s installed, but not by this script (unknown commit)\n' "$app"; return 1
  fi
  read -r rec_commit rec_hash < "$record"
  if [ "$(shasum -a 256 "$installed" | cut -d' ' -f1)" != "$rec_hash" ]; then
    printf '%-12s installed binary differs from the one this script recorded\n' "$app"; return 1
  fi
  case "$rec_commit" in *+dirty)
    printf '%-12s built from uncommitted changes on top of %s\n' "$app" "$(git -C "$ROOT" log -1 --format=%h "${rec_commit%+dirty}")"
    return 1 ;;
  esac
  latest="$(latest_commit "$app")"
  if [ "$rec_commit" = "$latest" ] || git -C "$ROOT" merge-base --is-ancestor "$latest" "$rec_commit" 2>/dev/null; then
    printf '%-12s current (%s)\n' "$app" "$(git -C "$ROOT" log -1 --format='%h %s' "$rec_commit")"
    return 0
  fi
  # shellcheck disable=SC2046
  behind="$(git -C "$ROOT" rev-list --count "$rec_commit..HEAD" -- $(app_sources "$app") 2>/dev/null || echo '?')"
  printf '%-12s out of date: %s commit(s) since %s\n' "$app" "$behind" "$(git -C "$ROOT" log -1 --format=%h "$rec_commit")"
  return 1
}

if [ "$check" = 1 ]; then
  status=0
  for app in $apps; do report "$app" || status=1; done
  "$ROOT/scripts/install-skill.sh" --check || status=1
  exit "$status"
fi

[ "$(uname)" = Darwin ] || { echo "installing into /Applications is macOS-only" >&2; exit 1; }

# Put a bundle in place of the installed one and record what it is.
# Returns 2 when nothing changed (the installed app is as it was), and 1
# when the app may be half done; the message says which part.
place() { # place <app> <bundle> <commit>
  local app="$1" from="$2" commit="$3" name bin dest hash
  # Called as `place … || …`, so set -e doesn't stop it: each step says so.
  name="$(conf "$app" productName)" && [ -n "$name" ] || return 2
  bin="$(binary_name "$app")" && [ -n "$bin" ] || return 2
  dest="/Applications/$name.app"
  rm -rf "$dest.installing" "$dest.previous" || return 2
  if ! ditto "$from" "$dest.installing"; then
    rm -rf "$dest.installing"
    echo "$name: couldn't copy the build to /Applications; the installed app was left as it was" >&2
    return 2
  fi
  # Check the copy against the bundle it came from before it replaces the
  # installed app or is recorded. (Not against target/release/$bin: the
  # bundler signs the copy it puts in the .app, so those never match.)
  if ! cmp -s "$dest.installing/Contents/MacOS/$bin" "$from/Contents/MacOS/$bin"; then
    rm -rf "$dest.installing"
    echo "$name: the copy in /Applications doesn't match the build in $from; the installed app was left as it was" >&2
    return 2
  fi
  # Swap, keeping the old app until the new one is in place.
  if [ -e "$dest" ] && ! mv "$dest" "$dest.previous"; then
    rm -rf "$dest.installing"
    echo "$name: couldn't move the installed app aside; it was left as it was" >&2
    return 2
  fi
  if ! mv "$dest.installing" "$dest"; then
    rm -rf "$dest.installing"
    if [ ! -e "$dest.previous" ] || mv "$dest.previous" "$dest"; then
      echo "$name: couldn't put the new build in place; the installed app was left as it was" >&2
      return 2
    fi
    echo "$name: couldn't put the new build in place, nor the old one back: it is at $dest.previous" >&2
    return 1
  fi
  rm -rf "$dest.previous"
  # Record it as soon as it's in place, so --check tells the truth.
  if ! { hash="$(shasum -a 256 "$dest/Contents/MacOS/$bin")" && mkdir -p "$LEDGER" &&
         echo "$commit ${hash%% *}" > "$LEDGER/$app"; }; then
    echo "$name: installed, but not recorded; scripts/install.sh --check can't vouch for it" >&2
    return 1
  fi
  # Only refreshes Launch Services; the app is installed either way.
  "$LSREGISTER" -f "$dest" || echo "$name: installed, but lsregister failed" >&2
}

if [ "$finish" = 1 ]; then
  # Install whatever was staged for an app that has since quit, and reopen
  # it if it quit in order to update.
  for app in $apps; do
    [ -d "$STAGED/$app.app" ] || continue
    bin="$(binary_name "$app")"
    if pgrep -x "$bin" >/dev/null; then echo "$app: still running; staged build waits"; continue; fi
    commit="$(cut -f1 "$STAGED/$app")"
    echo "==> $app: installing the staged build ($commit)"
    rc=0
    place "$app" "$STAGED/$app.app" "$commit" || rc=$?
    if [ "$rc" != 0 ]; then
      # Drop the staged build rather than keep it: scripts/auto-install.sh
      # would retry it every few seconds, and a failure here mostly repeats.
      # If the app quit to update and is untouched, reopen it.
      rm -rf "$STAGED/$app.app" "$STAGED/$app"
      echo "$app: dropped the staged build; run scripts/install.sh to build and install again" >&2
      if [ -e "$STAGED/$app.restart" ]; then
        rm -f "$STAGED/$app.restart"
        [ "$rc" != 2 ] || open "/Applications/$(conf "$app" productName).app"
      fi
      exit 1
    fi
    rm -rf "$STAGED/$app.app" "$STAGED/$app"
    if [ -e "$STAGED/$app.restart" ]; then
      rm -f "$STAGED/$app.restart"
      open "/Applications/$(conf "$app" productName).app"
    fi
    report "$app" || true
  done
  exit 0
fi

# An install should correspond to a commit, or --check can't vouch for it.
if [ "$allow_dirty" = 0 ]; then
  for app in $apps; do
    # shellcheck disable=SC2046
    if [ -n "$(git -C "$ROOT" status --porcelain -- $(app_sources "$app"))" ]; then
      echo "$app has uncommitted changes; commit them or pass --allow-dirty" >&2
      exit 1
    fi
  done
fi

mkdir -p "$LEDGER"
head="$(git -C "$ROOT" rev-parse HEAD)"

for app in $apps; do
  dir="$(app_dir "$app")"
  name="$(conf "$app" productName)"
  identifier="$(conf "$app" identifier)"
  bin="$(binary_name "$app")"
  built="$ROOT/target/release/bundle/macos/$name.app"
  dest="/Applications/$name.app"

  echo "==> $name: building from $(git -C "$ROOT" log -1 --format='%h %s' HEAD)"
  [ -d "$dir/node_modules" ] || (cd "$dir" && npm ci)
  "$ROOT/scripts/build-git.sh"
  (cd "$dir" && npm run app:build -- --bundles app)

  commit="$head"
  # shellcheck disable=SC2046
  [ -z "$(git -C "$ROOT" status --porcelain -- $(app_sources "$app"))" ] || commit="$head+dirty"

  if [ "$stage" = 1 ] && pgrep -x "$bin" >/dev/null; then
    # Someone may be in the middle of using it. The build waits beside it
    # until it quits, or until it asks to restart into it.
    echo "==> $name: running, so staging the build instead of installing it"
    mkdir -p "$STAGED"
    rm -rf "$STAGED/$app.app"
    ditto "$built" "$STAGED/$app.app"
    printf '%s\t%s\t%s\n' "$commit" "$ROOT" "$(git -C "$ROOT" log -1 --format=%s "$head")" > "$STAGED/$app"
    continue
  fi
  # A direct install supersedes anything staged earlier.
  rm -rf "$STAGED/$app.app" "$STAGED/$app"

  was_running=0
  if pgrep -x "$bin" >/dev/null; then
    was_running=1
    echo "==> $name: quitting the running copy"
    osascript -e "quit app id \"$identifier\"" >/dev/null
    for _ in $(seq 1 50); do pgrep -x "$bin" >/dev/null || break; sleep 0.2; done
    if pgrep -x "$bin" >/dev/null; then
      echo "$name did not quit; close it and re-run" >&2
      exit 1
    fi
  fi

  echo "==> $name: installing to $dest"
  rc=0
  place "$app" "$built" "$commit" || rc=$?
  if [ "$rc" != 0 ]; then
    # Reopen only the untouched old app; after another failure it may be
    # half replaced.
    [ "$rc" != 2 ] || [ "$was_running" = 0 ] || open "$dest"
    exit 1
  fi

  [ "$was_running" = 0 ] || open "$dest"
  report "$app"
done

# The agent's half ships with the app's: an agent running last month's
# skill against this build is how a reviewer's note goes unanswered.
# A staged build is the commit hook's, which never installs a skill
# nobody asked for: it only refreshes an older copy.
if [ "$stage" = 1 ]; then
  "$ROOT/scripts/install-skill.sh" --if-unedited || true
else
  "$ROOT/scripts/install-skill.sh" || true
fi
