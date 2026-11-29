# Speed and allocation (HLD to LLD)

Speed is counted, not timed: Callgrind instruction counts per transition, through
iai-callgrind, on a fixed corpus of games, once per merge-queue batch. No budget is
fixed for the first week. dirac, gorge's fast engine, is the yardstick once
re-measured: the 1,014,846 instructions per four-seat transition and 67,848 per
two-seat in the spike scope may include bot search, so a rules-only transition is
measured on the same corpus before either number sets a budget
([D18](00-decisions.md)). Allocation
is a reviewed act: `gx-state`, `gx-view` and `gx-core` cannot allocate, and everywhere else an
allocation outside a signed-off `alloc_scope!` fails the test or bench that hits it.
Terms: [glossary](../glossary.md).

## Rules designed here

No CR rule. This topic fixes how every rules doc's *cost per transition* and
*allocations* column (README rule 7) is measured and enforced. The store layout it
measures is in [01 store, identity and zones](01-store-identity-zones.md).

## HLD

### Context

```mermaid
flowchart LR
  subgraph core[no_std, no alloc]
    gst[gx-state]
    gc[gx-core]
    gv[gx-view]
  end
  subgraph edge[edge crates]
    gs[gx-search]
    ge[gx-encode]
    gl[gx-log]
    gsv[gx-server]
  end
  subgraph ga[gx-alloc]
    chk[check<br/>checking global allocator<br/>alloc_scope! guard]
    pool[pool<br/>store slabs, node slabs,<br/>bump arenas, rings]
    je[(jemalloc<br/>explicit arenas)]
  end
  so[[alloc/signoffs.toml<br/>protected]]
  gb[gx-bench<br/>iai-callgrind]
  mq{{merge-queue batch}}
  gs & ge & gl & gsv --> pool --> je
  chk --> je
  so --> chk
  gb --> gc & gv & gs
  mq --> gb --> rep[(per-batch report:<br/>instructions per transition,<br/>allocations per scope)]
```

### Flow: one batch measurement

```mermaid
flowchart LR
  MQ["merge-queue batch"] --> RUN["corpus runs<br/>N_small, N_large"]
  RUN --> CG[("Callgrind<br/>instructions, misses")]
  RUN --> AL[("checking allocator<br/>bytes per scope")]
  CG --> D["difference:<br/>per transition"]
  AL --> SC{"unscoped<br/>allocation?"}
  SC -->|yes| FAIL[["batch fails"]]
  D --> CMP["head vs merge base<br/>vs reference"]
  SC -->|no| CMP
  CMP --> REP[("report")]
```

Each bench runs the corpus at two transition counts and each seat count, and
the difference `(Ir_large - Ir_small) / (N_large - N_small)` removes setup cost.
The same corpus runs under the checking allocator; any allocation outside a
signed-off scope fails the batch. Week one only reports; afterwards a batch
fails above the budget set from that week's numbers.

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Unit of speed | instructions per transition (Callgrind `Ir`) | wall time; `perf stat instructions:u` | Deterministic on any host and under load; dirac's gate already uses differenced instruction counts ([dirac-gate.sh](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/scripts/dirac-gate.sh#L16)). Callgrind does not need perf counters, so it runs in containers. |
| Setup removal | difference two runs: `(Ir(N_large) - Ir(N_small)) / (N_large - N_small)` | subtract a separate empty run | Cancels process start, program load and corpus parse exactly. |
| When | once per merge-queue batch, head against merge base | per PR | Per-batch keeps cost flat as concurrency grows (operator, 11-27); a red batch bisects. |
| Budgets | none for week 1; then per-bench ceilings set from week-1 numbers | a number now | Operator, 11-28: measure first. |
| Cache behaviour | Callgrind cache simulation (D1, LL misses) reported, never gating | hardware counters | Advisory: the simulator's cache is not the host's. |
| Hash maps | none in `gx-core`, `gx-view`, `gx-search`; elsewhere only off the transition path, with a sign-off | `FxHashMap` with a fixed seed | Iteration order must never reach an event; direct indexing by slot, seat or kind is both deterministic and faster. |
| Allocator in binaries | jemalloc (`tikv-jemallocator`), explicit arenas through `mallctl` | system malloc; mimalloc (phase.rs AI binaries) | Explicit arenas let each pool own its memory and be reset or reported on its own. |
| Allocator in tests and benches | `gx-alloc::check`, a global allocator wrapping jemalloc that fails on an allocation with no open scope | count only | An allocation nobody signed off is a defect found at the first test, not in a profile. |
| Pools | four kinds: store slabs, search-node slabs, bump arena per encoder batch, rings for log export | general heap | Each has one owner and one lifetime, so it never frees one object at a time. |

