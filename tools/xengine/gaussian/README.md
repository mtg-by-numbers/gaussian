# gaussian driver

The gaussian two-seat driver is `crates/gx-bench/examples/xengine.rs` (outside the protected
`crates/gx-bench/src`); it is kept there because cargo builds examples from the crate. It implements
the shared flag contract (`--seats 2 --decks DIR --games G --seed-list FILE --digest FILE`, `--check`,
`--list-cards`) and is documented in `../gorge-side/files/docs/site/performance/perf-compare.md`.

Build (optimized, as the runbook does):

```sh
nice -n 19 env CARGO_BUILD_JOBS=8 cargo build -p gx-bench --examples --release
# binary: target/release/examples/xengine
```

`../gorge-side/files/scripts/perf-compare-build.sh --gaussian DIR` does this on the box and records
the commit, toolchain, profile and sha256 in `bin/manifest.json`.
