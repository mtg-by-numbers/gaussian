# Run files: batched play

`cargo run --release -p gx-bench --example play -- RUNFILE.toml [--workers N] [--resume]`
plays every (seat order, seed) pair of a run file on `N` worker threads (default: the
available cores minus two) and writes one JSON row per game. `play --check FILE...`
parses and validates files and plays nothing.

Card data is loaded once per process. Each worker links each order's table once and
reuses its program for every seed of that order. Work items go out by an atomic
counter; one writer puts the rows in (order, seed) order, so the output file is
byte-identical at any worker count. Rows carry no wall time (the summary does) and
record the commit they were played at.

## Run-file keys

```toml
[run]
name = "m1-soak"
decks = ["001", "002", "004", "005"]   # four deck stems
lists = "ids"                          # ids | names
standins = true                        # stand in for cards that do not compile
orders = "cyclic"                      # cyclic | all | ["0123", "1032"]
seeds = [1, 2000]                      # inclusive
cap = 20000                            # decisions per game; past it the game is a loop
out = "out/m1-soak.jsonl"              # relative to the run file unless absolute
metrics = false                        # true: per-seat metrics tables on stderr (actions, attack and target matrices,
                                       # life lost by turn, library out, turns, starts, wins, eliminations)

[[seat]]                               # one entry = all four seats; otherwise exactly four
policy = "commander"                   # see below

[expect]                               # the run exits 1 if any line is false
loops = 0                              # games that hit the decision cap, exactly
panics = 0
errors = 0
same_at_workers = [1, 4]               # replay the first 40 games at these counts; rows byte-identical

[[expect.seat]]                        # optional: the seat position's whole 95 % interval inside the bounds
seat = 0
win_share_min = 0.15
win_share_max = 0.35
```

Every table is strict: an unknown key, a duplicate key or a wrong type is refused with
`file:line`. Orders name the deck each seat takes: `"1230"` seats deck 1 first.
`lists = "ids"` reads `crates/gx-bench/tests/m1/<stem>.ids.tsv` (or `GX_DECKS_DIR`);
`"names"` reads `GX_DECKS_DIR/precons/<stem>.txt`.

Policies are looked up by name in one table (`POLICIES` in `crates/gx-bench/examples/play/mod.rs`).
Today it holds `commander`, the policy `gx-bench --decks --play` plays, and `uniform`, uniform
over the posed list (each answer drawn from the decision seed, so a game is a function of its
seed). The four seats name one policy; mixed seats are refused (exit 2). Others register by
name and are refused until they do.

## Rows, summary and exit codes

A row holds the commit, order, seed, seat policies, outcome (`ended`, `deccap`,
`turncap`, `panic`, `error`), winning seat positions, turns, decisions, the decision
hash, casts, commander casts and capacity stalls. A panic in one game is caught and
recorded with its message; the run goes on. `--resume` skips the pairs already in
`out` (a row of another commit or seats is refused) and leaves the file as a fresh
run would.

The last stdout line is one JSON summary: wall time, outcome counts, mean turns, wins and
win share with a 95 % interval (ten seed blocks, mean +- 1.96 standard errors) per seat
position and per policy, and each `[expect]` line held or failed.

Exit codes: 0 every expectation held, 1 an expectation failed, 2 the run file or output
file is bad, 3 the card data is missing (never a silent pass).

## Suites

| Suite | Tables and seeds | Expectations | When it runs |
|---|---|---|---|
| `smoke.toml` | id lists, cyclic orders, seeds 1..16 | no loops, no panics, same at 1 and 4 workers | played by `tests/play_suites.rs` |
| `continuous.toml` | three tables, 2000 seeds per table, order and cycle, forever | no loops, panics, errors or replay mismatches | a local service (see "Continuous soak" in `docs/bench/methods.md`) |
| `m1-soak.toml` | id lists, cyclic orders, seeds 1..2000 | no loops, panics or errors | by hand |
| `m1-soak-names.toml` | name lists, all 24 orders, seeds 1..300 | the same | by hand |

None is wired into CI. Output lands in `runs/out/` (ignored by git).

## Continuous mode

`[run] mode = "continuous"` plays forever from a cursor instead of one seed range. It takes
`batch`, `cursor`, `evidence`, `evidence_max_mb`, `rebase_seeds`, `replay_every` and
`[[table]]` entries (each: `name`, `decks`, `lists`, `standins`, `orders`, `seats`) in place of
`decks`, `seeds` and `[[seat]]`. Every path is relative to `GX_SOAK_DIR`, and the runner
refuses to start without it. `[expect]` adds `replay_mismatches`. See `continuous.toml`.
