# Third-party engine, local sandboxed benchmark

Scripts to build and measure a third-party Rust rules engine's own benchmark on this machine.
Nothing from that repository is copied here; its source is cloned into a scratch directory
that is never committed.

- `run.sh CLONE OUT [CORE] [RUNS] [GAMES]`: clone, self-check, fetch, build the bench crate
  only, one warm run, then RUNS (default 5) pinned runs under `/usr/bin/time -v`, plus an unpinned scaling run. Refuses to time anything when load per core is above 0.1. `SMOKE=1` builds and plays 8 games only.
- `summarize.py OUT`: median, min and max over the runs from the logs.
- `xengine.rs`: the cross-engine comparison's two-seat driver for this engine (the shared fixed
  policy and flag contract; `--check`, `--list-cards`). Written against its public API; gorge's
  `scripts/perf-compare-build.sh` copies it into the engine's checkout as an example of its bench
  crate and builds it there. The four-engine runbook is `tools/xengine/runbook.md`.

Run timed runs only on a quiet box; numbers from a loaded machine are provisional. The engine's bench plays two seats with its own random seat; see
`tools/xengine/third-party/third-party-local.md` and `tools/xengine/runbook.md`.
