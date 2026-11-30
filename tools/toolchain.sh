#!/usr/bin/env bash
# The gate's pinned tools (tools/toolchain.toml): Python, Node and bazelisk.
#
#   tools/toolchain.sh fetch   # download what the cache lacks; link .bin/python, .bin/node, .bin/bazelisk
#   tools/toolchain.sh env     # the PATH line, for: eval "$(tools/toolchain.sh env)"
#   tools/toolchain.sh check   # python3 and node on that PATH are the manifest's; valgrind is new enough
#
# The cache is $GX_TOOLS (default ~/.cache/gaussian/tools), outside the checkout because CI's
# checkout removes ignored files, and shared by every checkout and runner on a box: each tool is
# checked by sha256, unpacked into a temporary directory beside its target and renamed into
# place, so a concurrent fetch that renames first is not an error. GX_TOOLS_URL_BASE replaces
# every download's directory URL (the tests serve fake assets from a local directory).
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
CACHE=${GX_TOOLS:-$HOME/.cache/gaussian/tools}

# pin SECTION KEY: KEY's value in [SECTION].
pin() {
	sed -n "/^\[$1\]\$/,/^\[/s/^$2 = \"\(.*\)\"\$/\1/p" "$ROOT/tools/toolchain.toml"
}

case "$(uname -m)" in
x86_64) ARCH=x86_64 NODE_ARCH=x64 BAZELISK_ARCH=amd64 ;;
aarch64 | arm64) ARCH=aarch64 NODE_ARCH=arm64 BAZELISK_ARCH=arm64 ;;
*)
	echo "toolchain: no pinned tools for $(uname -m)"
	exit 1
	;;
esac
PY=$(pin python version)
PY_REL=$(pin python release)
NODE=$(pin node version)
BAZELISK=$(pin bazelisk version)

# unpack TMP [BIN]: TMP/top is the one top directory of the tarball TMP/asset, or with BIN a
# directory holding TMP/asset as the executable BIN.
unpack() {
	if [ -n "${2:-}" ]; then
		mkdir "$1/top" && chmod +x "$1/asset" && mv "$1/asset" "$1/top/$2"
	else
		mkdir "$1/x" && tar -xzf "$1/asset" -C "$1/x" && mv "$1"/x/* "$1/top"
	fi
}

# get DIR URL SHA256 [BIN]: makes $CACHE/DIR from URL unless it exists.
get() {
	local dir=$1 url=${GX_TOOLS_URL_BASE:-${2%/*}}/${2##*/} sum=$3 tmp have rc=1
	[ -d "$CACHE/$dir" ] && return 0
	mkdir -p "$CACHE" && tmp=$(mktemp -d "$CACHE/.$dir.XXXXXX") || return 1
	echo "toolchain: fetching $url"
	if curl -fsSL -o "$tmp/asset" "$url"; then
		have=$(sha256sum <"$tmp/asset")
		have=${have%% *}
		if [ "$have" != "$sum" ]; then
			echo "toolchain: sha256 of $url is $have, want $sum"
		elif unpack "$tmp" "${4:-}"; then
			mv -T "$tmp/top" "$CACHE/$dir" 2>/dev/null || [ -d "$CACHE/$dir" ]
			rc=$?
		fi
	fi
	rm -rf "$tmp"
	return "$rc"
}

fetch() {
	get "python-$PY+$PY_REL" \
		"https://github.com/astral-sh/python-build-standalone/releases/download/$PY_REL/cpython-$PY+$PY_REL-$ARCH-unknown-linux-gnu-install_only.tar.gz" \
		"$(pin python "sha256_$ARCH")" &&
		get "node-$NODE" "https://nodejs.org/dist/v$NODE/node-v$NODE-linux-$NODE_ARCH.tar.gz" "$(pin node "sha256_$ARCH")" &&
		get "bazelisk-$BAZELISK" "https://github.com/bazelbuild/bazelisk/releases/download/$BAZELISK/bazelisk-linux-$BAZELISK_ARCH" \
			"$(pin bazelisk "sha256_$ARCH")" bazelisk &&
		mkdir -p "$ROOT/.bin" &&
		ln -sfn "$CACHE/python-$PY+$PY_REL" "$ROOT/.bin/python" &&
		ln -sfn "$CACHE/node-$NODE" "$ROOT/.bin/node" &&
		ln -sfn "$CACHE/bazelisk-$BAZELISK/bazelisk" "$ROOT/.bin/bazelisk"
}

env_line() {
	echo "export PATH=\"$ROOT/.bin/python/bin:$ROOT/.bin/node/bin:\$PATH\""
}

check() {
	local have min
	eval "$(env_line)"
	have=$(python3 --version 2>&1)
	[ "$have" = "Python $PY" ] || { echo "toolchain: python3 want $PY, have ${have:-none}"; return 1; }
	have=$(node --version 2>&1)
	[ "$have" = "v$NODE" ] || { echo "toolchain: node want $NODE, have ${have:-none}"; return 1; }
	min=$(pin valgrind min)
	have=$(valgrind --version 2>/dev/null)
	have=${have#valgrind-}
	if [ -n "$have" ] && [ "$(printf '%s\n%s\n' "$min" "$have" | sort -V | head -1)" != "$min" ]; then
		echo "toolchain: valgrind want $min or newer, have $have"
		return 1
	fi
	echo "toolchain: python $PY, node $NODE, bazelisk $BAZELISK, valgrind ${have:-absent} (min $min)"
}

case "${1:-}" in
fetch) fetch ;;
env) env_line ;;
check) check ;;
*)
	echo "usage: tools/toolchain.sh fetch|env|check"
	exit 2
	;;
esac
