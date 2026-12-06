#!/bin/sh
# Start the demo: make sure the pinned card release is present, then run the
# server. With no release and no network the server runs its invented-card
# table (--demo), saying so once. The server prints its join URL with the seat's
# token once; this script shows it with the address a browser on this machine uses.
set -u

root=/gaussian

# The release is keyed by the pin's tag: the cards volume outlives the image, and a
# release left by an older image (another tag) must never stand in for this one (the
# binary refuses it: Pin("SHA256SUMS")). fetch.sh is a no-op when the tag's directory
# is complete, and relinks .cards/oracle-grammar to it either way.
tag=$(sed -n 's/^pub const TAG: &str = "\(.*\)";/\1/p' "$root/crates/gx-front/src/ogram.rs")
if [ -n "${GX_CARD_DATA:-}" ]; then
	echo "entrypoint: GX_CARD_DATA is deprecated; use GX_ORACLE_DIR (mapped for this release)" >&2
	GX_ORACLE_DIR=${GX_ORACLE_DIR:-$GX_CARD_DATA}
fi
store=${GX_ORACLE_DIR:-$root/.cards/store}
case $store in */"$tag") ;; *) store=$store/$tag ;; esac
export GX_ORACLE_DIR="$store"
unset GX_CARD_DATA
if [ ! -s "$store/manifest.json" ]; then
	echo "entrypoint: card release $tag missing; fetching it into $store (one download)" >&2
fi
"$root/tools/cards/fetch.sh" >&2 || true

if [ "${1:-}" = gx-web ]; then
	if [ ! -s "$store/manifest.json" ]; then
		echo "entrypoint: no card release and no download: starting the invented-card demo table (--demo)" >&2
		set -- "$@" --demo
	fi
	# Art is served only from a directory the operator mounts at /art; the image
	# carries none.
	if [ -d /art ] && [ -n "$(ls -A /art 2>/dev/null)" ]; then
		echo "entrypoint: serving art from /art (--art /art)" >&2
		set -- "$@" --art /art
	else
		echo "entrypoint: no art mounted at /art; the lobby shows no card art" >&2
	fi
	[ -n "${GX_SEED:-}" ] && set -- "$@" --seed "$GX_SEED"
	[ -n "${GX_BOTS:-}" ] && set -- "$@" --bots "$GX_BOTS"
fi

# The server's join line names the container's own address; a browser on this
# machine reaches it at the published loopback port.
port=${GX_PORT:-8080}
fifo=$(mktemp -u /tmp/gx-out.XXXXXX)
mkfifo "$fifo"
sed -u "s#http://[0-9.]*:8080/#http://127.0.0.1:$port/#" <"$fifo" &
"$@" >"$fifo" &
child=$!
trap 'kill -TERM "$child" 2>/dev/null' TERM INT
wait "$child"
status=$?
# A signal interrupts the first wait (status over 128) with the child still
# running; wait again for its real exit status.
if [ "$status" -gt 128 ]; then
	wait "$child"
	status=$?
fi
rm -f "$fifo"
exit "$status"
