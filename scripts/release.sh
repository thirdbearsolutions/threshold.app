#!/bin/bash
# Build the Mac .dmg from HEAD and publish it as a GitHub release, where
# the website's Download button points.
#
#   scripts/release.sh [--check | --published | --dry-run]
#
# With no option, on a Mac: checks that HEAD is clean and on GitHub's
# main, builds the .dmg from it (so what is published is what is tagged),
# and uploads it to the release v<version> of this repository, creating
# the release tagged at HEAD. Needs the GitHub CLI (`gh`), signed in.
#
# --check      builds and uploads nothing: says whether the version in
#              tauri.conf.json, app/package.json, Cargo.toml and
#              website/js/site.js agree, and whether site.js's Mac download
#              is this version's release. Needs node. Exit 1 if not.
# --published  --check, then asks GitHub whether the download link works.
#              Exit 1 if the .dmg for this version isn't published yet.
# --dry-run    says what publishing would do, and does nothing.
#
# A version is published once: a tag already at another commit, or a
# release that already has its .dmg, stops the script. A new build is a
# new version.
#
# The version comes from app/src-tauri/tauri.conf.json. To release a new
# version, change it there, in app/package.json, Cargo.toml and
# website/js/site.js and merge to main; the Release workflow
# (.github/workflows/release.yml) runs this on a Mac runner. Until the
# release has its .dmg, the website shows "Build from source" in place of
# the download.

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
  -h|--help) sed -n '2,28p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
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
# enough of a page to load.
if ! command -v node >/dev/null; then
  echo "checking website/js/site.js needs node" >&2
  problems=1
elif [ -f "$SITE" ]; then
  site_url="$(node -e '
    global.document = { addEventListener() {} };
    eval(require("fs").readFileSync(process.argv[1], "utf8") + ";globalThis.T = THRESHOLD;");
    process.stdout.write(String(T.builds["mac-arm64"]));
  ' "$SITE" 2>/dev/null || true)"
  if [ "$site_url" != "$url" ]; then
    echo "website/js/site.js's Mac download is ${site_url:-unreadable}, not $url" >&2
    problems=1
  fi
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
    echo "             on a Mac: scripts/release.sh" >&2
    exit 1
    ;;
esac

[ "$problems" = 0 ] || { echo "fix the versions first (scripts/release.sh --check)" >&2; exit 1; }

dmg="$ROOT/target/release/bundle/dmg/$dmg_name"
head="$(git -C "$ROOT" rev-parse HEAD)"

if [ "$mode" = dry-run ]; then
  echo "would build $dmg from HEAD ($head)"
  echo "        and publish it as $url,"
  echo "        on release $tag tagged at HEAD, unless $tag is already"
  echo "        tagged elsewhere or its release already has the .dmg"
  exit 0
fi

[ "$(uname -s)" = Darwin ] || { echo "publishing needs the Mac build; run this on a Mac" >&2; exit 1; }
command -v gh >/dev/null || { echo "needs the GitHub CLI (gh), signed in" >&2; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "the GitHub CLI isn't signed in: gh auth login" >&2; exit 1; }
if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
  echo "the working tree has changes; release from a clean checkout" >&2
  exit 1
fi

# The release is tagged at HEAD, so HEAD has to be on GitHub's main.
if ! status="$(gh api "repos/$REPO/compare/main...$head" --jq .status 2>/dev/null)"; then
  echo "GitHub doesn't know HEAD ($head); push it to main first" >&2
  exit 1
fi
case "$status" in
  identical|behind) ;;
  *) echo "HEAD ($head) isn't on $REPO's main ($status); merge and push it first" >&2; exit 1 ;;
esac

# A version is published once. The tag, if it exists, must already be at
# HEAD: GitHub would otherwise keep it where it is and ignore --target.
if tagged="$(gh api "repos/$REPO/commits/$tag" --jq .sha 2>/dev/null)"; then
  if [ "$tagged" != "$head" ]; then
    echo "$tag is already tagged at $tagged, not HEAD ($head)." >&2
    echo "A new build is a new version: raise the version, then release again." >&2
    exit 1
  fi
fi
existing=""
if gh release view "$tag" --repo "$REPO" >/dev/null 2>&1; then
  existing=yes
  if gh release view "$tag" --repo "$REPO" --json assets --jq '.assets[].name' | grep -qx "$dmg_name"; then
    echo "release $tag already has $dmg_name: $url" >&2
    echo "A new build is a new version: raise the version, then release again." >&2
    exit 1
  fi
fi

# Build from HEAD, so the .dmg is the tagged source and nothing else.
rm -f "$dmg"
(cd "$ROOT/app" && npm ci)
"$ROOT/scripts/build-git.sh"
(cd "$ROOT/app" && npm run app:build -- --bundles dmg)
[ -f "$dmg" ] || { echo "the build didn't leave $dmg" >&2; exit 1; }
if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
  echo "the build changed tracked files; not publishing" >&2
  exit 1
fi

if [ -n "$existing" ]; then
  gh release upload "$tag" "$dmg" --repo "$REPO"
  echo "added $dmg_name to release $tag"
else
  gh release create "$tag" "$dmg" --repo "$REPO" --target "$head" \
    --title "Threshold $version" \
    --notes "What changed is in CHANGELOG.md. The .dmg is for Macs with Apple silicon."
  echo "published release $tag"
fi
echo "download: $url"
