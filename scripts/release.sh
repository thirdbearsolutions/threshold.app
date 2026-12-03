#!/bin/bash
# Publish the Mac build as a GitHub release, where the website's Download
# button points.
#
#   scripts/release.sh [--check | --published | --dry-run]
#
# With no option, on a Mac: uploads the .dmg that `npm run app:build` left in
# target/release/bundle/dmg/ to the release v<version> of this repository,
# creating the release (tagged at HEAD) if it doesn't exist yet and
# replacing the .dmg if it does. Needs the GitHub CLI (`gh`), signed in.
#
# --check      builds and uploads nothing: says whether the version in
#              tauri.conf.json, app/package.json, Cargo.toml and
#              website/js/site.js agree, and whether site.js's Mac download
#              is this version's release. Exit 1 if not.
# --published  --check, then asks GitHub whether the download link works.
#              Exit 1 if the .dmg for this version isn't published yet.
# --dry-run    says what publishing would do, and does nothing.
#
# Publishing needs HEAD on GitHub's main, a clean tree, and a .dmg built
# after HEAD's commit. A release already tagged elsewhere is never moved:
# a new build is a new version.
#
# The version comes from app/src-tauri/tauri.conf.json. To release a new
# version, change it there, in app/package.json, Cargo.toml and
# website/js/site.js, build, run this, and only then deploy the website,
# whose Download button 404s until the release has the .dmg.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="thirdbearsolutions/threshold.app"
SITE="$ROOT/website/js/site.js"

[ $# -le 1 ] || { echo "one option at most" >&2; exit 2; }
mode=publish
case "${1:-}" in
  "") ;;
  --check) mode=check ;;
  --published) mode=published ;;
  --dry-run) mode=dry-run ;;
  -h|--help) sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac

# The first top-level-looking `version: "x.y.z"` / `"version": "x.y.z"` /
# `version = "x.y.z"` line in a file, or nothing.
version_in() {
  [ -f "$1" ] || return 0
  sed -n 's/^[[:space:]]*"\{0,1\}version"\{0,1\}[[:space:]]*[:=][[:space:]]*"\([^"]*\)".*/\1/p' "$1" | head -n 1
}

version="$(version_in "$ROOT/app/src-tauri/tauri.conf.json")"
[ -n "$version" ] || { echo "no version in app/src-tauri/tauri.conf.json" >&2; exit 1; }
tag="v$version"
dmg_name="Threshold_${version}_aarch64.dmg"
url="https://github.com/$REPO/releases/download/$tag/$dmg_name"

problems=0
for f in app/package.json Cargo.toml website/js/site.js; do
  v="$(version_in "$ROOT/$f")"
  if [ "$v" != "$version" ]; then
    echo "$f says ${v:-no version}, tauri.conf.json says $version" >&2
    problems=1
  fi
done
# Where the website's Download button really goes: site.js run with just
# enough of a page to load, when node is here (it is wherever the app
# builds); otherwise whether it names the releases at all.
if command -v node >/dev/null && [ -f "$SITE" ]; then
  site_url="$(node -e '
    global.document = { addEventListener() {} };
    eval(require("fs").readFileSync(process.argv[1], "utf8") + ";globalThis.T = THRESHOLD;");
    process.stdout.write(String(T.builds["mac-arm64"]));
  ' "$SITE" 2>/dev/null || true)"
  if [ "$site_url" != "$url" ]; then
    echo "website/js/site.js's Mac download is ${site_url:-unreadable}, not $url" >&2
    problems=1
  fi
elif ! grep -q "github.com/$REPO/releases/download/" "$SITE" 2>/dev/null; then
  echo "website/js/site.js doesn't point its download at $REPO's releases" >&2
  problems=1
fi

case "$mode" in
  check)
    [ "$problems" = 0 ] && echo "release      $tag, website download $url"
    exit "$problems"
    ;;
  published)
    [ "$problems" = 0 ] || exit 1
    if curl -fsIL -o /dev/null --max-time 30 "$url"; then
      echo "release      $tag published: $url"
      exit 0
    fi
    echo "release      $tag not published yet: $url doesn't download" >&2
    echo "             on a Mac: npm run app:build in app/, then scripts/release.sh" >&2
    exit 1
    ;;
esac

[ "$problems" = 0 ] || { echo "fix the versions first (scripts/release.sh --check)" >&2; exit 1; }

dmg="$ROOT/target/release/bundle/dmg/$dmg_name"
head="$(git -C "$ROOT" rev-parse HEAD)"

if [ "$mode" = dry-run ]; then
  echo "would publish $dmg"
  echo "        as $url"
  echo "        on release $tag: created and tagged at $head, or, if it exists,"
  echo "        its .dmg replaced only when it is tagged at $head already"
  [ -f "$dmg" ] || echo "note: $dmg doesn't exist yet; build it with npm run app:build in app/"
  exit 0
fi

[ "$(uname -s)" = Darwin ] || { echo "publishing needs the Mac build; run this on a Mac" >&2; exit 1; }
command -v gh >/dev/null || { echo "needs the GitHub CLI (gh), signed in" >&2; exit 1; }
[ -f "$dmg" ] || { echo "no $dmg; build it first: cd app && npm run app:build" >&2; exit 1; }
if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
  echo "the working tree has uncommitted changes; release from a clean checkout" >&2
  exit 1
fi
# The release is tagged at HEAD, so HEAD has to be on GitHub's main.
behind="$(gh api "repos/$REPO/compare/main...$head" --jq .status 2>/dev/null || true)"
case "$behind" in
  identical|behind) ;;
  "") echo "HEAD ($head) isn't on GitHub; push it to main first" >&2; exit 1 ;;
  *) echo "HEAD ($head) isn't on $REPO's main ($behind); merge and push it first" >&2; exit 1 ;;
esac
# A .dmg older than HEAD's commit was built from something earlier.
if [ "$(stat -f %m "$dmg")" -lt "$(git -C "$ROOT" log -1 --format=%ct HEAD)" ]; then
  echo "$dmg_name is older than HEAD's commit; rebuild it: cd app && npm run app:build" >&2
  exit 1
fi

if gh release view "$tag" --repo "$REPO" >/dev/null 2>&1; then
  tagged="$(gh api "repos/$REPO/commits/$tag" --jq .sha 2>/dev/null || true)"
  if [ "$tagged" != "$head" ]; then
    echo "release $tag is tagged at ${tagged:-an unknown commit}, not HEAD ($head)." >&2
    echo "A new build is a new version: raise the version, then release again." >&2
    exit 1
  fi
  gh release upload "$tag" "$dmg" --repo "$REPO" --clobber
  echo "replaced $dmg_name on release $tag (rebuilt from the same commit)"
else
  gh release create "$tag" "$dmg" --repo "$REPO" --target "$head" \
    --title "Threshold $version" \
    --notes "What changed is in CHANGELOG.md. The .dmg is for Macs with Apple silicon."
  echo "published release $tag"
fi
echo "download: $url"
