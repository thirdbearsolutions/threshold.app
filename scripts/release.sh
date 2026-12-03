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
#              tauri.conf.json, app/package.json and website/js/site.js agree,
#              and whether site.js points its download at this repository's
#              releases. Exit 1 if not.
# --published  --check, then asks GitHub whether the download link works.
#              Exit 1 if the .dmg for this version isn't published yet.
# --dry-run    says what publishing would do, and does nothing.
#
# The version comes from app/src-tauri/tauri.conf.json. To release a new
# version, change it there, in app/package.json and in website/js/site.js,
# build, run this, then deploy the website.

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
  -h|--help) sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac

# The first "version": "x.y.z" in a file, or nothing.
version_in() {
  sed -n 's/.*"\{0,1\}version"\{0,1\}: *"\([^"]*\)".*/\1/p' "$1" | head -n 1
}

version="$(version_in "$ROOT/app/src-tauri/tauri.conf.json")"
[ -n "$version" ] || { echo "no version in app/src-tauri/tauri.conf.json" >&2; exit 1; }
tag="v$version"
dmg_name="Threshold_${version}_aarch64.dmg"
url="https://github.com/$REPO/releases/download/$tag/$dmg_name"

problems=0
pkg="$(version_in "$ROOT/app/package.json")"
site="$(version_in "$SITE")"
if [ "$pkg" != "$version" ]; then
  echo "app/package.json says $pkg, tauri.conf.json says $version" >&2
  problems=1
fi
if [ "$site" != "$version" ]; then
  echo "website/js/site.js says ${site:-no version}, tauri.conf.json says $version" >&2
  problems=1
fi
if ! grep -q "github.com/$REPO/releases/download/" "$SITE"; then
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
  echo "        on release $tag, tagged at $head if it doesn't exist yet"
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
if ! git -C "$ROOT" branch -r --contains "$head" 2>/dev/null | grep -q .; then
  echo "HEAD ($head) isn't pushed; push it first so the release can be tagged there" >&2
  exit 1
fi

if gh release view "$tag" --repo "$REPO" >/dev/null 2>&1; then
  gh release upload "$tag" "$dmg" --repo "$REPO" --clobber
  echo "replaced $dmg_name on release $tag"
else
  gh release create "$tag" "$dmg" --repo "$REPO" --target "$head" \
    --title "Threshold $version" \
    --notes "What changed is in CHANGELOG.md. The .dmg is for Macs with Apple silicon."
  echo "published release $tag"
fi
echo "download: $url"
