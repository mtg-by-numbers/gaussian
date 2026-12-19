# gaussian driver

The gaussian cross-engine driver is `crates/gx-bench/examples/xengine.rs` (with its
canonical parity adapter in `crates/gx-bench/examples/xengine/canon_adapter.rs` and bot-view
builder in `crates/gx-bench/examples/xengine/canon_view.rs`, outside the protected
`crates/gx-bench/src`). It deals two-seat or four-seat games, exports the shared start file
and card facts file for the other engines (gorge, dirac, and the third-party engine), plays
either a canonical parity policy (`gx_oracle::canon`) or a native `gx-policy` baseline,
and writes the parity trace or perf-mode rolling hash.

## Build

```sh
nice -n 19 env CARGO_BUILD_JOBS="$(. tools/lib/jobs.sh; gx_jobs)" cargo build -p gx-bench --bins --profile fast
# binary: target/fast/xengine
```

The `fast` profile (no LTO, `Cargo.toml`) is for correctness and parity runs, which only need a
binary that runs. A perf comparison builds `--release` (fat LTO), which
`../gorge-side/files/scripts/perf-compare-build.sh` does.

`../gorge-side/files/scripts/perf-compare-build.sh --gaussian DIR` does this on the box
and records the commit, toolchain, profile and sha256 in `bin/manifest.json`.

## Flags

| Flag | Meaning |
|---|---|
| `--seats 2\|4` | Seat count (default `2`). Four seats take the first four `*.txt` decks in name order and rotate seating by `g % seats`. |
| `--decks DIR` | Directory of `*.txt` deck lists (kept outside the repository). |
| `--games G` | Number of games to play (`0` loads data, writes empty outputs, exits). |
| `--seed-list FILE` | One `u64` game number per line (`#` comments ignored; default `1..=G`); game `g` takes `n = seeds[g % len]` and is dealt, and its seats seeded, from `game_seed(NUMBERED, n)` ([seeding](../../../docs/seeding.md#seeding-a-series-of-games)), the seed its start line carries. |
| `--policy NAME` | `canon-fixed`, `canon-random`, or `canon-heuristic` (canonical adapter), or native `gx-policy` baselines `fixed`, `random`, `first`, `heuristic` (default `fixed`). |
| `--view masked\|clairvoyant` | View mode (`--view=masked` default). Native masked seats receive `SeatView`; clairvoyant seats receive `FullView`. Parity runs (`canon-*`, `--trace`, `--start-out`, `--facts-out`, `--facts`) are masked-only and refuse `--view=clairvoyant`. |
| `--start-out FILE` | Export one JSON Lines start deal per game after opening hands are drawn and kept. |
| `--facts-out FILE` | Export the `# facts/1` card facts table (`deck<TAB>index<TAB>mana_value<TAB>types-hex`) for every expanded index of every loaded deck, beside `--start-out`. |
| `--facts FILE` | Read card facts from `FILE` instead of building them in memory; stops with an error if any row for a loaded deck differs from gaussian's own compiled front face. |
| `--trace FILE` | Write the TSV parity trace (requires `canon-fixed`, `canon-random`, or `canon-heuristic`). Without `--trace`, canonical runs operate in perf mode and report the run-level `trace_hash` and per-kind native decision counts in stdout JSON. |
| `--trace-verbose` | Include `O` (sorted options), `P` (raw projection bytes), and under `canon-heuristic` `U` (raw bot view bytes) records in `--trace`. |
| `--pay-trace` | Lead every payment window: write one `M` record per mana window gaussian pays through (the steps in activation order, the locked cost, the pool the payment left, and — report-only, XPAY5 — the `offer=RRRR:t,…` set of sources the window offered at its first pose, filtered by the types the locked cost can spend), and name the role in the header (`pay=lead`). Requires `--trace`. `M` is side data: it never enters the rolling digest, so the same game answers identically with and without the flag. A payment part the record cannot name is written `~unknown` and counted in the stdout report's `pay_unknown`. |
| `--pay-follow FILE` | Follow a leader's payments: read every `M` record of the trace in `FILE` and pay each mana window the same way (the same sources, in the leader's order, making the same mana), then check the window reached the leader's locked cost and left the leader's pool. The header names the role (`pay=follow`) and the run writes no `M` of its own. Anything gaussian cannot follow is an `X follow …` record (`no-script`, `script-mismatch`, `cost`, `not-offered RRRR`, `wrong-mana RRRR`, `short`, `extra-step`, `pool`, `pool-mix`, `alt-cost`) and stops that game: there is no greedy fallback in follow mode. The run's stdout report carries `pay_policy_diff`, how often gaussian's own canonical set was not the leader's — a statistic of the run, never a difference — and `pay_offer_diff`, how often the window offered a different source set than the leader's `offer` trailer; the latter also writes one `g k seat leader-only follower-only` line per difference to `FILE.offer.tsv` (report-only). Requires a canonical policy; one run is either the leader (`--pay-trace`) or the follower, not both. |
| `--digest FILE` | Write one per-game summary line (the seed-list number, turns, lands, casts, attackers, life totals, winner). |
| `--kinds` | Include per-kind decision-size histograms in the stdout JSON report. |
| `--check` | Report any refused cards per deck (`<deck>\t<card>\t<reason>`) without playing. |
| `--list-cards` | Print every compiling card for the deck builder. |
| `--self-check` | Verify golden vectors (`tools/xengine/parity/golden/`), byte-equal repeated-seed traces, masked/clairvoyant views, and parity-mode view guards. |

Every game runs with `Options { autopay: true }` and every seat keeps its opening hand.

## Start-file and trace formats

The canonical vocabulary, object-ref numbering, grain rules, sync-point projection,
bot view, card facts file, and start-file JSON Lines schema are specified in
`crates/gx-oracle/src/canon.rs` (`StartGame`, `Projection`, `Action`, `CanonFixed`,
`CanonRandom`), `crates/gx-oracle/src/canon/view.rs` (`BotView`, `FactsRow`,
`dealt_index`), and `crates/gx-oracle/src/canon/heuristic.rs` (`canon_heuristic`). Each
start line records 0-based indices into the expanded deck list (`commanders`, `hand`,
`library` top first); card names never appear in start files, facts files, or traces.

The TSV trace header (`# engine=gaussian commit=... policy=... view=masked start=<sha256> seats=<N> trace=2`)
and record types (`D`, `S`, `B`, `E`, `X`, the `M` payment record `--pay-trace` writes, and
verbose `O`/`P`/`U`) are specified in `crates/gx-oracle/src/trace.rs` and compared by
`tools/xengine/parity/parity.py`. Under `canon-heuristic`, each canonical decision writes `B`
(and verbose `U`) after any `S` at the same `k` and before `D`; neither enters the rolling hash,
and neither does `M`.

## Example

```sh
target/fast/xengine \
  --seats 4 --decks /path/to/decks --games 20 --seed-list /path/to/seeds.txt \
  --policy canon-heuristic \
  --start-out /path/to/out/start.jsonl \
  --facts-out /path/to/out/facts.tsv \
  --trace /path/to/out/gaussian.trace
```
