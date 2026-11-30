#!/usr/bin/env bash
# The browser client: the reference project's web client at the commit pinned in
# tools/spike/pins.toml ([gorge] sha), with gaussian's facelift overlay
# (deploy/client/overlay/) copied over it. None of the client's own files are
# kept in this repository; deploy/docker/Dockerfile's client stage does the same
# assembly. Docs: docs/hld/21-web-client.md, "The client".
#
#   tools/web/client.sh OUT [assemble|check|all]
#
#   assemble  OUT/web is the pinned client with the overlay applied, plus the few
#             files outside web/ its own tests read; then npm ci, and the Chromium its
#             unit tests launch (Playwright's cache, ~/.cache/ms-playwright)
#   check     the client's own type check, lint, unit tests and build (the bundle
#             lands in OUT/server/gorged/webdist, the directory gx-web --web serves)
#   all       both (the default)
#
# The source is downloaded at the pin, or copied from a local checkout of the
# reference project named by GX_CLIENT_SRC (read only; it must be at the pin).
# OUT must not be under /tmp; a directory under .spike/ is the usual choice. Exit status 3:
# a download (the source, npm packages, Chromium) failed.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:?usage: tools/web/client.sh OUT [assemble|check|all]}
step=${2:-all}

sha=$(awk '/^\[gorge\]/{g=1;next} /^\[/{g=0} g&&/^sha/{gsub(/[" ]/,"",$0);sub(/^sha=/,"",$0);print;exit}' "$root/tools/spike/pins.toml")
url=$(awk '/^\[gorge\]/{g=1;next} /^\[/{g=0} g&&/^url/{gsub(/[" ]/,"",$0);sub(/^url=/,"",$0);print;exit}' "$root/tools/spike/pins.toml")
if [ -z "$sha" ] || [ -z "$url" ]; then
	echo "client: no [gorge] pin in tools/spike/pins.toml" >&2
	exit 1
fi

# The files outside web/ that the client's own unit tests read, by path from the
# reference project's root.
extras=(
	scripts/ensure-playwright.sh
	server/gorged/testdata/web-create-pod.json
	server/gorged/testdata/web-create-pod-text.json
	server/host/httpapi/testdata/web-deck-check.json
	server/host/httpapi/testdata/web-deck-report.json
	server/host/manabrewhttp/testdata/golden/2seat.ndjson.gz
)

# fetched CMD...: a download; when it fails the script exits 3 (tools/gate.sh tells it apart).
fetched() {
	"$@" || {
		echo "client: download failed: $*" >&2
		exit 3
	}
}

assemble() {
	rm -rf "$out/web"
	mkdir -p "$out"
	if [ -n "${GX_CLIENT_SRC:-}" ]; then
		echo "client: copying web/ from $GX_CLIENT_SRC (expected at $sha)"
		tar -C "$GX_CLIENT_SRC" --exclude=node_modules --exclude=test-results -cf - web "${extras[@]}" | tar -C "$out" -xf -
	else
		local tgz="$out/src.tar.gz" base
		base=${url#https://github.com/}
		echo "client: downloading $base at $sha"
		fetched curl -fsSL "https://codeload.github.com/$base/tar.gz/$sha" -o "$tgz"
		tar -C "$out" -xzf "$tgz" --strip-components=1 --wildcards '*/web' "${extras[@]/#/*/}"
		rm -f "$tgz"
	fi
	# The overlay replaces only the files replaced.sha256 names, and only while the
	# pinned originals are the ones it was written against.
	(cd "$out/web" && sha256sum -c --quiet "$root/deploy/client/replaced.sha256")
	cp -R "$root/deploy/client/overlay/." "$out/web/"
	mkdir -p "$out/server/gorged"
	(cd "$out/web" && fetched npm ci --no-audit --no-fund && fetched bash ../scripts/ensure-playwright.sh)
}

check() {
	cd "$out/web" || exit 1
	npm run check
	npm run lint
	npm test
	npm run build
	echo "client: built $out/server/gorged/webdist"
}

case "$step" in
assemble) assemble ;;
check) check ;;
all) assemble && check ;;
*) echo "client: unknown step $step" >&2; exit 2 ;;
esac
