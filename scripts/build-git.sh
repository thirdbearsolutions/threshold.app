#!/usr/bin/env bash
# Build the git that ships inside Threshold.app.
#
# macOS's /usr/bin/git is a stub until Apple's Command Line Tools are
# installed, so Threshold carries its own. This builds it from a pinned,
# checksummed release into app/src-tauri/binaries/git, which the bundle
# copies to Contents/MacOS/git. Building it needs the Command Line Tools;
# running the app afterwards doesn't. Does nothing if it's already built.
#
#   scripts/build-git.sh           build if missing
#   scripts/build-git.sh --force   rebuild
#
# The tarball is fetched from the first of kernel.org's hosts that serves
# it with the pinned checksum, so one host losing the file doesn't stop a
# build. THRESHOLD_GIT_MIRRORS (space-separated directories holding the
# tarball, https:// or file://) replaces that list, for a machine that
# can't reach kernel.org; the checksum still decides what is accepted.
set -euo pipefail

VERSION=2.56.0
SHA256=26c56c296b38c0695b26fa95f475f1d01704d2d38e73465ca30b0b2f5dc789d3

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/app/src-tauri/binaries/git"

if [ "${1:-}" != "--force" ] && [ -x "$OUT" ] && "$OUT" --version | grep -qx "git version $VERSION"; then
  exit 0
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
TARBALL="git-$VERSION.tar.xz"

DEFAULT_MIRRORS="https://cdn.kernel.org/pub/software/scm/git https://www.kernel.org/pub/software/scm/git https://mirrors.edge.kernel.org/pub/software/scm/git"
MIRRORS="${THRESHOLD_GIT_MIRRORS:-}"
# Only spaces counts as unset too.
[ -n "${MIRRORS//[[:space:]]/}" ] || MIRRORS="$DEFAULT_MIRRORS"

sha256_of() {
  if command -v shasum >/dev/null; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1
}

echo "==> git $VERSION: downloading"
fetched=""
missing=0
mismatched=0
for mirror in $MIRRORS; do
  url="${mirror%/}/$TARBALL"
  rm -f "$WORK/$TARBALL"
  # A host that stalls is given up on (no connection in 15s, or under
  # 1 KB/s for 30s), so the next one gets its turn.
  rc=0
  curl -fsSL --connect-timeout 15 --speed-limit 1024 --speed-time 30 -o "$WORK/$TARBALL" "$url" || rc=$?
  if [ "$rc" != 0 ]; then
    echo "    $url: could not download; trying the next host" >&2
    # 22: the host answered with an HTTP error, such as 404. 37: no such file://.
    if [ "$rc" = 22 ] || [ "$rc" = 37 ]; then missing=$((missing + 1)); fi
    continue
  fi
  got="$(sha256_of "$WORK/$TARBALL")"
  if [ "$got" != "$SHA256" ]; then
    echo "    $url: got $(wc -c <"$WORK/$TARBALL" | tr -d ' ') bytes with sha256 $got, not the pinned release; trying the next host" >&2
    mismatched=$((mismatched + 1))
    continue
  fi
  fetched="$url"
  break
done
if [ -z "$fetched" ]; then
  rm -f "$WORK/$TARBALL"
  if [ "$mismatched" != 0 ]; then
    echo "git $VERSION: no host above served $TARBALL with the pinned sha256 $SHA256." >&2
  elif [ "$missing" != 0 ]; then
    echo "git $VERSION: the hosts above that answered don't have $TARBALL." >&2
  else
    echo "git $VERSION: couldn't reach any host above. Check this machine's network access to them (proxy, firewall)." >&2
  fi
  echo "If you have the tarball or a mirror, set THRESHOLD_GIT_MIRRORS to the space-separated directories that hold it (https://… or file:///…) and run this again." >&2
  exit 1
fi
echo "    from $fetched"
tar -xf "$WORK/$TARBALL" -C "$WORK"

echo "==> git $VERSION: building"
# Only what Threshold runs: diff, rev-parse, show, init, add, commit. No
# network, Perl, Python, Tcl or translations, and no libraries beyond the
# ones every Mac has.
(cd "$WORK/git-$VERSION" && MACOSX_DEPLOYMENT_TARGET=11.0 make -j"$(sysctl -n hw.ncpu)" git \
  prefix=/usr/local \
  NO_GETTEXT=1 NO_PERL=1 NO_PYTHON=1 NO_TCLTK=1 NO_CURL=1 NO_EXPAT=1 NO_OPENSSL=1 \
  CFLAGS=-O2 >"$WORK/build.log" 2>&1) || { tail -20 "$WORK/build.log" >&2; exit 1; }

mkdir -p "$(dirname "$OUT")"
strip -o "$OUT" "$WORK/git-$VERSION/git"
# strip invalidates the linker's signature, and an unsigned binary won't
# run on Apple silicon. Sign it ad hoc, as the app is.
codesign --force --sign - --options runtime "$OUT"
"$OUT" --version
