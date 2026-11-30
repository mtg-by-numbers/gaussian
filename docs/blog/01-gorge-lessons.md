# Lessons from gorge and dirac

gaussian's predecessor, [gorge](https://github.com/adams-shaun/gorge), is a Go rules
engine with a second engine, dirac, that plays in lockstep with it for speed. Most of
gaussian's lead decisions answer something gorge or dirac did the hard way. Each lesson
below gives the problem, the decision, and the test or gate step that holds it.

Pins: gorge at [`28d54c5`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e),
gaussian at [`2eb1c23`](https://github.com/mtg-by-numbers/gaussian/tree/2eb1c23c251d97400f3e1542a61384c8fe13c918).
Abbreviations: **G** = gorge's [invariants.md](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/agents/invariants.md),
**D** = gaussian's [00-decisions.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md).

## Two engines, one lesson set

```mermaid
flowchart LR
  subgraph gorge_repo[gorge repo]
    GO["gorge<br/>Go, events.Apply"]:::engine
    DI["dirac<br/>pointer-free State"]:::engine
    GO -->|"lockstep oracle"| DI
  end
  FS[("Forge scripts<br/>GPL-3.0")] -->|"fetched, never committed"| GO
  gorge_repo -->|lessons| GX["gaussian<br/>Rust, one store"]
  OG[("Oracle text<br/>oracle-grammar")] --> GX
```

gorge reads Forge card scripts at build time. dirac lowers gorge's compiled cards
into its own tables and must match gorge decision by decision. gaussian keeps
gorge's discipline, drops the second engine, and reads Oracle text instead.

## The lessons table

<!-- main-table -->
| # | Seen in gorge or dirac | gaussian decision | Enforced by |
|---|---|---|---|
| 1 | One mutation door works: only `events.Apply` writes `state.Game` (G2) | `emit` is the only `&mut` to a store facet; ops reach it through `act` ([D4](#d)) | write-sets are a static table; `verify` snapshots every facet outside `WRITES[kind]` and fails on a touch ([03](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/03-events-journal.md)) |
| 2 | Inserting an event kind renumbers ordinals and breaks every log and golden head (G4, G9) | `#[repr(u8)]` kinds, append-only, at most 96 used, 32 reserved ([D5](#d), [D24](#d)) | an ordinal test fails a renumbering, a 97th kind, or a reserved kind with no landing plan |
| 3 | Undo of an illegal cast is a compensating `SpellCastReversed` event every reader must skip ([03 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/03-events-journal.md)) | one rollback mechanism, the undo mark; no compensating events ([D5](#d), [D6](#d)) | `verify` compares a rolled-back store with a fork taken at the mark: byte-identical |
| 4 | gorge's clone allocates per call; arena regrowth was 11% of the bytes search allocated ([14 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/14-speed-alloc.md)) | store and `derived` are pointer-free `Copy` buffers; fork is two `memcpy`s ([D1](#d)) | core crates are `no_std` without `alloc`; gate steps `no-alloc` and `no-std` ([AGENTS.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/AGENTS.md)) |
| 5 | dirac holds a byte bar (`maxStateBytes`) and zero allocations per transition (G13) | every allocation outside core sits in a signed-off `alloc_scope!` | `gx_alloc::install!()` in every test binary fails an unsigned allocation; unknown scope ids fail to compile |
| 6 | dirac ends a game that outgrows a pool as a named stall, never a silent drop ([dirac README](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/README.md)) | **capacity stall**: counted and visible to the gate ([D6](#d), [D9](#d)) | every pool's free mask is in the ledger; overflow returns `CapacityExceeded{...}` |
| 7 | Lockstep parity: every gorge change that moves a supported card must fix dirac or refuse the card (G13) | one engine; other engines are compared at state-blob sync points ([D10](#d), [D22](#d)) | the blob differ names the first differing facet ([12](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/12-state-blob.md)) |
| 8 | Test pairs dealt from a card list go empty or red when one more card lowers; recorded games fix it ([do-not.md](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/agents/do-not.md)) | scenarios: a fixed setup, actions and a random-result tape ([16](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/16-scenarios.md)) | the CR ledger counts only passing scenarios; `dry` never counts |
| 9 | Forge scripts are GPL-3.0; gorge can never commit them (G6) | the front end reads Oracle text through oracle-grammar ([02](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md)) | `deny` gate step: Apache-compatible licences, an explicit crate allowlist; "copy nothing" is doc rule 8 |
| 10 | Coverage ratchets that fail both ways beat one-off fixes (G8) | rule ids have one home each; the ledger derives status from results | `check.py` proves one home per id; static ratchet fails new violations and prints `stale, remove me` |
| 11 | A state size is a number a test can hold; a cache-residency claim is not | a byte budget: the four-seat store within 128 KB, every ledger row with its reason ([D8](#d), [D17](#d)) | the store's size test and the byte ledger in [01](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/01-store-identity-zones.md) |
| 12 | A half-cast spell cannot resume from a saved `state.Game`: the pending decision lives on `Engine` ([04 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/04-control-stack.md)) | frames live in the store ([D7](#d)); an L1 blob resumes at any decision | the frame table; fork and import both carry the control stack |
| 13 | gorge's identity is a stable id plus two stamps, `Incarnation` and `ZoneGen`; readers that pick the wrong one are CR 400.7 bugs ([01 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/01-store-identity-zones.md)) | one 4-byte `ObjRef` = (slot, incarnation); every `ZONE` write bumps it | const test: `ZONE` in a write-set implies `INCARNATION` |
| 14 | Replay re-runs intents from the seed, so a generator change or one more draw breaks it ([03 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/03-events-journal.md)) | random results are `Chance` events; `Tape` replays the result, not the seed | a tape mismatch is a `Divergence`, never a silent redraw |

<a id="d"></a>D-rows link to [00-decisions.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md).

## Mutation: one door, append-only kinds, golden heads

```mermaid
flowchart LR
  subgraph g[gorge]
    GI["intent"] --> GR["rules"] --> GA["events.Apply"] --> GS[("state.Game")]
    GA --> GH[("SHA-256 chain")]
  end
  subgraph x[gaussian]
    XO["op"] --> XA["act"] --> XE["emit"] --> XS[("store")]
    XE --> XH[("gxchain64 chain")]
  end
```

Both engines have one writer and a chain hash over the event log. gorge pins chain
heads of fixed acceptance games (`TestHeads`, G9) and allows a move only with the
first diverging event named in the commit. gaussian keeps the rule and swaps
SHA-256 for a 64-bit fold, because the hash detects divergence and is not a
security measure.

| | gorge | gaussian |
|---|---|---|
| Writer | `events.Apply` | `emit` in `gx-state::event` |
| Kind numbering | append-only Go `Kind` | append-only `#[repr(u8)]`, u128 masks |
| Chain hash | SHA-256 per event | `gxchain64` v1, about 12 integer ops per row |
| Who catches a bypass | after the fact: replay tests, `TestHeads`, `make sim` | at the line: folds are private to `emit`; `verify` shadow-compares facets |

Sources: G2, G4, G9; 03's [Decisions](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/03-events-journal.md#decisions).

## Undo: marks, not compensating events

```mermaid
flowchart TB
  subgraph g["gorge: CR 733"]
    G1["cast begins"] --> G2["events applied"] --> G3{"legal?"}
    G3 -->|no| G4["emit SpellCastReversed"]
    G4 --> G5["every reader skips it"]
  end
  subgraph x["gaussian: CR 733"]
    X1["Cast frame<br/>opens mark"] --> X2["emit saves<br/>prior bytes"] --> X3{"legal?"}
    X3 -->|no| X4["rollback to mark"]
    X3 -->|yes| X5["CastCommitted<br/>closes mark"]
  end
```

A compensating event is a second fact every consumer must understand. A mark is
a byte range restored in place: the cost is the bytes the attempt wrote, and the
log keeps no trace of the attempt. The mark buffer lives in the store, so a fork
mid-cast carries the open mark ([D6](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md)).

## Speed: pointer-free state and a byte budget

```mermaid
xychart-beta
  title "Bytes per game state, four seats"
  x-axis ["dirac State", "gaussian store", "gaussian ceiling"]
  y-axis "bytes" 0 --> 140000
  bar [42576, 108544, 131072]
```

```mermaid
xychart-beta
  title "Bytes per object record"
  x-axis ["gorge Object", "gaussian slot", "gaussian chars entry"]
  y-axis "bytes" 0 --> 1700
  bar [1600, 64, 48]
```

Sources: gorge's 1,600-byte `Object` and dirac's 42,576-byte `State` from
[01's reference table](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/01-store-identity-zones.md#how-the-reference-engines-do-it);
gaussian's slot and `chars` sizes from 01's [byte ledger](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/01-store-identity-zones.md#byte-ledger); the store total from the size test [`layout_store.rs`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/crates/gx-state/tests/layout_store.rs) ([One door](05-one-door.md) explains why it differs from the doc ledger's 63,616 B).
dirac's state covers its supported cards at fixed capacities; gaussian's store
covers every rule's reserved capacity (D23, D24), so the bars are not a race.

| Rule from dirac | gaussian's form | Where |
|---|---|---|
| no pointers in the state | store and `derived` are `Copy`; `ObjRef` is (slot, incarnation) | D1, 01 |
| zero allocations per transition | core crates are `no_std` and never link `alloc` | AGENTS.md, gate `no-alloc` |
| differenced instruction counts | Callgrind `Ir`, `(Ir(N_large) - Ir(N_small)) / (N_large - N_small)` | [14](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/14-speed-alloc.md#decisions) |
| a full pool is a stall | capacity stall, counted | D6, glossary |
| a byte bar in a test | the ledger plus a store size test; ceiling 128 KB at four seats | D8, D17 |

dirac's yardstick of 1,014,846 instructions per four-seat transition was quoted
from an older commit. Re-measured since this article's pin, on workloads shaped
like gaussian's own benches, it is on the [comparison page](../bench/methods.md#reference-engines).

## Coverage: lockstep, scripted starts and censuses

```mermaid
flowchart LR
  subgraph lock["lockstep: dirac follows gorge"]
    C1["gorge change"] --> C2{"dirac still<br/>matches?"}
    C2 -->|no| C3["fix dirac<br/>or refuse card"]
    C2 -->|yes| C4["land"]
  end
  subgraph sync["gaussian: blob sync points"]
    S1["blob k"] --> S2["same intents<br/>both engines"] --> S3["blob k+m"] --> S4["differ:<br/>first facet"]
  end
```

Lockstep found real bugs, and it cost a second implementation of every rule plus
a refusal pipeline that runs on every red batch (G13). gaussian compares engines
only at L0 blob sync points, through an engine-neutral intent schema (D22), so a
divergence at step 4,000 replays from the step-3,999 blob alone
([00-overview](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-overview.md#cross-engine-replication)).

| Practice | gorge or dirac | gaussian |
|---|---|---|
| Test input | random dealt pairs went stale; recorded games replaced them | scenario files: setup, actions, `tape`, checks |
| Status of a rule | coverage rows by hand, then ratchets | `follows` computed from scenario results |
| A card bug | a census of the class, with a ratchet that fails both ways (G8) | one home per rule id; a class lands in one module row |
| Out of scope | an exclusion list with no landing plan ([15 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/15-everything-in.md#how-the-reference-engines-do-it)) | `deferred`, each with a landing plan in reserved capacity (D23) |

## Licensing: why the front end reads Oracle text

```mermaid
flowchart LR
  FS[("Forge scripts<br/>GPL-3.0")] -.->|"cannot ship"| GX["gaussian<br/>Apache-2.0"]
  OT[("Oracle text")] --> OG["oracle-grammar"] --> IR[("gx-ir")] --> GX
```

gorge must fetch Forge's scripts into a gitignored directory and test that none
are tracked (G6). Its typed IR and oracle-grammar reader exist, but nothing that
plays a game imports them
([02 gorge row](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#how-the-reference-engines-do-it)).
gaussian starts where gorge was heading: Oracle text in, its own IR, nothing
copied. [From Oracle text to bytes](02-oracle-text-to-bytes.md) follows that path.

## What gaussian did not take

| gorge habit | Why not | gaussian instead |
|---|---|---|
| a second engine for speed | two implementations, one lockstep tax | one engine built for speed from the first commit |
| pending decision on `Engine` | a saved state cannot resume mid-cast | frames in the store ([Frames, not call stacks](06-frames.md)) |
| filters as strings (inherited from Forge scripts) | read-sets cannot be stated | compiled clauses plus a residual ([What it lowers to](03-what-it-lowers-to.md)) |
| an exclusion list | each exclusion becomes a special case when it lands | reserved capacity, additive landings (D23, D24) |