## LLD

### Data

| Sign-off field | Type | Meaning |
|---|---|---|
| `id` | string | scope id, such as `search.fork`; a build script numbers it as a u16 `ScopeId` |
| `crate` | string | the only crate that may open it |
| `owner` | string | who reviews changes |
| `pool` | pool kind | store slab, node slab, bump arena or ring |
| `max_allocs_per_transition`, `max_bytes_per_transition` | u32 | per-transition limits, report-only in week 1 |
| `reason` | string | why the path allocates |

| Pool | Unit | Lifetime | Free |
|---|---|---|---|
| store slab | one block of store + `derived`, 4096-aligned | one live fork | pushed back on a free list (u32 indexes); the slab freed at search end |
| node slab | chunks of 4,096 nodes | one search | whole slab at search end |
| bump arena | base, cursor, end | one encoder batch | `reset()` |
| ring | power-of-two capacity, fixed records | the process | consumer advances `tail` |

Each scope id has one fixed counter cell (allocs, bytes, peak, u64 each), indexed by `ScopeId`.

`alloc/signoffs.toml` is the protected file: one table per scope id with the fields
above. A build script turns it into a `const` list, so `alloc_scope!(id)` with an id
not in the file is a compile error, and the counters are a fixed array indexed by
`ScopeId`. CODEOWNERS gives the file to the operator; a change to it is a reviewed change.

### Hot-region layout

```mermaid
flowchart TB
  subgraph store["store, 4096-aligned"]
    h["header: line 0"] --> se["seat records"] --> sl["slots: line each"] --> o["order, zone headers"] --> c["control stack"] --> r["cold pools"]
  end
  subgraph derived["derived, 4096-aligned"]
    g["generations"] --> d["dirty bits"] --> sg["chars, signatures"] --> ix["ce, indexes"]
  end
```

