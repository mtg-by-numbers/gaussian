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

No rows yet: not yet measured.
