#!/usr/bin/env bash
# shellcheck disable=SC2024,SC2054,SC2086  # redirects are meant for this shell; "-x," is perf's separator; $m is one word
# Runs as the sandboxed user (sudo -n -u "$XENG_USER" bash -s < this): build the uniform-games example in xeng's mtg-kernel clone
# offline inside bwrap (no network, /home hidden but xeng's own), release profile as the clone ships it.
set -euo pipefail
H=$(getent passwd "$(id -un)" | cut -d: -f6)
cd "$H/mk"
git rev-parse HEAD
bwrap --ro-bind / / --tmpfs /home --bind "$H" "$H" --dev /dev --proc /proc --unshare-net --unshare-pid --unshare-ipc \
  --die-with-parent --new-session --chdir "$H/mk" \
  env CARGO_HOME="$H/ch-mk" PATH="$H/rust/bin:/usr/bin:/bin" HOME="$H" CARGO_BUILD_JOBS=4 \
  nice -n 15 cargo build --release --locked --offline -p mtg-kernel --example gx_uniform_games
ls -la "$H/mk/target/release/examples/gx_uniform_games"
