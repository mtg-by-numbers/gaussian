#!/usr/bin/env bash
# Fetches or installs the static checks' tools, each pinned; a no-op for a tool
# already present at its pinned version. A tools/gate.sh step (`static-tools`).
#
#   .bin/shellcheck: a release binary checked by sha256 (like bazelisk)
#   cargo-deny:     cargo install --locked into ~/.cargo/bin
#   cargo-machete:  cargo install --locked into ~/.cargo/bin
#
# tools/static/report.sh adds cargo-llvm-cov and cargo-mutants (`tools.sh report`).
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1

SHELLCHECK_VERSION=v0.11.0
SHELLCHECK_SHA256_LINUX_X86_64=8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198
SHELLCHECK_SHA256_LINUX_AARCH64=12b331c1d2db6b9eb13cfca64306b1b157a86eb69db83023e261eaa7e7c14588
CARGO_DENY_VERSION=0.20.2
CARGO_MACHETE_VERSION=0.9.2
CARGO_LLVM_COV_VERSION=0.9.1
CARGO_MUTANTS_VERSION=27.1.0

fetch_shellcheck() {
	if [ -x .bin/shellcheck ] && .bin/shellcheck --version | grep -qx "version: ${SHELLCHECK_VERSION#v}"; then
		return 0
	fi
	local arch sum tmp
	case "$(uname -m)" in
	x86_64) arch=x86_64 sum=$SHELLCHECK_SHA256_LINUX_X86_64 ;;
	aarch64 | arm64) arch=aarch64 sum=$SHELLCHECK_SHA256_LINUX_AARCH64 ;;
	*)
		echo "no pinned shellcheck for $(uname -m)"
		return 1
		;;
	esac
	mkdir -p .bin
	tmp=$(mktemp -d .bin/shellcheck.XXXXXX) || return 1
	curl -fsSL -o "$tmp/sc.tar.xz" \
		"https://github.com/koalaman/shellcheck/releases/download/$SHELLCHECK_VERSION/shellcheck-$SHELLCHECK_VERSION.linux.$arch.tar.xz" &&
		echo "$sum  $tmp/sc.tar.xz" | sha256sum -c --quiet - &&
		tar -xJf "$tmp/sc.tar.xz" -C "$tmp" &&
		mv "$tmp/shellcheck-$SHELLCHECK_VERSION/shellcheck" .bin/shellcheck
	local rc=$?
	rm -rf "$tmp"
	return "$rc"
}

# cargo_tool BIN CRATE VERSION: installs CRATE@VERSION unless `cargo BIN --version` reports it.
cargo_tool() {
	local bin=$1 crate=$2 version=$3
	if cargo "$bin" --version 2>/dev/null | grep -qw "$version"; then
		return 0
	fi
	echo "installing $crate $version"
	cargo install --locked --quiet --version "$version" "$crate"
}

case "${1:-gate}" in
gate)
	fetch_shellcheck || exit 1
	cargo_tool deny cargo-deny "$CARGO_DENY_VERSION" || exit 1
	cargo_tool machete cargo-machete "$CARGO_MACHETE_VERSION" || exit 1
	echo "static tools: shellcheck ${SHELLCHECK_VERSION#v}, cargo-deny $CARGO_DENY_VERSION, cargo-machete $CARGO_MACHETE_VERSION"
	;;
report)
	cargo_tool llvm-cov cargo-llvm-cov "$CARGO_LLVM_COV_VERSION" || exit 1
	cargo_tool mutants cargo-mutants "$CARGO_MUTANTS_VERSION" || exit 1
	# runners on one box share RUSTUP_HOME: serialise component installs
	flock "${RUSTUP_HOME:-$HOME/.rustup}/.gx-component.lock" rustup component add llvm-tools-preview >/dev/null || exit 1
	echo "report tools: cargo-llvm-cov $CARGO_LLVM_COV_VERSION, cargo-mutants $CARGO_MUTANTS_VERSION"
	;;
*)
	echo "usage: tools/static/tools.sh [gate|report]"
	exit 2
	;;
esac
