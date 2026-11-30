#!/bin/sh
# Start the demo: make sure the pinned card release is present, then run the
# server. With no release and no network the server runs its invented-card
# table (--demo), saying so once. The server prints its join URL with the seat's
# token once; this script shows it with the address a browser on this machine uses.
set -u

root=/gaussian
release=$root/.cards/oracle-grammar

if [ ! -s "$release/manifest.json" ]; then
	echo "entrypoint: card data missing; fetching the pinned release into $root/.cards (first start; one download)" >&2
	"$root/tools/cards/fetch.sh" >&2 || true
fi

if [ "${1:-}" = gx-web ]; then
	if [ ! -s "$release/manifest.json" ]; then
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
