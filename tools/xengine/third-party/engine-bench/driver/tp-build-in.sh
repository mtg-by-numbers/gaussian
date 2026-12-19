#!/usr/bin/env bash
# shellcheck disable=SC2024,SC2054,SC2086  # redirects are meant for this shell; "-x," is perf's separator; $m is one word
# Runs as the sandboxed user ($XENG_USER): argv1 = mode (stage|build-own|build-lto). stage reads a tar (tp/ glue + oracle/ canon code from
# the gaussian worktree) on stdin into a private local clone of cantrip at its pinned commit; build-* builds the
# xengine example offline inside bwrap, CARGO_BUILD_JOBS=4. Its home is looked up, not assumed.
set -euo pipefail
H=$(getent passwd "$(id -un)" | cut -d: -f6); C=$H/cb1219; PIN=${CANTRIP_COMMIT:?set CANTRIP_COMMIT to the pinned cantrip commit}
case "$1" in
stage)
  [ -d "$C/.git" ] || git clone -q "${CANTRIP_SRC:-$H/tp}" "$C"
  git -C "$C" checkout -q --detach "$PIN"; git -C "$C" rev-parse HEAD
  rm -rf "$H/cb-stage"; mkdir -p "$H/cb-stage"; tar -x -C "$H/cb-stage"
  E=$C/crates/cantrip-bench/examples; rm -rf "$E"; mkdir -p "$E/canon" "$E/trace"
  T=$H/cb-stage/tp; O=$H/cb-stage/oracle
  for f in xengine.rs canon_glue.rs canon_choose.rs xe_ops.rs; do sed s/third_party_engine/cantrip_engine/ "$T/$f" > "$E/$f"; done
  cp "$T/canon_map.rs" "$T/xe_files.rs" "$O/canon.rs" "$O/trace.rs" "$E/"
  cp "$O"/canon/*.rs "$E/canon/"; cp "$O"/trace/*.rs "$E/trace/"; echo staged ;;
build-own|build-lto)
  extra=(); tgt=$C/target
  if [ "$1" = build-lto ]; then extra=(CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1); tgt=$C/target-lto; fi
  bwrap --ro-bind / / --tmpfs /home --bind "$H" "$H" --dev /dev --proc /proc --unshare-net --unshare-pid --unshare-ipc \
    --die-with-parent --new-session --chdir "$C" \
    env CARGO_HOME="$H/ch" PATH="$H/rust/bin:/usr/bin:/bin" HOME="$H" RUST_MIN_STACK=536870912 CARGO_BUILD_JOBS=4 \
    CARGO_TARGET_DIR="$tgt" "${extra[@]}" nice -n 10 cargo build --release --locked --offline -p cantrip-bench --example xengine
  ls -la "$tgt/release/examples/xengine" ;;
esac