Hot regions come first in each buffer, in the order exec and derive touch them;
cold regions (LKI, `ce` records, pending, pools, history, mark buffer) follow.
Every size is in the byte ledger of [01](01-store-identity-zones.md#byte-ledger)
(store 63,452 B, `derived` 77,802 B at four seats).

Rules for hot regions:

- A record that exec reads per op is one cache line or a whole number of lines; `#[repr(C, align(64))]`, size pinned by a test, as dirac pins its `State` ([kernel_test.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/kernel_test.go#L55)).
- Per-object dirty bits are packed in `derived` (8 bytes per slot, eight slots per line), so derive finds dirty slots by scanning 64 lines, and the store stays exactly the canonical state ([D1](00-decisions.md)).
- Facet generations are packed together, so derive reads them in 4 lines.
- `derived` (`chars`, signatures, indexes) is a separate aligned buffer; signatures for all slots are contiguous (512 x 16 B = 8 KB), so a filter scan is a linear pass.

### Scratch

```mermaid
flowchart LR
  subgraph thread["caller thread"]
    SC[("Scratch")]
  end
  subgraph game["one game"]
    ST[("store")]
    DV[("derived")]
  end
  SC -->|"lent per call"| CALL["step or apply"]
  CALL --> ST & DV
  FK["fork"] -->|copies| ST & DV
```

`Scratch` is the one buffer of transient working memory ([D2](00-decisions.md)).
The caller of `step()` and `apply()` owns it, one per thread, allocated once at
thread start in scope `exec.scratch` and lent to every call by `&mut`. It lives
within one transition step: nothing in it survives a decision, so anything that
must wait on a choice (a staged event batch, an SBA action set) lives inline in
its frame in the store. A fork never copies it, because no state in it is
needed to resume; a fresh or shared `Scratch` gives the same result, and only
the cached legal list carries a tag that turns a stale list into a miss.

| Holds | Owner | 4 seats | 8 seats |
|---|---|---:|---:|
| layer walk copies and started bits | [06](06-layers.md) | 24,608 | 49,216 |
| walk-made entries, walk member sets, can't-have masks | [06](06-layers.md) | 14,336 | 26,624 |
| combat solver nodes and arcs | [10](10-combat.md) | 55,296 | 110,592 |
| ETB projection | [07](07-replacement.md) | 768 | 1,536 |
| legal list and tag | [04](04-control-stack.md) | 4,112 | 4,112 |
| loop-check ranks | [04](04-control-stack.md) | 2,560 | 5,120 |
| event payload staging | [03](03-events-journal.md) | 1,024 | 2,048 |
| batch phase 1 staged rows; phase 2 LKI copies and look-back matches | [03](03-events-journal.md), [08](08-triggers.md) | 7,680 | 15,360 |
| Hall-test zeta tables | [05](05-cast-resolve.md) | 640 | 640 |
| **total** | | **111,024** | **215,248** |

Sizes come from the byte ledger in [01](01-store-identity-zones.md#byte-ledger).
The regions are summed, not overlaid: pull-based derive can run while the
combat solver reads `chars`, so the walk and the solver may be live together.
A thread sized for eight seats runs four-seat games too.

### Algorithms

**Checking allocator** (tests and benches only), cost about 20 instructions per allocation:

```text
alloc(layout):
    s = thread_local SCOPE_TOP              ; set by alloc_scope! guards, a fixed stack of 16
    if s == NONE:
        record backtrace; set FAILED; abort if GX_ALLOC_ABORT
    counters[s].allocs += 1; counters[s].bytes += layout.size
    return jemalloc(layout, arena_of(s))
dealloc: forwarded, no check
```

**alloc_scope!(id)**: pushes `ScopeId(id)` on the thread-local scope stack, pops on drop.
In release binaries it only selects the arena; the check is a `cfg(feature = "alloc-check")`.

**Store slab fork**: `slab.take()` pops a free block (or carves one from the slab's
arena when empty, inside scope `search.fork`), then `memcpy` of the store and of `derived` into it.
`slab.give(block)` pushes it back. A search frees its whole slab at the end.

**Encoder batch**: `arena.reset()`; encode each seat view into rows bumped from the arena;
hand the batch out; the next batch resets. No per-row free.

**Log export ring**: exec writes fixed `Full` journal records into the ring; the exporter
thread drains it. A full ring blocks the writer (never drops), and the stall is counted.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| bench harness | whole store (through `step`, `apply`) | none outside the run |
| checking allocator | none | none (counters live outside the store) |
| fork | whole store and `derived` | a new copy of both (141,254 B at four seats, [01](01-store-identity-zones.md#byte-ledger)); never `Scratch` |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Week1: first batch with gx-bench
  Week1 --> Week1: report only, every batch
  Week1 --> Budgeted: operator sets per-bench ceilings from week 1
  Budgeted --> Budgeted: batch within ceiling
  Budgeted --> Red: batch above ceiling
  Red --> Budgeted: culprit ejected, or ceiling raised with sign-off
```

### Cost and allocation

| Path | Allocation | Scope id | Pool |
|---|---|---|---|
| `step`, `apply`, derive | none: `no_std` without `alloc` | none | none |
| fork for search | one store + derived block per live fork | `search.fork` | store slab |
| search tree nodes | one node per expansion, amortised over chunks | `search.node` | node slab |
| `Scratch` | one buffer per thread, at thread start | `exec.scratch` | jemalloc default arena |
| encode a batch | rows for the batch | `encode.batch` | bump arena |
| `Full` journal export | records copied into the ring | `log.ring` | ring |
| state blob export | one buffer per blob | `blob.export` | bump arena |
| scenario load, program load | at start only | `scenario.load`, `prog.load` | jemalloc default arena |

Measured per transition: instructions (Ir), D1 and LL misses (advisory), allocations
and bytes per scope. Reference: dirac, re-measured rules-only ([D18](00-decisions.md)).
The undo mark buffer is a store region ([D6](00-decisions.md)), so undo needs no pool.

### Invariants and verify

- `gx-state`, `gx-view` and `gx-core` build with `#![no_std]` and no `extern crate alloc`; Bazel fails a dependency on `alloc` or `std`.
- A clippy `disallowed-types` list (`HashMap`, `HashSet`, `BTreeMap` with heap nodes, `Vec`, `Box`, `Rc`, `Arc`) applies to the core crates and to `gx-search`'s transition path.
- Every test and bench binary installs `gx-alloc::check` and fails at exit if `FAILED` is set.
- A layout test pins the size and alignment of every hot record.
- Under `verify`, the views are recomputed from nothing; that run is excluded from instruction counts (it is a correctness build).

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Unscoped allocation in an edge crate | none | test or bench fails with the backtrace of the allocation |
| Scope over its per-transition maximum | none | report-only in week 1; later fails the batch |
| Store slab exhausted | none | the slab grows by one chunk in scope `search.fork`; counted |
| Export ring full | none | writer blocks; stall counted |
| Instruction count regresses in a batch | none | report names the bench and the delta; after week 1, batch red, culprit ejected |
| Callgrind run too slow for the 1-minute test budget | none | corpus split into shards per seat count |

## How the reference engines do it

```mermaid
xychart-beta
  title "dirac instructions per transition (the reference point)"
  x-axis ["two seats", "four seats"]
  y-axis "instructions" 0 --> 1100000
  bar [67848, 1014846]
```

A four-seat transition costs 15 times a two-seat one in these figures from the
spike scope; no gorge test pins them. Part may be bot search over more seats'
choices rather than rules work, so neither is a yardstick until a rules-only
transition is re-measured with Callgrind on gaussian's corpus ([D18](00-decisions.md)).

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
- Avoid copy-on-write state (phase.rs) and deep copies (Forge, XMage, gorge): two `memcpy`s of 134 KB in all ([01](01-store-identity-zones.md#byte-ledger)) are allocation-free.
- Avoid dry-running legality on a cloned state: legality reads `mana_potential` and `cast_cand` instead (see [05](05-cast-resolve.md)).
- Avoid hash maps on any path an event can follow.

## Scenarios

| Scenario | Proves |
|---|---|
| Transition bench, two and four seats, 10k and 50k transitions: differenced Ir is stable to within 0.1% across three runs | measurement is deterministic |
| Same bench under the checking allocator: zero allocations in `step` and `apply` | core crates allocate nothing |
| Search bench with 1,000 forks: allocations only in `search.fork` and `search.node` | pools cover search |
| A test that pushes to a `Vec` outside any scope | the checking allocator fails it |
| `alloc_scope!(nope)` with an id not in the sign-off file | compile error |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Speed measurement | epic | area/bench | each merge-queue batch posts instructions per transition at two and four seats |
| iai-callgrind transition benches with differencing | story | area/bench | stable to 0.1% across three runs |
| per-batch report against merge base and the dirac reference | story | area/bench | report attached to every batch |
| layout tests for hot records | story | area/store | size and alignment pinned |
| gx-alloc | epic | area/alloc | every test binary runs under the checking allocator |
| checking allocator, `alloc_scope!`, generated sign-off list | story | area/alloc | unscoped allocation fails; unknown id fails to compile |
| jemalloc arenas through `mallctl` | story | area/alloc | each pool reports its arena's bytes |
| store slab, node slab, bump arena, ring | story | area/alloc | search and encode benches allocate only in their scopes |
| disallowed-types lint for core crates | story | area/alloc | a `HashMap` in `gx-core` fails lint |

## Open questions

1. Does the 1-minute test budget hold for Callgrind runs (about 50 times slower than native)? A 50k-transition four-seat run at dirac's count is 5e10 instructions, too slow under Callgrind; the corpus may need 2k and 10k transitions instead.
2. Which corpus does the rules-only dirac re-measurement ([D18](00-decisions.md)) use: gaussian's four-seat corpus, limited to cards dirac supports?
3. Does `gx-search` keep its own no-hash-map rule for transposition tables, or are those a signed-off exception keyed by a store hash?

## Glossary additions

- **sign-off file**: `alloc/signoffs.toml`, the protected list of allocation scope ids with owner, pool and per-transition limits.
- **scope id**: an entry of the sign-off file; `alloc_scope!(id)` opens it for the current thread.
- **pool**: one of store slab, node slab, bump arena, ring; memory owned by one user with one lifetime.
- **Scratch**: the per-thread transient working memory of `step()` and `apply()`, owned by the caller, never forked, empty at every decision ([D2](00-decisions.md)).
- **differenced count**: instructions per transition computed from two run lengths so setup cancels.

## Module map additions

None beyond the existing `gx-alloc` (`check`, `pool`) and `gx-bench` rows.
