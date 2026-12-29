#!/usr/bin/env bash
# Fetch the pinned oracle-grammar face release into a cache directory and link it at
# .cards/oracle-grammar (gitignored; the front end, `real_game` and the search-sim bench rows read it).
#
#   tools/cards/fetch.sh            # fetch if missing, verify, link
#   GX_ORACLE_DIR=/dir tools/cards/fetch.sh  # the cache directory (default ~/.cache/gaussian/oracle-grammar/<tag>)
#
# One pin, in crates/gx-front/src/ogram.rs (TAG, SCHEMA_SHA256); the repository the release is
# published in and the schema's commit are [oracle_grammar] in tools/spike/pins.toml. The
# release's files are downloaded to a temp directory beside the cache, checked against the
# release's SHA256SUMS (and the schema against the pin), and only then moved into place, so a
# failed download never leaves a half cache and a reader never sees half a release. A directory
# that is named for another release, or holds one (or anything else under another name), is
# refused: it is never written into or removed.
# `lowered-*.jsonl`, `source-*.jsonl` and `poc-decks.tsv` in the directory are derived caches the
# front end and the real_game test write themselves; they are not fetched.
# Prints the directory on its last line; exits 1 on a failed download or checksum.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OGRAM=$ROOT/crates/gx-front/src/ogram.rs
TAG=$(sed -n 's/^pub const TAG: &str = "\(.*\)";/\1/p' "$OGRAM")
SCHEMA_VERSION=$(sed -n 's/^pub const SCHEMA_VERSION: i64 = \([0-9]*\);/\1/p' "$OGRAM")
SCHEMA_SHA=$(sed -n 's/^pub const SCHEMA_SHA256: &str = "\(.*\)";/\1/p' "$OGRAM")
SCHEMA_FILE=$(sed -n 's/^pub const SCHEMA_FILE: &str = "\(.*\)";/\1/p' "$OGRAM")
PIN=$(sed -n '/^\[oracle_grammar\]/,/^\[/{s/^sha = "\(.*\)"/\1/p}' "$ROOT/tools/spike/pins.toml")
REPO=$(sed -n '/^\[oracle_grammar\]/,/^\[/{s/^url = "\(.*\)"/\1/p}' "$ROOT/tools/spike/pins.toml")
[ -n "$TAG" ] && [ -n "$SCHEMA_VERSION" ] && [ -n "$SCHEMA_SHA" ] && [ -n "$SCHEMA_FILE" ] && [ -n "$PIN" ] && [ -n "$REPO" ] || { echo "card data: cannot read the pin from $OGRAM or pins.toml" >&2; exit 1; }
ASSETS="SHA256SUMS manifest.json faces.jsonl.gz oracle-source.jsonl.gz"
if [ -n "${GX_CARD_DATA:-}" ]; then
  echo "card data: GX_CARD_DATA is deprecated; use GX_ORACLE_DIR (mapped for this release)" >&2
  : "${GX_ORACLE_DIR:=$GX_CARD_DATA}"
fi
DEST=${GX_ORACLE_DIR:-$HOME/.cache/gaussian/oracle-grammar/$TAG}

have() { for f in $ASSETS "$SCHEMA_FILE"; do [ -s "$1/$f" ] || return 1; done; }

# One release's directory is never another's: trees on two pins share a machine.
refuse() { echo "card data: $DEST $1, not the pinned release $TAG; nothing written (unset GX_ORACLE_DIR, or name another directory)" >&2; exit 1; }
NAME=$(basename "$DEST")
case "$NAME" in faces-oracle-*) [ "$NAME" = "$TAG" ] || refuse "is named for another release" ;; esac
if [ -s "$DEST/manifest.json" ]; then
  HELD=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get("tag"))' "$DEST/manifest.json" 2>/dev/null) || HELD=unreadable
  [ "$HELD" = "$TAG" ] || [ "$HELD$NAME" = "unreadable$TAG" ] || refuse "holds release $HELD"
elif [ "$NAME" != "$TAG" ] && [ -d "$DEST" ] && [ -n "$(ls -A "$DEST")" ]; then
  refuse "holds other files"
fi

if ! have "$DEST"; then
  mkdir -p "$(dirname "$DEST")"
  TMP=$(mktemp -d "$(dirname "$DEST")/.fetch.XXXXXX")
  trap 'rm -rf "$TMP"' EXIT
  for f in $ASSETS; do
    echo "card data: downloading $f" >&2
    curl -fsSL --retry 3 -o "$TMP/$f" "$REPO/releases/download/$TAG/$f" || { echo "card data: download of $f failed ($TAG)" >&2; exit 1; }
  done
  echo "card data: rebuilding $SCHEMA_FILE from history deltas (180..$SCHEMA_VERSION)" >&2
  python3 -I "$ROOT/tools/cards/schema.py" \
    --url-base "${REPO/github.com/raw.githubusercontent.com}/$PIN/crates/oracle-ir/schema/history" \
    --start 180 --target "$SCHEMA_VERSION" \
    --out "$TMP/$SCHEMA_FILE" \
    --sha256 "$SCHEMA_SHA" \
    || { echo "card data: rebuild of $SCHEMA_FILE failed" >&2; exit 1; }
  (cd "$TMP" && grep -E ' (manifest\.json|faces\.jsonl\.gz|oracle-source\.jsonl\.gz)$' SHA256SUMS | sha256sum -c --quiet) \
    || { echo "card data: checksum mismatch against the release's SHA256SUMS" >&2; exit 1; }
  [ "$(sha256sum "$TMP/$SCHEMA_FILE" | cut -c1-64)" = "$SCHEMA_SHA" ] || { echo "card data: $SCHEMA_FILE does not match the pin" >&2; exit 1; }
  # Renames on one filesystem: the new directory is complete before it has the name, and an
  # incomplete old one is moved aside whole. A racing fetch that won leaves a complete directory.
  if have "$DEST"; then
    rm -rf "$TMP"
  else
    [ ! -e "$DEST" ] || mv "$DEST" "$TMP.old"
    mv -T "$TMP" "$DEST"
    rm -rf "$TMP.old"
  fi
  trap - EXIT
fi

mkdir -p "$ROOT/.cards"
ln -sfn "$DEST" "$ROOT/.cards/oracle-grammar"
echo "card data: $TAG linked at .cards/oracle-grammar" >&2
echo "$DEST"
