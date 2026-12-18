#!/bin/bash
# Build Threshold for the Mac from HEAD and publish it as a GitHub release:
# the .dmg the website's Download button fetches, and the signed update
# that copies already installed upgrade themselves to.
#
#   scripts/release.sh [--check | --next | --published | --dry-run]
#
# With no option, on a Mac: publishes the next version if there is one,
# and otherwise says so and does nothing. The Release workflow
# (.github/workflows/release.yml) runs this every night.
#
# The next version is the one in app/src-tauri/tauri.conf.json when that
# is above every version tagged so far. Otherwise it is the highest tagged
# one with the last number raised by one, if anything the app is built from
# has changed since. A number is never used twice, so to withdraw a release,
# delete it and keep its tag. Nothing is committed for that: the built app and its
# release carry the number. To go to 0.2.0, set it in tauri.conf.json,
# app/package.json and Cargo.toml and merge that to main.
#
# --check      builds nothing: says whether those three files agree, and
#              whether the website links to the .dmg this publishes.
# --next       prints the version that would be published, if any.
# --published  asks GitHub whether the download and the update work.
# --dry-run    says what publishing would do, and does nothing.
#
# Publishing needs node, the GitHub CLI (`gh`, signed in), a clean checkout
# of a commit on GitHub's main with its history and tags, and the update
# signing key in TAURI_SIGNING_PRIVATE_KEY (with its password, if it has
# one, in TAURI_SIGNING_PRIVATE_KEY_PASSWORD). Installed copies only accept
# an update signed with the key whose public half is in tauri.conf.json.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="thirdbearsolutions/threshold.app"
LATEST="https://github.com/$REPO/releases/latest/download"
CONF="$ROOT/app/src-tauri/tauri.conf.json"
# Everything the app is built from.
SOURCES="app crates skills/threshold-review Cargo.toml Cargo.lock scripts/build-git.sh"

[ $# -le 1 ] || { echo "one option at most" >&2; exit 2; }
mode=publish
case "${1:-}" in
  "") ;;
  --check) mode=check ;;
  --next) mode=next ;;
  --published) mode=published ;;
  --dry-run) mode=dry-run ;;
  -h|--help) sed -n '2,31p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac

# The first top-level-looking `"version": "x.y.z"` / `version = "x.y.z"`
# line in a file, or nothing.
version_in() {
  [ -f "$1" ] || return 0
  sed -n 's/^[[:space:]]*"\{0,1\}version"\{0,1\}[[:space:]]*[:=][[:space:]]*"\([^"]*\)".*/\1/p' "$1" | head -n 1
}

if [ "$mode" = published ]; then
  for f in Threshold_aarch64.dmg Threshold.app.tar.gz latest.json; do
    curl -fsIL -o /dev/null --max-time 30 "$LATEST/$f" || { echo "$LATEST/$f doesn't download" >&2; exit 1; }
  done
  echo "published    $LATEST/Threshold_aarch64.dmg"
  exit 0
fi

