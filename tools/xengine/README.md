# xengine: cross-engine performance comparison

Saved setup (owner order 12-01) for comparing four rules engines on the same two decks at two seats
under one fixed policy: gaussian, gorge, dirac (gorge's machine-learning engine) and a third-party
Rust engine (the third-party engine). One runner reports wall ns per game and per decision, CPU ns,
`instructions:u` per game and per decision, median and spread over 6 rounds, in one `results.json`.

| Path | What |
|---|---|
| `runbook.md` | The 13-minute run on a quiet 32-vCPU box (about 30 minutes login to results), step by step. |
| `plan.md` | Design background: workload, metrics, what is and is not comparable. |
| `gaussian/` | How to build the gaussian two-seat driver. The source is `crates/gx-bench/examples/xengine.rs`. |
| `third-party/` | Scripts, the driver source and notes for the third-party engine. Nothing of its source is copied. `headtohead.sh` is the quarantine box's head-to-head run (#3441). |
| `gorge-side/` | The gorge half: runner scripts, the gorge and dirac drivers, the docs page, as plain files under `files/`, plus `gorge-perf-compare.patch` (`git diff origin/main...HEAD` of the local gorge branch `perf-compare`) to re-apply with `git apply`. |
| `parity/` | The trace comparison: `parity.py` names each game's first difference and its class; `classes.py` is the uncapped class census and the roadmap M2 measure over a run directory, with the sub-classes a named finding already explains in `known-classes.tsv`; `matched.py` is the two-engine head-to-head's matched set and per-engine run hash (header, `D`, `E`, `X` only across engines; each engine's own trace within it) and its Callgrind and DHAT readers. `game_labels.py` names, for one batch whose gaussian trace is verbose, the differing games a row of `game-labels.tsv` explains (issue and Oracle id), the games that used a workaround for a fault of partner B's card data, and the stopped games with their error. `card_costs.py` lists the cards whose mana cost partner B has otherwise than gaussian. No run data is committed, so its tests build traces in a temp dir. |
| `fuzz/` | Fuzzed-deck tooling (decision pending, #3686): `seed.py` is the Python twin of gaussian's SplitMix64 seeding contract (`crates/gx-policy/src/seed.rs`, checked against `crates/gx-policy/golden/seed.tsv`), and `pool.py` builds hashed per-partner card pools (`ids.txt`, `POOL.json`) outside the repository, reads partner-B supported-card evidence as data only, and cross-checks facts against public card-data tables. |

Quarantine-box flow: the third-party clone and build are untrusted code. Run the whole runbook on a
throwaway quarantine spot box (the `gx-spot` skill, quarantine mode: no IAM role, no agent forwarding,
non-sudo user), never on a development machine. Step 0 packs the sources, steps 1-4 run on the box,
step 5 copies back under 1 MB of results, then the box is deleted.

Re-applying the gorge side: in a gorge checkout at the matching `origin/main`,
`git apply tools/xengine/gorge-side/gorge-perf-compare.patch`. The patch is generated from
`gorge-side/files/` (including `internal/xcanon/`, the gorge and dirac canonical adapters,
and the build/run scripts); the build script stages `internal/xcanon/` into the gorge checkout
and copies gaussian's `crates/gx-oracle/src/{canon,trace}.rs` alongside the third-party driver.

Caveats:

- Each engine plays gaussian's deal: in parity runs (`--parity`), gaussian writes `start.jsonl`
  and every other engine plays that deal from `--start`; a perf row is valid only when its
  `trace_hash` matches the parity run's for that engine and policy.
- Canonical decisions are comparable; native ones are per engine (each engine's native decision
  grain differs, so compare canonical decisions across engines and native decisions within one
  engine).
- Instruction counters need `kernel.perf_event_paranoid <= 2` (the runbook sets 1) and a box that
  exposes the PMU; otherwise `results.json` says so and the instruction columns are empty.
- Numbers are only meaningful on a quiet box (the run refuses above 0.1 load per physical core).
- Third-party row uses that engine's own release profile (no LTO); `--third-party-lto` adds an LTO row.
- Four-seat parity plays the substituted lists exactly; a refusal stops the run.
- `--payment own|follow|both` says how a payment is compared. `own` (the default, and every number
  measured before it) lets each engine pay its own way, so two legal payments for one locked cost
  show up as first differences even though neither breaks a rule (CR 106.4, 107.4, 601.2b,
  601.2f-h, 605.3a: any set of sources that pays the cost is legal, and which one a player picks is
  their choice). `follow` makes the comparison do the paying: each leader records every payment it
  made (gaussian `--pay-trace`, gorge `-pay-trace`, one `M` record per window) and each follower
  pays that record back (gaussian `--pay-follow`, gorge `-pay-follow`), then one direction is one
  `parity.py` comparison — `gorge-lead`: gorge, dirac and gaussian-f (pairs `dirac~gorge`,
  `gaussian-f~gorge`, `dirac~gaussian-f`); `gaussian-lead`: gaussian and gorge-f. `both` adds the
  own-versus-own pairs. Every pair in `parity-<policy>.json` carries its `direction`, and each
  follower's `pay_policy_diff` (how often its own canonical pick was not the leader's, the noise
  the mode removes) is summed in `results.json["parity"]["pay_policy_diff"]`. A `payment` class in
  a followed pair is printed as a **driver defect**: it means a follow gap the follower failed to
  report as `X follow` (`parity.py` marks the field `after-follow`).
- Report-only, from the same `M` records: each side also computes the set of sources its window
  offered at the window's first pose, the leader writes its own into an optional trailing
  `offer=RRRR:t,…` field, and each follower compares the two. A mismatch is `pay_offer_diff` (a
  statistic, never a class and never an `X`), and the runner writes the first 20 differences with
  their `g k seat` keys to `<parity>.offer.tsv` (`results.json["parity"]["pay_offer_diff"]` sums
  them). A source only one side offers is either a real bug (a summoning-sick `{T}` ability,
  CR 302.6; mana whose restriction forbids this spell, CR 106.6) or a usefulness-filter
  difference; the owner decides after a week whether it becomes a class. Gorge records no set for
  a payment it settles from an offered plan (a plan decision shows plans, not sources), so
  `gorge-lead` compares its window payments only.
- Answer-script lockstep: a leader trace (its `D` records are the script) is handed to a follower,
  which submits the leader's answer at every posed canonical decision, by canonical action code.
  The gorge driver takes `-script FILE` / `-lslog FILE`; the gaussian driver takes `--script FILE` /
  `--lslog FILE`, so either engine can lead. There is no tolerance for a truncated last row beyond
  ignoring it, and a `D` row that repeats a `(game, k)` pair is a hard error. The log is one `L` row
  per posed decision -- `L game k kind purpose n option-hash submitted-code index status note` --
  plus a `C` footer per status, in both drivers, so one reader (`xpar-report.py`) aggregates the two
  directions in one table. The statuses are `match` (same option count and hash: the follower keeps
  its own policy's answer, which is the leader's whenever the two policies agree), `options` (same
  k, different option set: the leader's code is submitted through the follower's own option list),
  `missing-code` (a matching set whose leader code is absent on the follower's side), `no-row` (a
  decision the leader did not pose: the policy answers, and the game continues) and `leader-extra`
  (leader rows no follower decision reached, counted once at exit). A one-option elision advances no
  k on either side, so it consumes no script row; the two engines elide different numbers of
  internal decisions, which is why k comes from the canonical counter and never from a native step.
  Because gaussian poses more canonical decisions per game than gorge does, a followed game runs past
  the leader's last row of that game and logs `no-row` from there to its end while every leader row
  before it is answered -- the same grain difference the other direction reports as `leader-extra`,
  and never a mid-game misalignment. Both directions report the same first-difference classes per
  policy (measured at `5937faacf`: over 20 seeds, four seats and the four substituted lists,
  `canon-fixed` payment 9, projection 3, sequence 2, options 1 in each direction, `match` 85.5% of
  the answered decisions when gorge follows and 85.2% when gaussian follows). A script whose
  header's `start=` digest or `seats=` is not this run's stops the run by name instead of comparing
  two different games, and an empty script leaves every trace byte-identical. The gorge driver's
  `-pay-min` answers a cast with `Intent{Announce}` and drives the CR 601.2g mana window to the
  canonical-minimum set (fewest creature sources, then fewest sources, then ascending refs),
  counting `PayMinFallbacks` in the result's `detail` when no paying subset is found; with the
  answer-script flags off every trace is unchanged.
- `--batch-games N` (with `--payment follow|both`, `--parity-only` and `--seed-list`) plays the
  seed list N seeds at a time, one `run` invocation per batch, and sums the batches into one
  `parity-<policy>.json`. One game process at a time, so an invocation stays inside ten minutes;
  a batch over 540 s stops the run (a smaller batch is the fix, never a longer timeout).
- The `canon-heuristic` parity row compares gaussian, gorge and dirac using gaussian's `facts.tsv` (`botview` names differing bot-input fields); the third-party engine is skipped for `canon-heuristic` (two-seat driver, no bot view yet; owner question D-XB2).

## The standing gorge driver

Cross-engine runs on a development box take the gorge driver from one stamped build, never a
hand-built binary. `gorge-side/files/scripts/standing-driver.sh build --gorge DIR` takes a gorge
checkout with no tracked changes and its corpus linked (a fresh detached worktree of gorge
`origin/main`, then gorge's `scripts/link-cards.sh`), copies this tree's `gorge-side/files/`
driver sources over it (so a reused checkout never keeps stale copies), runs
`perf-compare-build.sh` there, takes the copies back out, and writes the binaries,
`manifest.json` and a `STAMP` (gorge commit, gaussian commit, the tree id of `gorge-side/files`,
the `enginebench` sha256, the Go version, the build date, `payment-min: yes` when the binary
has `-pay-min`) to `~/.cache/gaussian/xengine/driver/<gaussian sha>-<gorge sha>/`, then points
`~/.cache/gaussian/xengine/driver/current` at it. A run takes `enginebench` from
`$(standing-driver.sh path)/enginebench`; `standing-driver.sh check` fails when the driver is
older than this checkout's `gorge-side/files`. `enginebench` is the single gorge binary: it has
`-pay-min` (`paymin.go`) and the answer-script flags `-script` and `-lslog` (`lockstep.go`), so no
split build is needed. `standing-driver-test.sh` tests the verb without building anything.

### The lockstep follower pin

The gaussian-led lockstep follower is pinned to gorge commit `41413d221d` (owner decision
D-GORGE-PIN, 12-06; local branch `xe/r9-chance-decline`, not on gorge `origin/main`). It is
`5fb36733d9` (local branch `xe/r8-defined-player-apnap`) plus one commit: a `rules.ChancePlanner`
may return `rules.ChanceUnplanned` to decline a draw, which then stands as the engine's own value,
so the overlay's planner answers only the draws of a bottom order the leader shared (#2985) and
leaves every other draw as before (`engine/rules/chance.go`). `5fb36733d9` is
`a7efd53d64` (local branch `xe/r7-division-cap`) plus four commits: `Defined$ Player` lists the
players in APNAP order from the active player (CR 101.4, `engine/effects/context.go`), so an
each-player choice such as a discard is asked active player first, not the ability's controller
first (#2882); a vote still asks its voters in turn order from its controller (CR 701.38a,
`votersFromController` in `engine/effects/vote.go`); and the two gorge tests that read the old
order read the new one. `a7efd53d64` is the earlier pin `58ba4a455a` plus one commit: `rules.Config.MaxDivisionOptions`, which `canon.go` sets
to `maxDivisionOptions` (1<<20) so gorge asks every combat damage division (CR 510.1c) instead of
assigning one past its default cap of 128 options. `gorge-side/files/` matches that commit: every
`cmd/enginebench` and `internal/xcanon` file there is either the pin's own version or a newer one
of this tree's (the canonical adapter files the later PRs changed), so the follower builds from the
pin plus every overlay file, with nothing dropped. Build it without editing gorge, from a detached
gorge worktree at the pin with its corpus linked:

```sh
python3 - <<'PY' > overlay.json   # every overlay file, mapped onto the gorge worktree $G
import json, os, sys
g, base = os.environ["G"], "tools/xengine/gorge-side/files"
rep = {os.path.join(g, os.path.relpath(os.path.join(d, f), base)): os.path.abspath(os.path.join(d, f))
       for top in ("cmd", "internal") for d, _, fs in os.walk(os.path.join(base, top)) for f in fs}
json.dump({"Replace": rep}, sys.stdout, indent=1)
PY
(cd "$G" && go build -overlay "$OLDPWD/overlay.json" -o "$OUT/enginebench" ./cmd/enginebench)
```

A file of this tree that is older than the pin's breaks that build (`c.notePayMinFallback
undefined` was the symptom when `paymin.go`, `decks.go` and `main.go` lagged it); refresh such a
file from the pin rather than dropping it.

## The fixed-corpus lockstep run

`parity/lockstep.py run` is the whole gaussian-leads lockstep comparison in one command: it checks
the corpus's deck digests (`parity/corpus/pairs15.toml`: fifteen two-seat pairs, 8 seeds each, the
deck files outside the repository), plays each pair under each policy with gaussian leading and the
sister engine's standing driver following (`-script`, `-lslog`, `-pay-min`), compares with
`parity.py`, and writes `parity-<policy>.json` and the counts-only `summary.json`
(`--publish FILE` copies it for the pins path, which alone writes `docs/hld/spec/parity-latest.json`):

```sh
export GORGE_CARDS=CARDS GX_ORACLE_DIR=RELEASE   # the two engines' card data
python3 -I tools/xengine/parity/lockstep.py run --corpus tools/xengine/parity/corpus/pairs15.toml \
  --decks DECKS/pairs --gx BIN/gaussian-xengine --gorge BIN/enginebench --jobs 6 --out OUT --commit SHA
```

The headline is identical games over the corpus's games: a game a driver failed to play, or that
`parity.py` excluded, counts against it. The run takes under a minute on 6 cores.

After the headlines the run prints the known-class report (`parity/standing.py`, design X7): every
first-difference sub-class a row of `parity/known-classes.tsv` does not match, most frequent first,
then every row that matched nothing as `stale, remove me`. The labels never change a count.

## The standing run

`parity/standing.sh` is the standing run (#2909, #3436): it builds this checkout's xengine driver,
takes the sister driver from `standing-driver.sh path` (on the runner box, `current` is the
lockstep follower pin built as in "The lockstep follower pin" above, with a `STAMP` and an
`env.sh` naming `GORGE_CARDS`) and the decks from `GX_PARITY_DECKS`, and runs
`lockstep.py run` over `pairs15.toml` under all three policies with `--publish
docs/hld/spec/parity-latest.json`. No workflow runs it (the daily run in pins is off, owner 01-01); run
by hand. The pins path ships a changed file in its patch; a runner without the decks or the driver prints `parity: not measured`
and ships nothing. The file it replaces is the previous standing number, which carries the state
between runs:

- known rows are scoped by the table's `corpus` column: the run reads only the rows of the corpus
  it plays, so a row seen on another corpus (the twelve `results-1204c` rows) keeps its evidence
  for `classes.py m2` but never explains, nor goes stale in, a standing run.
- `stale_runs`: for each known row that matched nothing, the consecutive runs it has done so. A
  row stale for 3 runs fails the run with `PARITY STALE <class> <fields>`: remove the row. A run in
  which a driver failed on a pair holds the counts (it could not have seen the row), as the sister
  farm lifts a cordon only after clean probes where the card appeared. Three, because the corpus
  is fixed and deterministic (a fixed difference is stale from its commit on), so the count only
  gives the fixer about four hours to drop the row and keeps one bad driver build from failing it.
- a policy that lost more than 2 identical games since the previous number prints `PARITY DROP
  <policy>: <was> -> <now> of <games> games identical` and fails the run, the way the backstop
  reports red (`gh run list --workflow pins --event schedule --branch main --limit 1`). The lower
  number is still published, so the next run is green again unless it drops further.

## The parity summary

`parity/summary.py` turns `parity.py compare` JSON into the counts-only `docs/hld/spec/parity-latest.json` (date, commit, engines, per-policy counts; the standing run adds `corpus` and `stale_runs`); the standing run writes it through the pins patch path, and the evidence report reads it and states its date. Absent, the row says "not yet measured".

## Fuzzed corpora

Fuzzed parity corpora (decision pending, #3686) complement the fixed `pairs15`
corpus with deterministic, colour-aware 60-card (or 40-card) two-seat decks drawn from the cards
that gaussian and a partner both support.

- **Seeding (`fuzz/seed.py`)**: a Python twin of gaussian's SplitMix64 contract
  (`crates/gx-policy/src/seed.rs`: `splitmix64`, `mix`, `child`, `stream`, plus unbiased `below` by
  rejection sampling). Every row of `crates/gx-policy/golden/seed.tsv` is verified in
  `fuzz/test_seed_pool.py`, and stdlib `random` is forbidden anywhere under `tools/xengine/fuzz/`.
- **Pools (`fuzz/pool.py`)**: intersects gaussian's compiled card facts TSV with a partner's
  supported Oracle ids and a format's legal ids (explicit `--format-ids` or the facts table's
  legality word), then applies a named filter profile:
  - all profiles (`sister`, `partner-a`, `partner-b`) drop multi-face layouts, snow-cost cards and
    nonland no-cost cards;
  - `partner-a` also drops hybrid, Phyrexian and `{X}` costs (its canonical payment cannot encode
    them); `sister` and `partner-b` add nothing.
  The output directory receives sorted `ids.txt` (its sha256 is the pool hash, independent of input
  order) and `POOL.json` (pins, format, profile version, input digests and counts before and after
  each filter; never card names or paths).
- **The pool of the build in use (`fuzz/poolnow.py`, #5105)**: no outside run reads a stored list of
  cards that were supported, skipped or refused on an older build. `poolnow.py build --facts F --check C
  --build SHA --out DIR` derives the pool from the two engines' answers of that build (gaussian's
  `xengine --list-cards --facts-table`, and the other engine's refusals of those cards) and reads nothing
  of an older pool; it writes `ids.txt` and `STAMP.json` (the build, the counts, the hash of `ids.txt`; no
  names) and prints the build and the count. `poolnow.py check --pool DIR --build SHA` exits 1 for a pool
  made on another build ("old"), a pool whose `ids.txt` is not the stamped one, or one with no stamp; a
  run calls it before it reads a pool. A report that says "Z unsupported" names the build it was asked on
  and marks one older than the build in use (`unsupported_label`). The two-face filter is still the
  documented one-face rule here; measuring it again is the next part of #5105.
- **Evidence and cross-check**: `pool.py partner-b --evidence FILE` reads a supported-card id list
  (plain text, TSV, JSON or JSONL) strictly as data and runs nothing of the partner's. `pool.py
  diff` is a warn-only cross-check of a facts TSV (or built pool) against `oracle-source.jsonl[.gz]`
  and an optional compiled id list.
- **Deck generator & mana base (`fuzz/fuzzdeck.py`, `fuzz/manabase.py`)**: deterministic pure
  function of `(pool_hash, facts_hash, FUZZ_VERSION, profile, seed, index, deck_size)` using
  `seed.py` and exact integer/`Fraction` weights only (no stdlib `random`, no floats). Picks
  archetype, 1–3 colours (pool depth, fixing, prior usage), curve buckets (freshness, archetype
  weights, legend cap, strict splash rules) and a curve-scaled mana base (fixing lands first, at
  most 2 utility lands, never an off-identity land, basics assigned one at a time by largest
  source deficit); checks every spell's coloured pips against an exact hypergeometric source table
  (>= 80% by turn = mana value + 1; hybrid met by either colour, Phyrexian as zero) with up to 12
  repair swaps, splash demotion and counted rejection; enforces size (60 default, 40 allowed), copy
  limit (basics free), colour identity, creature floor and curve (within 2 per bucket). `--profile
  chaos` ignores colour under a separate corpus name. `corpus` emits canonical `N Name` lists,
  sibling `.ids.tsv` files, `decks.tsv` (sources per colour, land count, screw estimates; no
  names), `corpus.toml` and counts-only `CORPUS.json`; `self-check` pins golden digests over a
  synthetic pool across `PYTHONHASHSEED`.
- **Privacy**: pools, generated deck files and third-party partner names, code or results stay
  outside the repository. Only the sister engine's pool hash (inside a corpus file) and counts-only
  summaries may ever be committed.

- **Export and import (`fuzz/export.py`, `fuzz/summary.py import`, #3695)**: `export.py export --corpus DIR --out OUT`
  writes the decks and `.ids.tsv` files, `seeds.tsv` (`pair<TAB>seed`), `RUN.tsv` (run seed, deck size, pool hash,
  profile), `DIGESTS.tsv` (sha256 per deck file, to prove the other host regenerated them identically) and `FILES.txt`,
  the only paths the outside runner may copy; `export.py check --out OUT` exits 1 for a listed file outside that set.
  The runner and its driver stay outside the repository. `summary.py import --counts C --export OUT --into PRIVATE.json`
  reads the returned counts file (`schema fuzz/counts/1`: games, identical, `excluded_by_reason`, `classes`, `pool_hash`,
  `deck_digests`; any other field, a name included, is refused, as are a pool hash or deck digests that differ from the
  export) and adds it to the private summary.
- **Format `partner-b` (#3697)**: `export.py export ... --format partner-b --start start.jsonl` takes the file that
  `xengine --deal ordered --start-out` wrote for the corpus and adds `decks/pXX/*.order.tsv` (`index<TAB>Oracle id`,
  every card in the order the ordered deal deals it) and `start.jsonl`, refusing a start file whose seeds, decks or
  deal order do not fit the corpus. The order is carried by the start file and the order files, not by the partner's
  match constructor, so the driver deals from them and need not keep decklist order. `canon_map.rs` names no engine and
  reads the start line as a per-seat card order, so it needs no change for the partner's trace. The result import is
  the one above; `summary.py import` reads `format` from `RUN.tsv` and, for `partner-b`, also tags every class
  `edition-check` (private summary key `edition_check`, class to count, and the headline): the partner's rules
  edition differs from ours, so a first difference is edition drift until someone has read the class. A row of
  `known-classes.tsv` whose `corpus` is `fuzz-partnerb-*` is scoped to every corpus of that family (`standing.for_corpus`,
  fnmatch) and to none outside it; such rows stay in the private summary, never committed with third-party content.

```sh
python3 -I tools/xengine/fuzz/pool.py build --facts FACTS.tsv --partner-ids PARTNER.txt \
  --format legacy --profile sister --pin gaussian=SHA --out OUT_POOL
python3 -I tools/xengine/fuzz/pool.py partner-b --evidence EVIDENCE --out PARTNER_B_IDS.txt
python3 -I tools/xengine/fuzz/pool.py diff --facts FACTS.tsv --oracle-source oracle-source.jsonl.gz \
  --pool OUT_POOL --format legacy
python3 -I tools/xengine/fuzz/fuzzdeck.py self-check
python3 -I tools/xengine/fuzz/fuzzdeck.py corpus --facts FACTS.tsv --pool OUT_POOL \
  --pairs 4 --seed 1 --profile mixed --deck-size 60 --out OUT_CORPUS
```

### The card ledger (#5173)

After each block the soak appends to `GX_SOAK_DIR/ledger/ledger.tsv`, after the cursor is saved (a kill loses a block's lines and never doubles them); a batch run does the same into the file `GX_LEDGER` names. Only a game that ended clean counts. `D<TAB>oracle<TAB>abilities<TAB>games` says a card was in a deck of that many games and has that many activated abilities; `U<TAB>oracle<TAB>key<TAB>games` says its key (`land`, `cast`, `a<i>` for activated ability `i` in printed order, mana abilities included) was used in that many. `tools/xengine/fuzz/cardledger.py fold --ledger FILE --pool IDS --out DIR` sorts every pool card into never dealt, dealt and nothing used, partly played or full (a land play or a cast and every activated ability), prints "compiled cards with every ability played in a clean game: X of N", and writes `weights.tsv`, which `fuzzdeck.py corpus --weights` multiplies into the spell weights so the next decks are dealt toward what is unplayed. `E<TAB>oracle<TAB>triggers<TAB>statics` gives its triggered and static counts; key `t<i>` is triggered ability `i` put on the stack (read from the stack at each priority decision) and `s` is the card standing on the battlefield (its statics in force), both needed for `full`; `O<TAB>oracle<TAB>key<TAB>games` counts a key in a priority decision's legal list (offered; `t` and `s` are never listed), and `fold` also writes `unused.tsv` (`oracle key offered used`, each key a dealt card never used) and reports keys offered and never used. `a<i>` past a card's count (an ability the card was granted) is counted apart in the report. The loop: the soak or a batch run writes the ledger, `cardledger.py fold` writes the weights, `fuzzdeck.py corpus --weights` deals the next decks. A seat with `policy = "coverage"` (`gx-policy`, `fixed-commander` that takes a mode, option or "may" other than its default one time in two, seeded) reaches the kicked, modal and optional branches the default rule player never takes. The soak plays four-seat Commander tables of committed lists; a batch run (`GX_LEDGER=FILE play RUNFILE`) is what plays the generated two-seat decks.
