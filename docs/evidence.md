# Evidence report

How much each milestone is proven, as numbers, one row per day. Each number is read from the tool
that already reports it (`tools/analytics/evidence.py`); a number with no cheap source says
"not yet measured", never a zero. The pins workflow appends the day's row to
`docs/hld/spec/evidence.json` and writes this page.

## What each number proves

<details>
<summary>Numbers, milestones and sources: 6 rows</summary>

| Number | Milestone | Source |
|---|---|---|
| Ledger coverage | Cross-engine proof and ledger | `gx-ledger` (CR ids that follow: a passing scenario and a mutant that breaks it) |
| Mutant kill rate | Cross-engine proof and ledger | `tools/static/report.sh mutants` (`mutants-summary.txt`) |
| Parity | Cross-engine proof and ledger | `tools/xengine/parity/parity.py` over a farm run |
| Census | Lowering: next families | the census floors (`crates/gx-compile/tests/census.counts`) |
| Bench drift | Speed passes | `docs/hld/spec/bench-baseline.json`, gated rows |
| Four-seat no-stall | M1: four-seat Commander games | `runs/evidence-nostall.toml` over the play runner (its summary line) |

</details>

## Trend

| Date | Commit | Ledger coverage | Mutant kill rate | Parity | Census | Bench drift | Four-seat no-stall |
|---|---|---|---|---|---|---|---|
| 2026-12-06 | `4801a20` | 1,500 of 3,329 (45.1%) | not yet measured | not yet measured | 15,036 compiled | -6.89% worst, 2 of 15 over 2%, measured at `8a6fad5` | 1,600 of 1,600 no stall (100.0%); 0 capped |

## Bench drift by gated row

The newest row's gated rows, baseline `8a6fad5` against the baseline at `5a61595`.

<details>
<summary>Drift per gated row: 15 rows</summary>

| Gated row | Drift |
|---|---|
| `blob@4` | +0.00%, measured at `8a6fad5` |
| `cast_resolve@4` | +0.00%, measured at `8a6fad5` |
| `derive_dirty1@4` | +0.00%, measured at `8a6fad5` |
| `derive_dirty1@8` | -0.09%, measured at `8a6fad5` |
| `fork@4` | +0.00%, measured at `8a6fad5` |
| `legal@4` | +3.23%, measured at `8a6fad5` |
| `legal@8` | +3.15%, measured at `8a6fad5` |
| `real_cmdr_game@4` | -6.89%, measured at `8a6fad5` |
| `replace_choice@4` | -1.01%, measured at `8a6fad5` |
| `search_mark@4` | -1.17%, measured at `8a6fad5` |
| `search_mark@8` | -1.05%, measured at `8a6fad5` |
| `transition@4` | +0.39%, measured at `8a6fad5` |
| `transition@8` | +1.07%, measured at `8a6fad5` |
| `trigger_wipe@4` | +0.21%, measured at `8a6fad5` |
| `undo_1@4` | -4.86%, measured at `8a6fad5` |

</details>