base="$(version_in "$CONF")"
[[ "$base" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "no x.y.z version in $CONF" >&2; exit 1; }
for f in app/package.json Cargo.toml; do
  v="$(version_in "$ROOT/$f")"
  [ "$v" = "$base" ] || { echo "$f says ${v:-no version}, tauri.conf.json says $base" >&2; exit 1; }
done
# Where the website's Download button really goes: site.js run with just
# enough of a page to load.
command -v node >/dev/null || { echo "needs node" >&2; exit 1; }
site_url="$(node -e '
  global.document = { addEventListener() {} };
  eval(require("fs").readFileSync(process.argv[1], "utf8") + ";globalThis.T = THRESHOLD;");
  process.stdout.write(String(T.builds["mac-arm64"]));
' "$ROOT/website/js/site.js" 2>/dev/null || true)"
[ "$site_url" = "$LATEST/Threshold_aarch64.dmg" ] ||
  { echo "website/js/site.js's Mac download is ${site_url:-unreadable}, not $LATEST/Threshold_aarch64.dmg" >&2; exit 1; }
if [ "$mode" = check ]; then echo "versions     all $base, website download $site_url"; exit 0; fi

command -v gh >/dev/null || { echo "needs the GitHub CLI (gh), signed in" >&2; exit 1; }
# An unanswered question is not "no release yet": only an empty list is.
# Tags rather than releases, so a withdrawn version's number stays taken.
tag="$(gh api --paginate "repos/$REPO/tags?per_page=100" --jq '.[].name')" ||
  { echo "couldn't ask GitHub for the versions tagged so far" >&2; exit 1; }
tag="$(sed -nE 's/^v([0-9]+\.[0-9]+\.[0-9]+)$/\1/p' <<<"$tag" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)"
tag="${tag:+v$tag}"

newer() { # newer <a> <b>: whether version a is above version b
  local a b i
  IFS=. read -ra a <<<"$1"; IFS=. read -ra b <<<"$2"
  for i in 0 1 2; do
    [ "${a[$i]}" -eq "${b[$i]}" ] || { [ "${a[$i]}" -gt "${b[$i]}" ]; return; }
  done
  return 1
}

if [ -n "$tag" ]; then
  git -C "$ROOT" rev-parse -q --verify "$tag^{commit}" >/dev/null ||
    { echo "this checkout doesn't have $tag; run git fetch --tags" >&2; exit 1; }
  # Re-running an old workflow run checks out its old commit; published
  # under a new number, every installed copy would go back to it.
  git -C "$ROOT" merge-base --is-ancestor "$tag" HEAD ||
    { echo "HEAD doesn't include $tag, so it would publish older code as a newer version" >&2; exit 1; }
fi

version=""
if [ -z "$tag" ] || newer "$base" "${tag#v}"; then
  version="$base"
else
  # shellcheck disable=SC2086
  if ! git -C "$ROOT" diff --quiet "$tag" HEAD -- $SOURCES; then
    last="${tag#v}"
    version="${last%.*}.$((${last##*.} + 1))"
  fi
fi

if [ -z "$version" ]; then
  echo "nothing the app is built from has changed since $tag" >&2
  exit 0
fi
if [ "$mode" = next ]; then echo "$version"; exit 0; fi
head="$(git -C "$ROOT" rev-parse HEAD)"
if [ "$mode" = dry-run ]; then
  echo "would build $version from HEAD ($head) and publish it as v$version"
  exit 0
fi

[ "$(uname -s)" = Darwin ] || { echo "publishing needs the Mac build; run this on a Mac" >&2; exit 1; }
[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || { echo "needs the update signing key in TAURI_SIGNING_PRIVATE_KEY" >&2; exit 1; }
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

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
bundle="$ROOT/target/release/bundle"
dmg="$bundle/dmg/Threshold_${version}_aarch64.dmg"
update="$bundle/macos/Threshold.app.tar.gz"
rm -f "$dmg" "$update" "$update.sig"

# Build from HEAD, so what is published is the tagged source and nothing
# else. THRESHOLD_RELEASE makes it a copy that upgrades itself.
export THRESHOLD_RELEASE=1
(cd "$ROOT/app" && npm ci)
"$ROOT/scripts/build-git.sh"
(cd "$ROOT/app" && npm run app:build -- --bundles app,dmg \
  --config "{\"version\":\"$version\",\"bundle\":{\"createUpdaterArtifacts\":true}}")
for f in "$dmg" "$update" "$update.sig"; do
  [ -f "$f" ] || { echo "the build didn't leave $f" >&2; exit 1; }
done
if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
  echo "the build changed tracked files; not publishing" >&2
  exit 1
fi

# The same .dmg under a name that doesn't change, for the website.
cp "$dmg" "$out/Threshold_aarch64.dmg"
cp "$update" "$out/Threshold.app.tar.gz"
# What installed copies read to find this release. An update signed with
# any key but the one they know would be refused by every one of them, so
# the key ids are compared first.
node - "$CONF" "$update.sig" "$version" "https://github.com/$REPO/releases/download/v$version/Threshold.app.tar.gz" >"$out/latest.json" <<'JS'
const fs = require("fs");
const [conf, sigFile, version, url] = process.argv.slice(2);
const signature = fs.readFileSync(sigFile, "utf8").trim();
const keyId = (b64) => Buffer.from(Buffer.from(b64, "base64").toString().split("\n")[1], "base64").subarray(2, 10).toString("hex");
const known = JSON.parse(fs.readFileSync(conf, "utf8")).plugins.updater.pubkey;
if (keyId(signature) !== keyId(known)) {
  console.error("TAURI_SIGNING_PRIVATE_KEY isn't the key whose public half is in tauri.conf.json; not publishing");
  process.exit(1);
}
console.log(JSON.stringify({ version, pub_date: new Date().toISOString(), platforms: { "darwin-aarch64": { signature, url } } }, null, 2));
JS

# gh publishes only once every file is up, so nobody sees half a release.
gh release create "v$version" "$dmg" "$out/Threshold_aarch64.dmg" "$out/Threshold.app.tar.gz" "$out/latest.json" \
  --repo "$REPO" --target "$head" --latest --title "Threshold $version" \
  --notes "What changed is in CHANGELOG.md. The .dmg is for Macs with Apple silicon."
echo "published    v$version"
