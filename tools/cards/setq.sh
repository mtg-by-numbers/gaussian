#!/usr/bin/env bash
# What stops each card of a set, in the pool or not: a set in preview is legal in no format, so
# the pool leaves its cards out and no census counts them (#6647).
#
#   tools/cards/setq.sh RELEASE_DIR CODE[,CODE...] [--prev OLD_RELEASE_DIR] [--verdicts POOL_VERDICTS.tsv] [--json]
#
# RELEASE_DIR holds a faces release (SHA256SUMS, manifest.json, faces.jsonl.gz, oracle-source.jsonl.gz):
# the pinned one (.cards/oracle-grammar) or a newer one, fetched with
#   gh release download TAG -R OWNER/oracle-grammar -D RELEASE_DIR -p SHA256SUMS -p manifest.json -p 'faces.jsonl.gz' -p 'oracle-source.jsonl.gz'
# The schema file the front end reads is rebuilt into RELEASE_DIR when it is missing
# (tools/cards/schema.py, from the grammar commit the manifest names).
#
# Prints the sets' cards that are not supported, each with its stage (`lower`: the front end
# refuses it; `compile`: the producer real games use does) and reasons, then the reasons by how
# many of the sets' cards they hold back; with --verdicts (the pool census's verdicts.tsv, from
# gx-census) also how many pool cards each is on, and with --prev the ids the older release did
# not have. Card names are never printed. The lists are kept in .spike/setq/<tag>/.
#
# A release of another schema version than the pin cannot be read: the script lists the sets'
# ids (and the new ones, with --prev), says which pin move it needs and exits 3.
# Exit status: 0 the queue was printed; 1 a step failed; 2 usage; 3 the pin must move first.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
usage() { sed -n '2,5p' "$0" >&2; exit 2; }
[ $# -ge 2 ] || usage
REL=$(realpath -e "$1") || usage
CODES=$2
shift 2
PREV="" VERDICTS="" JSON=()
while [ $# -gt 0 ]; do
	case $1 in
	--prev) [ $# -ge 2 ] || usage; PREV=$(realpath -e "$2") || usage; shift 2 ;;
	--verdicts) [ $# -ge 2 ] || usage; VERDICTS=$(realpath -e "$2") || usage; shift 2 ;;
	--json) JSON=(--json); shift ;;
	*) usage ;;
	esac
done
field() { python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1]))
for k in sys.argv[2].split("."): d=d[k]
print(d)' "$REL/manifest.json" "$1"; }
TAG=$(field tag)
SCHEMA=$(field model.schema_version)
COMMIT=$(field grammar.commit)
PIN=$(sed -n 's/^pub const SCHEMA_VERSION: i64 = \([0-9]*\);/\1/p' "$ROOT/crates/gx-front/src/ogram.rs")
REPO=$(sed -n '/^\[oracle_grammar\]/,/^\[/{s/^url = "\(.*\)"/\1/p}' "$ROOT/tools/spike/pins.toml")
[ -n "$TAG" ] && [ -n "$SCHEMA" ] && [ -n "$PIN" ] && [ -n "$REPO" ] || { echo "setq: cannot read the release's manifest or the pin" >&2; exit 1; }
OUT=$ROOT/.spike/setq/$TAG
mkdir -p "$OUT"
origin() { python3 -I "$ROOT/tools/cards/origin.py" "$@"; }

origin --release "$REL" --set "$CODES" --set-ids-out "$OUT/set.ids" >&2
if [ -n "$PREV" ]; then
	origin --release "$PREV" --set "$CODES" --set-ids-out "$OUT/prev.ids" >/dev/null
fi
if [ "$SCHEMA" != "$PIN" ]; then
	echo "setq: $TAG is schema $SCHEMA and the pin reads schema $PIN: move the pin first (crates/gx-front/src/ogram.rs)"
	echo "the sets' ids: $OUT/set.ids"
	if [ -n "$PREV" ]; then
		echo "new since the older release:"
		comm -23 "$OUT/set.ids" "$OUT/prev.ids"
	fi
	exit 3
fi
if [ ! -s "$REL/schema-$SCHEMA.json" ]; then
	echo "setq: rebuilding schema-$SCHEMA.json from history deltas (180..$SCHEMA)" >&2
	python3 -I "$ROOT/tools/cards/schema.py" \
		--url-base "${REPO/github.com/raw.githubusercontent.com}/$COMMIT/crates/oracle-ir/schema/history" \
		--start 180 --target "$SCHEMA" --out "$REL/schema-$SCHEMA.json" >&2
fi
(cd "$ROOT" && cargo run -q -p gx-bench --bin cards -- --unpinned --release "$REL" --ids "$OUT/set.ids") >"$OUT/cards.tsv"
ARGS=(--release "$REL" --set "$CODES" --queue "$OUT/cards.tsv" "${JSON[@]}")
[ -z "$PREV" ] || ARGS+=(--prev-release "$PREV")
[ -z "$VERDICTS" ] || ARGS+=(--verdicts "$VERDICTS")
origin "${ARGS[@]}"
