#!/usr/bin/env bash
# standing.sh: the standing lockstep run (#2909, #3436): pairs15 under all three policies, published
# to docs/hld/spec/parity-latest.json for the pins workflow's patch. Design: docs/hld/12-state-blob.md,
# "Cross-engine parity", X3 and X7; the report and alerts: standing.py.
#
#   tools/xengine/parity/standing.sh [--out DIR]
#
# Run from the gaussian checkout it measures. It builds that checkout's xengine driver (the fast
# profile), takes the sister engine's driver from `standing-driver.sh path`, and runs
# `lockstep.py run --corpus pairs15.toml --publish docs/hld/spec/parity-latest.json`, so the
# committed file is the previous standing number and the new one replaces it in the work tree.
#
# Inputs outside the repository (deck files hold card names; the sister driver is built by hand):
#   GX_PARITY_DECKS  the pair directories (default ~/.cache/gaussian/xengine/fdn-1v1/decks/pairs)
#   GORGE_CARDS      the sister engine's card corpus (default: the driver's env.sh)
#   GX_PARITY_GORGE  the follower binary (default: enginebench of `standing-driver.sh path`)
# A runner without them (a spot box) measures nothing: it prints `parity: not measured` and exits 0
# with the file unchanged. A driver older than this checkout's gorge-side files prints a warning
# and still measures (it is rebuilt by hand); a drop the old driver causes still alerts.
#
# Exit status: 0, lockstep.py's 3 after publishing when a line starts `PARITY DROP` or
# `PARITY STALE` (the run goes red the way the backstop's does), 1 when the build fails, 2 when
# lockstep.py cannot run the corpus.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
HERE=$ROOT/tools/xengine/parity
OUT=$ROOT/.spike/parity-standing
while [[ $# -gt 0 ]]; do
	case "$1" in
		--out) OUT=$2; shift 2 ;;
		*) echo "standing: unknown argument: $1" >&2; exit 2 ;;
	esac
done

DECKS=${GX_PARITY_DECKS:-$HOME/.cache/gaussian/xengine/fdn-1v1/decks/pairs}
DRIVER_SH=$ROOT/tools/xengine/gorge-side/files/scripts/standing-driver.sh
DRIVER=$(bash "$DRIVER_SH" path 2>/dev/null) || DRIVER=""
GORGE=${GX_PARITY_GORGE:-${DRIVER:+$DRIVER/enginebench}}
if [[ -z $GORGE || ! -x $GORGE ]]; then
	echo "parity: not measured on this runner: no standing gorge driver"
	exit 0
fi
if [[ -z ${GORGE_CARDS:-} && -n $DRIVER && -f $DRIVER/env.sh ]]; then
	GORGE_CARDS=$(sed -n 's/^export GORGE_CARDS=//p' "$DRIVER/env.sh")
fi
for need in "$DECKS" "${GORGE_CARDS:-}"; do
	if [[ -z $need || ! -d $need ]]; then
		echo "parity: not measured on this runner: no ${need:-GORGE_CARDS} directory"
		exit 0
	fi
done
[[ -n ${GX_PARITY_GORGE:-} ]] || bash "$DRIVER_SH" check --gaussian "$ROOT" || echo "parity: WARN the gorge driver is older than tools/xengine/gorge-side/files"

export GX_ORACLE_DIR=${GX_ORACLE_DIR:-$("$ROOT/tools/cards/fetch.sh" | tail -n 1)}
(cd "$ROOT" && nice -n 19 cargo build -q --locked --profile fast -p gx-bench --bin xengine) \
	|| { echo "parity: the xengine driver did not build"; exit 1; }

rm -rf "$OUT"
mkdir -p "$OUT"
exec python3 -I "$HERE/lockstep.py" run --corpus "$HERE/corpus/pairs15.toml" --decks "$DECKS" \
	--gx "${CARGO_TARGET_DIR:-$ROOT/target}/fast/xengine" --gorge "$GORGE" --cards "$GORGE_CARDS" \
	--jobs "${GX_JOBS:-4}" --out "$OUT" --commit "$(git -C "$ROOT" rev-parse HEAD)" \
	--date "$(git -C "$ROOT" log -1 --format=%cI)" --publish "$ROOT/docs/hld/spec/parity-latest.json"
