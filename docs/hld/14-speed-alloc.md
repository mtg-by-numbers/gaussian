# Speed and allocation

Speed is counted, not timed: Callgrind instruction counts per transition,
through `tools/bench/run.py` over the `gx-bench` binary; the pins workflow
measures the gated rows once a day on main ([regression gate](#regression-gate)) and
`tools/bench/refresh.py` re-measures the whole suite. dirac, gorge's fast engine, is the
yardstick, re-measured rules-only on the [comparison page](../bench/methods.md#reference-engines)
(open question M8): the figures once quoted here were older runs of
dirac's four-seat random-policy gate bench (no bot search) and of a two-seat
bench ([D18](00-decisions.md)). Allocation is a reviewed act: `gx-state`,
`gx-view` and `gx-core` cannot allocate, and everywhere else an allocation
outside a signed-off `alloc_scope!` fails the test or bench that hits it. Terms: [glossary](../glossary.md).

## Rules designed here

No CR rule. This topic fixes how every rules doc's *cost per transition* and
*allocations* column (README rule 7) is measured and enforced. The store layout it
measures is in [01 store, identity and zones](01-store-identity-zones.md).

## HLD

### Context

![The allocation crates, the signoff file and the bench report](img/14-alloc-context.svg)

### Flow: one batch measurement

![One batch measurement: corpus runs, Callgrind, checking allocator, report](img/14-alloc-batch-flow.svg)

Each bench runs the corpus at two transition counts and each seat count, and
the difference `(Ir_large - Ir_small) / (N_large - N_small)` removes setup cost.
The same corpus runs under the checking allocator; any allocation outside a
signed-off scope fails the batch. Week one only reports; afterwards a batch
fails above the budget set from that week's numbers.

### Decisions

<details>
<summary>Full numbers: decisions, 9 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Unit of speed | instructions per transition (Callgrind `Ir`); `perf stat instructions:u` only where valgrind is missing | wall time | Deterministic on any host and under load; dirac's gate already uses differenced instruction counts ([dirac-gate.sh](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/scripts/dirac-gate.sh#L16)). Callgrind does not need perf counters, so it runs in containers. |
| Setup removal | difference two runs: `(Ir(N_large) - Ir(N_small)) / (N_large - N_small)` | subtract a separate empty run | Cancels process start, program load and corpus parse exactly. |
| When | once a day on main (07:00 UTC, the pins workflow; owner 2026-12-21) | per pull request; per merge | One run a day keeps the cost flat; a failed run freezes merging until the cause is found. |
| Budgets | the committed baseline is the ceiling: the gate's `bench-regress` step fails a row more than its tolerance over it ([Regression gate](#regression-gate)); armed (enforce) since 2026-11-29 | a number now; per-PR pinned ceilings | Operator, 11-28: measure first; 11-29: no regression without the owner's approval. One-sided, so no concurrent pull request edits a number. |
| Cache behaviour | Callgrind cache simulation (D1, LL misses) reported, never gating | hardware counters | Advisory: the simulator's cache is not the host's. |
| Hash maps | none in `gx-core`, `gx-view`, `gx-search`; elsewhere only off the transition path, with a sign-off | `FxHashMap` with a fixed seed | Iteration order must never reach an event; direct indexing by slot, seat or kind is both deterministic and faster. |
| Allocator in binaries | jemalloc (`tikv-jemalloc-sys`, gx-alloc feature `jemalloc`), explicit arenas through `mallctl` | system malloc; mimalloc (phase.rs AI binaries) | Explicit arenas let each pool own its memory and be reset or reported on its own. |
| Allocator in tests and benches | `gx-alloc::check`, a global allocator wrapping the system allocator that fails on an allocation with no open scope; only binaries run over jemalloc (feature `jemalloc`) | count only | An allocation nobody signed off is a defect found at the first test, not in a profile. |
| Pools | four kinds: store slabs, search-node slabs, bump arenas for blob export, rings for log export; the encoder batch is a buffer the batch driver owns | general heap | Each has one owner and one lifetime, so it never frees one object at a time. |

</details>

## LLD

### Data

<details>
<summary>Full numbers: data, 6 rows</summary>

| Sign-off field | Type | Meaning |
|---|---|---|
| `id` | string | scope id, such as `search.fork`; a `const fn` parses the file at compile time and numbers it as a u16 `ScopeId` |
| `crate` | string | the only crate that may open it (planned: not yet checked) |
| `owner` | string | who reviews changes |
| `pool` | pool kind | store slab, node slab, bump arena or ring |
| `max_allocs_per_transition`, `max_bytes_per_transition` | u32 | per-transition limits, report-only in week 1 |
| `reason` | string | why the path allocates |

</details>

| Pool | Unit | Lifetime | Free |
|---|---|---|---|
| store slab | one block of store + `derived`, 4096-aligned | one live fork | pushed back on a free list (u32 indexes); the slab freed at search end |
| node slab | chunks of 4,096 nodes | one search | whole slab at search end |
| bump arena | base, cursor, end | one blob export | `reset()` |
| ring | power-of-two capacity, fixed records | the process; or one game's `Full` journal | consumer advances `tail`; the journal ring wraps over its oldest rows and is freed with the game's log |

Each scope id has one fixed counter cell (allocs and bytes, u64 each), indexed by `ScopeId`; a peak counter is planned.

`alloc/signoffs.toml` is the protected file: one table per scope id with the fields
above. A `const fn` over `include_str!` parses it at compile time into a `const`
list, so `alloc_scope!(id)` with an id not in the file is a compile error, with no
build script, and the counters are a fixed array indexed by
`ScopeId`. CODEOWNERS names a required reviewer for the file; a change to it is a reviewed change.

### Hot-region layout

![Hot-region layout of the store and derived blocks](img/14-alloc-hot-layout.svg)

Hot regions come first in each buffer, in the order exec and derive touch them;
cold regions (LKI, `ce` records, pending, pools, history, mark buffer) follow.
Every size and total is in the byte ledger of
[01](01-store-identity-zones.md#byte-ledger). The store type is `#[repr(C,
align(64))]` with the ledger's padding rows as named fields; the store slab
block that holds a fork is 4096-aligned. The region order is the ledger's
([D8](00-decisions.md)): header, seat records, commander damage, slots, free
bitmap, zone order, zone headers, LKI, then control and the cold pools; each hot
region starts on a 64-byte line.

Rules for hot regions:

- A record that exec reads per op is one cache line or a whole number of lines, and starts on a line; the store is `#[repr(C, align(64))]` and a test pins each hot region's offset and each record's size, as dirac pins its `State` ([kernel_test.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/kernel_test.go#L55)).
- Per-object dirty bits are packed in `derived` (8 bytes per slot, eight slots per line), so derive finds dirty slots by scanning 64 lines, and the store stays exactly the canonical state ([D1](00-decisions.md)).
- Facet generations are packed together, so derive reads them in 4 lines.
- `derived` (`chars`, signatures, indexes) is a separate aligned buffer; signatures for all slots are contiguous (640 x 16 B = 10 KB), so a filter scan is a linear pass.

### Scratch

![Scratch lent to a call, beside the store and derived of one game](img/14-alloc-scratch.svg)

`Scratch` is the one buffer of transient working memory ([D2](00-decisions.md)).
The caller of `step()` and `apply()` owns it, one per thread, allocated once at
thread start in scope `exec.scratch` and lent to every call by `&mut`. It lives
within one transition step: nothing in it survives a decision, so anything that
must wait on a choice (a staged event batch, an SBA action set) lives inline in
its frame in the store. A fork never copies it, because no state in it is
needed to resume; a fresh or shared `Scratch` gives the same result, and only
the cached legal list carries a tag that turns a stale list into a miss.

<details>
<summary>Full numbers: scratch, 9 rows</summary>

| Holds | Owner |
|---|---|
| layer walk copies and started bits | [06](06-layers.md) |
| walk-made entries, walk member sets, can't-have masks | [06](06-layers.md) |
| combat solver nodes and arcs | [10](10-combat.md) |
| ETB projection | [07](07-replacement.md) |
| legal list and tag | [04](04-control-stack.md) |
| loop-check ranks | [04](04-control-stack.md) |
| event payload staging | [03](03-events-journal.md) |
| batch phase 1 staged rows; phase 2 LKI copies and look-back matches | [03](03-events-journal.md), [08](08-triggers.md) |
| Hall-test zeta tables | [05](05-cast-resolve.md) |

</details>

Every size, row by row and in total, is in the byte ledger of
[01](01-store-identity-zones.md#byte-ledger) ([D8](00-decisions.md));
`layout_store.rs` pins them. The regions are summed, not overlaid: pull-based
derive can run while the combat solver reads `chars`, so the walk and the solver
may be live together. A thread sized for eight seats runs four-seat games too.

### Algorithms

**Checking allocator** (tests and benches only), cost about 20 instructions per allocation:

```text
alloc(layout):
    s = thread_local SCOPE_TOP              ; set by alloc_scope! guards, each chaining the previous
    if s == NONE:
        set FAILED; abort if check::set_abort(true)   ; backtraces planned
    counters[s].allocs += 1; counters[s].bytes += layout.size
    return backend(layout, pool_arena)      ; System in tests; jemalloc arena of the pool in binaries
dealloc: forwarded, no check
```

**alloc_scope!(id)**: sets `ScopeId(id)` as the thread's scope and restores the previous one on drop, so scopes nest with no depth limit.
A pool selects its own jemalloc arena; a release mode that only selects the arena is planned.

**Store slab fork**: `slab.take()` pops a free block (or carves one from the slab's
arena when empty, inside scope `search.fork`), then `memcpy` of the store and of `derived` into it.
`slab.give(block)` pushes it back. A search frees its whole slab at the end.

<a id="live-fork"></a>**Live-bytes fork** (`gx_state::fork`). The copy skips the dead bytes this paragraph names: the mark buffer past its head (D6), control-stack bytes at or above both stores' `used` (zero in both, D7), and three regions of `derived` that are not copied: `seat_view` (not built), `cast_cand`, and `mana_potential` past its activation sets. The activation sets are copied, and the `2 x N` key words of the two cached views are set to zero, so a child never reads an entry from an earlier world ([05](05-cast-resolve.md#incremental-behaviour)). A const assert holds that the copied and skipped regions sum to each record's size, and a mark record's pad bytes are zeroed when it is pushed, so no byte a fork leaves behind is ever live. The slot-sized regions are copied only up to the slot high-water marks ([01](01-store-identity-zones.md#slot-high-water-mark)): the store's slots, facts words (8 bytes a slot) and free bitmap up to the larger of both stores' marks, and `derived`'s `chars` entries, slot dirty masks and slot summaries up to the larger of both `derived` marks. Three regions of `derived` are copied up to a count they hold themselves: `ce_entries` up to 32 bytes times the larger of both buffers' entry counts (the `u16` at byte 0 of `ce_orders`; whole when either buffer owes a `ce` rebuild, because a failed refresh can leave half-written rows past the count), `ce_orders` up to its header and its three slot bit sets, and `chars_spill` up to 16 bytes times the larger of both high-water marks. `ce_members`, which nothing writes, is skipped like an unbuilt view. `gx-state` cannot import `gx-view`, so it mirrors those offsets as named consts and `fork_extent` checks them against `gx-view` at every real-card root; the test `fork_cost::a_fork_carries_the_counted_regions` holds that a fork equals a whole copy after a child writes into every counted region. Each buffer keeps every slot-indexed byte past its own mark as `ZERO` left it, so the bytes past both marks already agree and the fork equals a whole copy byte for byte, as the frames past both `used` do. The store's 13 pools of rows are copied the same way, up to the row their own free mask names as in use, and so are the three regions whose dense prefix a count names: the zone order below the zone headers' total, and the two combat tables below the counts in the combat header. Every free path of those regions writes the row back to its record's `ZERO` (a free zone-order entry to `END`, a freed slot's bit set), so a row at or past the mark already holds those bytes in both buffers; two pools whose free rows are not `ZERO` (`counter_spill`'s free cell links its free list, `lki_spill`'s free entries chain) are still copied whole. Nothing fills them at a search root: measured at b3d14b14, the 21 search-sim roots held no row of any pool and 400 of 640 slots, so a four-seat fork copied 103,500 bytes where it copied 130,316 (the links pool has 320 rows since #1786, which puts the whole copy at 131,596 B at 82c406de and leaves the bounded copy at 103,500, as it skips a pool with no row in use). Two tests hold it: one forks midgame stores, with and without an open mark, into buffers that held another game, and checks that the same decisions, marks and rollbacks give equal live store bytes and equal `derived` to a whole copy; the other (`gx-bench`'s `fork_extent`) checks at every root that each row at or past a mark is its free bytes, and that a fork of every real-card root into a buffer that held another game equals a whole copy. `gx_state::fork`'s `copy_store` is that copy for the store alone (no `derived`), for a restore, a snapshot or any other copy of one store into another: it pays the live bytes, not the capacity. The facts words are copied with the slots, not word by word: a skip of the words that are zero was measured and costs more than the block copy it replaces, because the counter charges the test of each word, so a cheaper fork has to bound the copy by something the store records rather than by a test of the words. The pools pay less than their bytes suggest for the same reason a word-by-word skip does: those block copies are constant-size, so the compiler inlines them at about 0.09 Ir a byte, and the 26,816 bytes the marks removed were 2,363 instructions of the `fork` bench (3.2%, `fork@4` 74,557 to 72,194 under Callgrind at b3d14b14). The runtime-sized copies take libc's path at about 1 Ir a byte. `derived`'s `trig_index` (12,220 B), `repl_index` (6,758 B), `sba_cand` and `generations` are copied whole: their rows hold a live bitset and buckets, not a count, so no count bounds them.

<a id="cost-follows-use"></a>**Capacity fixed, cost follows use.** Capacity stays one layout per seat count (S = 160N, [01](01-store-identity-zones.md)): `n4` and `n8`, and `n2` for the two-seat build ([D30](00-decisions.md)), whose own effect the duel rows measure (one two-seat workload on `n4` and on `n2`; report only until three baselines agree within 2%); a measured study (its commit was not recorded, so its figures are not kept here) found a four-seat store with fewer slots faster on transitions and fork benches, and chose a slot high-water mark over a layout per slot count. Every walk that ran to S now runs to the store's or `derived`'s mark ([01](01-store-identity-zones.md#slot-high-water-mark)), so a game pays for the slots it has used, not for S.

| Fork, four seats | Bytes copied with no mark open |
|---|---:|
| whole copy (measured at b3d14b14) | 227,496 |
| live bytes (measured at b3d14b14) | 103,500 |

A pool's rows above its mark are dead in both buffers, so bounding them changes no byte a fork produces (the `fork` and `search_sim_d*_fork` rows' hashes are unchanged).

**Encoder batch**: the batch driver owns one typed buffer, allocated once at its own edge under
scope `encode.batch` and reused for every batch. Each seat view is encoded into rows of that
buffer (the encoder takes a caller buffer and allocates nothing); the next batch overwrites it.
No per-row free.

<a id="full-journal-ring"></a>**`Full` journal ring**: the journal is one ring of N = 32,768 16-byte
rows (512 KiB), allocated once when the log is built (`FullRing::new`, scope `log.ring`)
and freed with it; nothing allocates per transition. The tail is a monotonic u64 and a
row's index is `tail & (N - 1)`; the ring wraps over its oldest rows and never stalls, and
the chain hash folds across wraps. N is a power of two above the most events one undo mark
can hold (45,496 / 16 = 2,843 at four seats, 90,616 / 16 = 5,663 at eight, at 16 B for the
smallest record), and it covers four busy four-seat rounds of 8,192 events each (4 turns x
2,048 events: about 400 priority, decision and frame events and about 16 spells or abilities
of about 100 events); at eight seats it covers two. A mark older than N rows is refused
(`FullLogError::Overwritten`), checked before rollback restores any store byte; export
refuses overwritten rows, and a wrapped log replays only from a checkpoint
(`ReplayError::Overwritten`).

**Log export ring**: exec copies `Full` journal rows from the pages into the ring; the exporter
thread drains it. A full ring blocks the writer (never drops), and the stall is counted.

**Activation sets.** A decision's legal list visits the permanents that have an
activated or mana ability, not every permanent the seat controls.
`gx_view::act_sets` keeps three slot sets per seat and three ability-mask bytes
per slot in the reserved `mana_potential` region, maintained by `sba_cand`'s
dirty-slot refresh and restored with the rest of `derived`; a listing drops by
mask the abilities of the wrong class before `ready` runs. The layout and the
tests are in [05](05-cast-resolve.md#activation-sets).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| bench harness | whole store (through `step`, `apply`) | none outside the run |
| checking allocator | none | none (counters live outside the store) |
| fork | whole store and `derived` | a new copy of both (the fork total in [01](01-store-identity-zones.md#byte-ledger)); never `Scratch` |

### Incremental behaviour

**Repeated reads cost a test.** A decision reads several views several
times (about 6.7 pulls per posed decision). Each pull first tests
`derived`'s fresh mask ([03](03-events-journal.md#incremental-behaviour)):
the whole dependency closure fresh is one word load and a compare, and only a
bumped view pays the stamp sums, the layout check and the refresh. A view
whose refresh failed keeps a rebuild-owed bit in the high byte of that word
(one bit test per refreshed view), so its next pull rebuilds it in full and
never seals a half-written region.

**A refresh costs what changed.** A stale view finds its changed slots through
the dirty summary ([03](03-events-journal.md#incremental-behaviour)): S/64
words walked by trailing zeros, so a one-slot change reads one summary word
and one mask, not S masks. `chars` walks those slots (plus the reach of any
effect whose source changed, 06) and records each slot whose entry actually
changed in the `chars` moves; `sba_cand` re-tests only the slots the summary
or the moves name and rebuilds legend groups only when one of them is
legendary or a group exists ([09](09-sba.md#incremental-behaviour)).

**Nothing to derive, nothing paid.** `ce`, `trig_index` and `repl_index`
refresh quietly ([03](03-events-journal.md#incremental-behaviour)): when no
record, delayed trigger or shield moved and no slot in the dirty summary is or
was one of their sources, they keep their bytes and re-seal, with no scan of S
and no memset. They still rebuild over every slot when a source moves (P1 and
P13 for that case: left). At four seats this cut `search_mark` and `transition`;
the [bench page](../bench/methods.md#bench-results) has the current numbers.

The bench budgets below follow this rule:

![Bench gate mode: report only, budgeted, red](img/14-alloc-gate-mode.svg)

### Cost and allocation

<details>
<summary>Full numbers: cost and allocation, 9 rows</summary>

| Path | Allocation | Scope id | Pool |
|---|---|---|---|
| `step`, `apply`, derive | none: `no_std` without `alloc` | none | none |
| fork for search | one store + derived block per live fork; resume snapshots (`Config::node_cache`): at most 256 forks a search, shared over the held worlds, a full world replacing its least-visited childless snapshot so the pool follows the search's hot paths instead of the first points reached (#3582) | `search.fork` | store slab |
| search tree nodes | one node per expansion, amortised over chunks | `search.node` | node slab |
| `Scratch` | one buffer per thread, at thread start | `exec.scratch` | jemalloc default arena |
| encode a batch | one buffer per batch driver, allocated once | `encode.batch` | driver buffer |
| `Full` journal | none per transition: the 524,288 B ring and the replay record's action (131,072 B), tape (262,144 B) and staged (65,536 B) buffers and its rollback stamps (one 8 B stamp per action, 262,144 B; one 16 B stamp per tape entry, 349,536 B, and per staged entry, 174,768 B) are allocated once with the log | `log.ring` | ring |
| `Full` journal export | none: rows copied into a ring allocated when it was built | none | ring |
| state blob export | one buffer per blob | `blob.export` | bump arena |
| scenario load, program load | at start only | `scenario.load`, `prog.load` | jemalloc default arena |

</details>

Measured per transition: instructions (Ir), D1 and LL misses (advisory), allocations
and bytes per scope. Reference: dirac, re-measured rules-only ([D18](00-decisions.md)).
The undo mark buffer is a store region ([D6](00-decisions.md)), so undo needs no pool.

### The rare-parts word

Some parts of a program only a few cards bring: a dungeon (and the Rooms read from
it), a dungeon begun only by name, a day and night keyword, a state trigger, a Saga, a
Siege, madness, suspend, a trigger on the first time a permanent becomes tapped or gets
counters in a turn. `Program::rare` is one word with a bit of each
(`gx_prog::rare`), made once with the program. `act::commit` reads it once and the
priority loop tests it once; what also needs the store's state is asked behind the
bit, in a cold function. A program that does not keep its word has it read off its
methods (`rare_scan`) on each call, with the state bit always set; a program on a hot
path keeps the word (the real card program) or says `0` (the bench's invented ones).

A new rare rule takes a bit of this word, never a test of its own on the hot path:
each such test cost every step about 0.3% (#4990: #4964, #4987, #4962, one by one).
Measured at b57681d0c with the word: `transition@4` 6,613 to 6,516 instructions and
`transition@8` 5,538 to 5,451 (the values before those rules: 6,524 and 5,469).

### Invariants and verify

- `gx-state`, `gx-prog`, `gx-view` and `gx-core` build with `#![no_std]` for `x86_64-unknown-none`, a target without `std` (gate step `no-std`). No file in their `src/` names `alloc` or `std` (gate step `no-alloc`), since `extern crate alloc` builds on that target and only a scan of every file finds it. The scan exempts one file, `crates/gx-state/src/mutant.rs`, the test-only engine break switch, which names `std` only under `cfg(debug_assertions)` (owner decision D-MUT1); the `no-std` step builds with debug assertions off, so the switch's `std` code is compiled out and the step still proves production core code needs no `std`.
- Panic freedom in core non-test code is a ratchet: clippy's `indexing_slicing`, `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo` and `unimplemented` over the core crates' lib targets. Today's violations are listed by crate, file and item in `tools/static/baseline/ratchet.txt`, and a new item fails the gate. The list only shrinks, toward the promise that `emit` never panics.
- Complexity is a ratchet in the same file: cognitive complexity over 15, functions over 100 lines, more than 7 arguments (thresholds in `clippy.toml`), and source files over 800 lines.
- Dependencies are held by `deny.toml`: Apache-2.0-compatible licences, crates.io only, and an allowlist naming each crate.
- Each hard and ratchet check has a fixture that must fail it (`tools/static/fixtures/`, gate step `static-fixtures`).
- `Vec`, `Box`, `Rc` and `Arc` stay out of the core crates because they are `no_std` without `alloc`. The one workspace `clippy.toml` cannot scope a rule to some crates, and edge crates need `Vec`, so its `disallowed-types` list holds only the hash types (`HashMap`, `HashSet`). `gx-search`'s transition path is open.
- Every test and bench binary installs `gx-alloc::check` as its first line (`install!`), and a test fails when its armed guard drops with `FAILED` set.
- A layout test pins the size and alignment of every hot record.
- Under `verify`, the views are recomputed from nothing; that run is excluded from instruction counts (it is a correctness build).

### Failure modes

<details>
<summary>Full numbers: failure modes, 6 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Unscoped allocation in an edge crate | none | test or bench fails at the armed guard's drop (backtraces planned) |
| Scope over its per-transition maximum | none | report-only in week 1; later fails the batch |
| Store slab exhausted | none | the slab grows by one chunk in scope `search.fork`; counted |
| Export ring full | none | writer blocks; stall counted |
| Instruction count regresses | none | gate step `bench-regress` names the row and the delta; armed, the pull request is red until it recovers the count or the owner approves a new baseline |
| Callgrind run too slow for the test budget | none | corpus split into shards per seat count |

</details>

## Measured

Every measured number, how it is taken and the one command that re-makes it are on the
[Benchmarks pages](../bench/README.md) ([methods and data](../bench/methods.md#how-a-number-is-taken)),
each ending with its commit, tools and a link to [`bench-manifest.json`](spec/bench-manifest.json), which
lists every published number with its source.

## Regression gate

![The regression gate: regress.py, owner approval, baseline refresh](img/14-alloc-regress.svg)

The gate's `bench` group, `bench-regress`, runs once a day on main, in the pins workflow, and not
in the pull request set. It builds `gx-bench` on the measured profile (Cargo.toml: `release` with thin link-time optimisation and 16 codegen units) and counts every gated row under Callgrind
(`Ir` only, no cache simulation), one run per count (counts are exact), dealt over the `bench`
shards; it passes without measuring when the diff touches no path the bench builds
(`tools/bench/paths.py`). A row
more than its tolerance over the baseline fails with the sentence a contributor
needs; a cheaper row passes with no edit, so concurrent pull requests never touch
the file. The baseline is an owner-review path, as are `regress.py`, `run.py`, `gate-rows.json` and `crates/gx-bench/src/`
(so a pull request cannot shrink a gated workload).

| Field in `bench-baseline.json` | Meaning |
|---|---|
| `gate.mode` | `report` prints the table and passes; `enforce` fails the gate |
| `gate.rows` | the gated rows, `bench@seats`; `tools/bench/gate-rows.json` adds rows over this list (move them here with one edit, then delete the file) |
| `gate.tolerance_pct` | default 2.0: counts are exact for one binary and one fixed environment (`run.py` runs it from a fixed-length path with a fixed environment; the environment size alone moved a small row 1.7%); the margin absorbs codegen drift from unrelated edits and the baseline having been taken in another environment |
| `tolerance_pct` on a result row | that row's own tolerance |

<details>
<summary>Full numbers: 16 of the 31 gated rows (the rest are in <code>gate-rows.json</code>)</summary>

| Row | What it holds steady |
|---|---|
| `transition@4` | the pass-only step loop |
| `legal@4` | the legal list at main-phase priority |
| `cast_resolve@4` | cast, pass, resolve |
| `real_game@4` | a real-card game's decision (needs the data release) |
| `search_sim_d8_mark@4` | one search sim at D = 8 (needs the data release) |
| `derive_dirty1@4` | one tap, then a `chars` pull |
| `undo_1@4` | mark, one event, rollback |
| `search_mark@4` | try a move by mark and undo |
| `search_mark@8` | the same at eight seats |
| `trigger_wipe@4` | a board wipe's trigger placement |
| `replace_choice@4` | a replacement choice, suspended and resumed |
| `fork@4` | one fork copy |
| `blob@4` | a blob export and import |
| `transition@8` | the pass-only step loop at eight seats |
| `legal@8` | the legal list at eight seats |
| `derive_dirty1@8` | one tap, then a `chars` pull, at eight seats |

</details>

A row that cannot run (no data release) is reported `not run`; under `CI=true` it
fails like a missing valgrind, and the step prints what the runner needs (the workflow's
`card data` step runs `tools/cards/fetch.sh`, which downloads and checks the pinned release; locally run it once). An owner-approved new baseline is
`python3 tools/bench/regress.py --refresh`, which keeps `decisions_per_turn`, the
`gate` object and each tolerance, and prints the before/after table for the pull
request body.

### Scaling-slope gate

`bench-regress` holds fixed-board counts steady, so a new loop over live slots can slip past it on a path whose board shape stays small. `tools/bench/slope.py` closes that gap for invariant 2 ([00-invariants](00-invariants.md#invariants)) without adding a hot-path counter: for each `(op, axis)` pair in `tools/bench/gate-slopes.json`, it measures the scaling sweep's low and high points (`tools/bench/scale.py`, differenced Callgrind `Ir` at two counts, subtracting `restore` for restoring ops) and compares the two-point slope against the pair's ceiling.

- **One-sided.** A smaller slope passes with no file edit; a pair over its ceiling, missing, or errored fails when `mode` is `enforce` and prints and passes when `mode` is `report` (or under `--report`).
- **Known slopes.** Existing non-zero slopes that still need structural recovery (such as `pass` on `perms` and `yard`) carry a ceiling at today's slope marked `known, recover` so they cannot grow further silently while their recovery issue is open.
- **New scan paths.** A change that adds a path with its own board or slot scan (such as a combat check, optional cost, or state trigger) not exercised by the sweep's existing board adds a matching `(op, axis)` pair and ceiling row in `tools/bench/gate-slopes.json` (and the op or board shape needed to exercise it).
- **Refresh.** `python3 tools/bench/slope.py --refresh` updates baselines from a fresh measurement and refuses when any gated pair exceeds its ceiling unless the owner passes `--force`. Without `valgrind`, `slope.py` prints a skip locally and fails under `CI=true`.

## Commander table set

`cmdr_<table>@4` (`crates/gx-bench/src/cmdr_set.rs`) plays whole four-seat Commander games of pinned deck lists, one
table per mechanic. Report-only: the pins workflow measures the rows on its schedule and no pull request
check runs them (`tools/bench/run.py --only cmdr_mix@4` by hand).

| Rule | Detail |
|---|---|
| what is counted | setup plays each seed once with `hbot` and automatic payment and keeps the answers; a unit plays every seed again with them: engine only, no policy |
| two numbers | instructions per unit over `work_per_unit` is the cost of a decision; `work_per_unit` over the seeds is the length of a game. A longer game is not a slower engine |
| same game or not | each game prints `play=`, a hash of every legal list and answer. Counts compare only between games with equal hashes: one table's cost per decision moves by 30% or more from seed to seed |
| lists | Oracle ids of cards that compile. `cmdr_mix` plays four unedited preconstructed decks; in the other lists some cards are stand-ins for cards that do not compile yet, so the cost is not that of the printed deck. A list never changes in place: a better deck is a new version beside the old one for one baseline |
| where the cost lies | `gx-bench --cmdr-table turns SEEDS LIST...` prints each turn: its decisions, how many had one option, and the board. `turn:T` prints each decision of turn T. Both play with the bot live; `trace::engine`, `trace::bot` and the harness's copy are functions of their own, so a Callgrind run with `--dump-before=*trace::mark*` counts them apart, one file a span |

## How the reference engines do it

dirac's and gorge's instructions per transition, per fork and per search action,
measured at gorge's pinned commit on gaussian's bench workloads, are on the
[comparison page](../bench/methods.md#reference-engines), each row with its workload and whether it is
like for like ([D18](00-decisions.md)).

| Engine | Where | Hot-loop allocation | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`CloneIntoDirty`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1239), [`cloneObjectHeadroom`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1201) | a clone allocates the player slices and the object arena; recycled arenas and headroom reduce it | partial | The headroom exists because regrowing the arena was 11% of all bytes the search allocated (comment at [L1253](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1253)). Go's GC hides each allocation's cost until it shows up as GC time. |
| gorge (dirac) | [`dirac-gate.sh`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/scripts/dirac-gate.sh#L12) | none: the transition bench must stay at 0 allocs per op; escapes are checked | correct | The gate fails on any allocation in the transition and on any dirac local escaping to the heap; instructions are differenced per op. This design adopts all three. |
| Forge | [`Game.copyLastState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L221), [`MagicStack` resolve](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java#L640), [`GameAction.changeZone`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L207) | each resolution builds a new `HashMap` and an LKI `Card` copy of every battlefield and graveyard card, twice; each zone move builds a new `Card` | wrong for a search engine (correct for its purpose) | Allocation is O(board) per resolution by construction. |
| XMage | [`GameState(GameState)`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L142), [`GameStates.save`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameStates.java#L23), [priority loop](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1754) | a state copy deep-copies every collection, effect and watcher; saved per bookmark; `HashMap` for zone-change counters and LKI | partial | `saveState` copies only when bookmarking or saving, so plain play avoids it; its AI simulations copy the whole state per node. LKI is cleared whenever the stack is empty as a player gets priority ([L1752](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1752), [`resetLKI`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3732)); gaussian counts holders instead ([D17](00-decisions.md)). |
| phase.rs | [`ObjectMap`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/object_map.rs#L87), [`dirty_objects`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L11505), [legality dry-run clone](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/costs.rs#L3095), [mimalloc](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ai/src/bin/ai_tune.rs#L5) | persistent `im` collections and `Arc` objects: clone is O(1), the first write to each object after it allocates; dirty tracking is a `HashSet`; cost legality clones the whole state to dry-run a payment | partial | It counts its own state clones (`record_state_clone_for_legality`), a sign the clone in legality checks is known to be hot. Hashing on every object lookup. |

## What we take and what we avoid

- Take dirac's three gates: zero allocations per transition, no escapes, differenced instruction counts. Callgrind replaces `perf stat` so the count does not depend on the host.
- Avoid XMage's LKI reset when the stack empties: a delayed trigger can name a departed object after that; gaussian frees LKI by reference count ([D17](00-decisions.md)).
- Avoid copy-on-write state (phase.rs) and deep copies (Forge, XMage, gorge): two `memcpy`s (the fork total in [01](01-store-identity-zones.md#byte-ledger)) are allocation-free.
- Avoid dry-running legality on a cloned state: legality reads `mana_potential` and `cast_cand` instead (see [05](05-cast-resolve.md)).
- Avoid hash maps on any path an event can follow.

## Scenarios

| Scenario | Proves |
|---|---|
| Transition bench, two and four seats, 1,000 and 5,000 transitions: differenced Ir is stable to within 0.1% across three runs | measurement is deterministic |
| Same bench under the checking allocator: zero allocations in `step` and `apply` | core crates allocate nothing |
| Search bench with 1,000 forks: allocations only in `search.fork` and `search.node` | pools cover search |
| A test that pushes to a `Vec` outside any scope | the checking allocator fails it |
| `alloc_scope!(nope)` with an id not in the sign-off file | compile error |
