# Filters: how the engine checks them, and the plan to finish them

Almost every card picks things: "target creature an opponent controls", "each other Elf you
control", "a creature card with mana value X or less from your graveyard". This page
explains what the engine does with such a phrase, what a check costs, why 120 cards are
refused today, and the plan that removes the cause instead of the symptoms. The first half
is built and on main. The second half is a design; no lane of it has landed.

<div class="stats"><a class="stat" href="#why-120-cards-are-refused"><span class="stat-q">Cards refused by a filter</span><span class="stat-v">120</span><span class="stat-u">104 at compile, 16 at lowering</span><span class="stat-c">measured at 2c8ba9840</span></a><a class="stat" href="#why-120-cards-are-refused"><span class="stat-q">Refusal messages</span><span class="stat-v">9 into 5</span><span class="stat-u">five missing capabilities behind nine strings</span><span class="stat-c">measured at 2c8ba9840</span></a><a class="stat" href="#the-plan-three-phases"><span class="stat-q">Cards the plan frees</span><span class="stat-v">up to 114</span><span class="stat-u">38, then 56, then 20 (planned)</span><span class="stat-c">upper bound</span></a><a class="stat" href="#what-a-check-costs"><span class="stat-q">One clause test</span><span class="stat-v">~6</span><span class="stat-u">instructions, from the design budget, not a measurement</span><span class="stat-c">docs/hld/02-ir-program-filters.md</span></a></div>

Code links are pinned to gaussian commit
[`c0eb79eeb`](https://github.com/mtg-by-numbers/gaussian/tree/c0eb79eebee30e69beacd32b5636dddff6b931a9).
The card counts were taken at `2c8ba9840`, a few merges earlier; every count is an upper
bound, because the compiler reports a card's first refusal and a card freed here may meet
another one.

## What a filter is

A filter is the engine's answer to "does this object qualify?" It is a value, built once
when the cards are compiled and tested many times while the game runs. It is the same
value whether the question is "may this spell target that creature", "does this static
ability apply to that permanent", or "which cards may this search find".

```mermaid
%%{init: {'theme':'neutral'}}%%
flowchart LR
  T["card text"] --> L["gx-front lowers it<br/>to an IR Filter tree"]
  L --> C["gx-compile: negation normal form,<br/>disjunctive normal form,<br/>clauses and atoms"]
  C --> R[("one inline Copy record<br/>240 B, no references")]
  R --> A["targeting and castability<br/>CR 601.2c, 608.2b"]
  R --> B["scans: search, choose,<br/>for-each, counts"]
  R --> S["static scopes in the layer walk<br/>CR 611.3a, 613"]
  R --> G["trigger subjects<br/>and conditions"]
  R --> K["costs, blocking,<br/>protection"]
```

The IR tree is the card's meaning, a small expression over card types, colours, subtypes,
controller, comparisons and "is the source". The compiler turns it into the record the
engine tests
([`filter.rs:578-643`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-compile/src/filter.rs#L578-L643),
[`gx-ir filter.rs:191`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-ir/src/filter.rs#L191)).

## The compiled record

The record, `gx_prog::filter::Filter`, is `Copy`, holds no reference, and sits inline
wherever it is used: in a target spec, in a static ability's scope, in a cost leg, or
encoded into a routine's constant pool
([`filter.rs:216-233`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter.rs#L216-L233),
[`spell.rs:142`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/spell.rs#L142)).
It has two parts, and both are capped.

- **Up to 4 clauses.** A clause is one masked comparison, `(signature & mask) == want`,
  against a 128-bit signature the engine keeps for every object: card types, supertypes,
  colours, controller, owner, zone, status bits and 48 keyword bits. An optional patch ORs
  the ability controller's seat into the mask, which is how "you control", "an opponent
  controls" and "you own" are written
  ([`filter.rs:85-94`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter.rs#L85-L94)).
  A union ("creature or artifact") is several clauses.
- **Up to 4 atoms.** An atom is what a signature cannot say: power, toughness or mana
  value against a number, "has this subtype", "is the source", "is the attached object",
  counters, damage history, "is attacking a seat". Its right-hand side is a small constant
  or the announced X, and a bitmask says which clauses it applies to
  ([`filter.rs:197-206`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter.rs#L197-L206)).

A third part, the read-sets, is computed once by the compiler so that the incremental
views know which changes can alter an answer.

The test is a short loop. For each clause, patch the mask from the context, compare the
candidate's signature, and if it matches check the atoms tagged for that clause. Any clause
that passes passes the filter
([`filter.rs:604-622`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter.rs#L604-L622)).
The candidate is built from the layered view of the object, so what is tested is the
object as the layers of CR 613 leave it
([`subtype.rs:207`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-view/src/chars/subtype.rs#L207)).
The context holds the ability's controller and source, the attached object, the chosen
type and colour, and the announced X.

### How a phrase compiles

| Text shape | Compiled check today |
|---|---|
| "another creature you control" | 1 clause: creature bit, controller patch; atom "is not the source" |
| "a creature card with mana value X or less" (a search) | 1 clause: creature bit; atom `mana value <= X`, X read from the routine |
| "a [one of five creature types] you control", with other conditions | 5 clauses, one per subtype: refused |
| "a commander you own and control" | two patches in one clause: refused |
| "target creature with power at most the number of [type] you control" | the right-hand side is a count: refused |
| "target creature and another target creature" | the second filter names the first target: refused |

## Where the engine checks one

Each site asks the same question with a different clock and a different cost of being
wrong.

| Site | What it asks | Where |
|---|---|---|
| Targeting (CR 115.1, 601.2c, 608.2b) | may this object be chosen, and is it still legal on resolution | `legal_chars` ([`target.rs:159-250`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/target.rs#L159-L250)) |
| Castability | does each target spec have at least one legal candidate, before payment | `targets_feasible` ([`candidates.rs:218-238`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/control/cast/candidates.rs#L218-L238)) |
| Scans and counts | which objects does a search, a choice or a for-each reach | [`each.rs:137`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/exec/each.rs#L137), [`query.rs:234`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/exec/query.rs#L234), [`choice.rs:213`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/exec/choice.rs#L213) |
| Statics and layers (CR 611.3a, 613) | which objects does a continuous effect apply to, on every walk | [`scope.rs:117-162`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-view/src/chars/scope.rs#L117-L162) |
| Triggers | does the event's subject qualify, and an intervening condition | [`program.rs:204`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/trigger/program.rs#L204), [`cond.rs:112`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/trigger/cond.rs#L112) |
| Costs, blocking, protection | may this object be sacrificed or discarded, may this creature block, does this quality protect | [`costs.rs:107`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/control/cast/costs.rs#L107), [`checks.rs:404`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/control/combat/checks.rs#L404), [`protect.rs:53`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-view/src/chars/protect.rs#L53) |

Counting has a second path. A static power or toughness amount ("+1/+1 for each Elf you
control") does not use a filter at all: it packs types, relation, subtype and zone into one
`u64` that the layer walk counts directly
([`count.rs:1-21`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-compile/src/count.rs#L1-L21),
[`scope.rs:627-649`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-view/src/chars/scope.rs#L627-L649)).

The static site has one extra rule. The walk runs five cheap tests first (source only,
attached object, card types, controller relation, "other") and the program filter only if
those are not enough. An input that changes without a walk, such as tapped or attacking
status, needs a walk trigger so the scope is tested again; the attacking trigger is one
that has landed (#2025).

## What a check costs

No allocation and no panic in the test: the type is `Copy`, and the real-card tests arm
the allocator to prove it
([`filter.rs:19-21`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter.rs#L19-L21)).
The design's budget is one 16-byte load and about 6 instructions per clause
([`02-ir-program-filters.md:1884`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/docs/hld/02-ir-program-filters.md#L1884)).
That is a budget, not a measurement: there is no per-filter bench row. Filters show up in
three gated rows, counted in Callgrind instructions: `legal@8` (castability and target
listing), `derive_dirty1@8` (the static walk) and `real_cmdr_game@4`, a whole four-seat
game ([`gate-rows.json`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/tools/bench/gate-rows.json)).

The record is 240 B inside a 256 B target spec; the candidate is 48 B and the context 20 B,
measured with `size_of`. One cost is known and avoidable: `legal_chars` builds the context
again for every candidate, and asks five `reads_*` helpers, each a loop over the atoms,
what the filter needs
([`target.rs:224-249`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-core/src/target.rs#L224-L249),
[`filter.rs:306-356`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter.rs#L306-L356)).
The plan below removes it first.

## Why 120 cards are refused

The record is fast because it is small, and it is small because its limits are fixed: four
clauses, four atoms, one controller-or-owner patch per clause, and an atom whose right side
is a constant or X. A card whose phrase needs more is refused by name, and the census counts
the names. Nine different strings grew up around those limits. Patching them one at a time
did not converge, because each patch touched the same three places (the record, the
compiler, and the code that fills the context at about 25 call sites) with a different
local fix. Grouped by what the engine lacks, nine strings are five missing capabilities.

```mermaid
%%{init: {'theme':'neutral'}}%%
xychart-beta
  title "Filter refusals at 2c8ba9840: 120 cards, five capabilities"
  x-axis ["Value operands", "Record capacity", "Static scope liveness", "Enchant restriction", "Earlier target"]
  y-axis "cards" 0 --> 55
  bar [50, 23, 19, 16, 12]
```

| Capability | Cards | In card-text terms |
|---|---|---|
| A. Value operands | 50 | "power at most X", "mana value at most the number of Elves you control", "greater than your life total": the right side is computed, not constant |
| B. Record capacity | 23 | "an Elf, Goblin, Wizard, Cleric or Rogue you control": a subtype list takes one clause per subtype; owner and controller together need two patches |
| C. Static scope liveness | 19 | "tapped creatures you control get...", "your commander...", "creatures with power 4 or greater...": the scope's input moves, or lives outside the battlefield |
| D. Enchant restriction | 16 | "Enchant tapped creature", "Enchant creature with mana value 2 or less": the Aura carries only card types and a controller |
| E. Earlier target | 12 | "another target creature": a later target's filter compares against an earlier choice |

Two of these are worth a closer look, because they show why the cheap fix does not work.

**X in a target filter.** Before X is announced the context carries a placeholder, and every
X atom holds against it
([`x.rs:6-8`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-prog/src/filter/x.rs#L6-L8)).
So the castability listing says "castable", the policy announces an X that no target fits,
and the target choice has no option left. The listing was lying. That is why searches
could be fixed (#2034: a search filter reads the announced X) while spell targets stay
refused: the target case needs castability itself to change.

**An Aura's restriction.** The enchant ability today stores card-type bits and one
controller relation
([`keyword.rs:18-23`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-ir/src/keyword.rs#L18-L23)),
and lowering refuses anything else
([`mech.rs:278-281`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-front/src/lower/mech.rs#L278-L281)).
The legality test reads the same two fields
([`attach.rs:132-136`](https://github.com/mtg-by-numbers/gaussian/blob/c0eb79eebee30e69beacd32b5636dddff6b931a9/crates/gx-view/src/sba_cand/attach.rs#L132-L136)).
Fixing it means the Aura's restriction is a whole filter, tested at targeting, when it
enters without being cast, and by the state-based action that unattaches it (CR 303.4a,
303.4f, 704.5m).

<details>
<summary>Full numbers: cards blocked per refusal string at 2c8ba9840</summary>

| Refusal string | Cards | Capability |
|---|---|---|
| `engine:filter number` | 50 | A |
| `engine:enchant filter` (at lowering) | 16 | D |
| `compile:filter clauses` | 15 | B |
| `engine:filter same object` | 12 | E |
| `engine:static filter tapped` | 6 | C |
| `engine:static filter compare` | 5 | C |
| `compile:filter patches` | 5 | B |
| `engine:static filter zone` | 4 | C |
| `engine:static filter commander` | 4 | C |
| `compile:filter atoms` | 3 | B |

The census is `cargo test --release -p gx-compile --test census` over 31,593 Commander-legal
cards; 10,492 lower and 10,201 compile at that commit. Enchanting a player (47 cards) or a
card in a graveyard (2) is not a filter question and is not in this plan.

Filter refusals fell during 12-04, each landing a named class: #2008 cut `same object` from
23 to 12, #2018 took `enchant filter` at compile from 17 to 0, #2025 took
`static filter attacking` from 19 to 0, and #2034 took 3 cards by letting a search filter
read X.
</details>

## The plan: three phases

The design keeps the record inline and `Copy`: target legality runs with no resolution
frame and no program table, and the clause test is the path every listing pays. It widens
the record in four places and changes where the context is built. Everything below is
planned; none of it is on main.

```mermaid
%%{init: {'theme':'neutral'}}%%
flowchart LR
  subgraph P1["Phase 1: 38 cards"]
    F1["FILT-1 record: needs word, patches, subtype sets (23)"]
    F2["FILT-2 statics: tapped, commander, rules-layer compare (15)"]
  end
  subgraph P2["Phase 2: 56 cards"]
    F3["FILT-3 operands and relations in the record (0)"]
    F4["FILT-4 one prepared context per scan (0, perf)"]
    F5["FILT-5 X at targets and costs, castability (16)"]
    F6["FILT-6 computed reads at targets and blocks (17)"]
    F7["FILT-7 routine operands from registers (11)"]
    F8["FILT-8 another target (12)"]
  end
  subgraph P3["Phase 3: 20 cards"]
    F9["FILT-9 enchant restriction (16)"]
    F10["FILT-10 statics beyond the battlefield (4)"]
    F11["FILT-11 layout doc (0)"]
  end
  F1 --> F3 --> F4
  F4 --> F5 & F6 & F7 & F8
  F2 --> F10
  F1 --> F9
  F3 --> F11
```

**Phase 1, 38 cards.** FILT-1 changes the record. A subtype list becomes one atom over a
24-id pool instead of one clause per subtype (the longest list among the refused cards is
18). Patch codes 5 to 8 carry an owner and a controller relation together. A single
`needs` word, computed by the compiler, replaces the five per-call loops. FILT-2 lets a
static's scope read tapped status, the commander mark, and final power or toughness. The
last is safe in a rules-layer part, which applies after every other continuous effect
(CR 613.11), so its scope reads final values and feeds nothing back.

**Phase 2, 56 cards.** FILT-3 gives an atom a right side of "constant plus operand 0 or 1",
where an operand is X, a routine register, a count, a property of the source, a life total,
a greatest value, or an event-group total. Two operands suffice: no card compares two
different computed values. It also adds an atom that names an earlier target. FILT-4 moves
context-building out of the per-candidate loop: a site prepares X, the operand values, the
source, the attached object and the earlier targets once per scan. Then four lanes run in
parallel:

- **FILT-5** lets X appear in a target filter. Castability computes, per target spec, a
  64-bit mask whose bit k means "X = k leaves some candidate legal"; the masks are ANDed
  across specs and with the payable range, a cast is offered only if the result is not
  empty, and the announcement offers only set bits. The listing stops lying (CR 601.2b,
  601.2c, 601.2f).
- **FILT-6** reads computed values at targets and blocks, once per scan: the game as it is
  now, or last known information if the source has left its zone (CR 608.2b, 113.7a).
- **FILT-7** compiles a computed right side in a routine filter into a register, using the
  guard evaluation that exists, and folds the compare into the filter (CR 608.2h).
- **FILT-8** makes "another target" an atom comparing against the earlier choice;
  castability then needs two distinct candidates, found by a short search with early exit.

**Phase 3, 20 cards.** FILT-9 makes the enchant restriction a full filter. It needs one new
IR variant, so it waits on an owner decision (a protected path). FILT-10 lets a static
scope reach graveyard cards and the stack. FILT-11 rewrites the layout doc for the record as
built; the 24-byte program-table form it describes was never implemented.

### What each operand rule changes

The value of an operand never depends on the candidate, so a site computes it once and the
per-candidate test only compares. When that "once" happens is a rules question.

| Site | When it is evaluated | CR |
|---|---|---|
| Target choice | as each target is announced; X is the announced value | 601.2b, 601.2c, 602.2b, 603.3d |
| Recheck on resolution | as the spell or ability starts to resolve | 608.2b, 113.7a |
| Castability | each listing; offer a cast only if some payable X leaves a legal target | 601.2f, 601.2h |
| Costs ("sacrifice a creature with mana value X") | at payment, with the announced X | 601.2b, 601.2h |
| Routine sets and searches | once, when the effect is applied | 608.2h |
| Enchant legality | targeting, entering without being cast, every state-based check | 702.5a, 303.4a, 704.5m |

## What the plan costs

The design's claim is that the hot path stays put: the clause test, the inline record, no
table lookup, no allocation. The record grows from 240 B to about 336 B (a 48 B subtype
pool, 32 B of operands, the needs word), and the context from 20 B to about 44 B on the
stack. The new fields sit after the hot ones, so a filter that uses none of them touches
the same cache lines. The store and the fork grow by nothing, and no event kind is added.

<details>
<summary>Full numbers: instruction risk and recovery, per change</summary>

All of this is planned. The instruction estimates marked inferred have not been measured;
each lane reports its own `legal@8`, `derive_dirty1@8` and `real_cmdr_game@4` delta from the
CI gate.

| Change | Risk | Recovery |
|---|---|---|
| `needs` word replaces five per-call atom loops | negative: about 5 bit tests instead of up to 5 loops of up to 4 atoms (inferred) | is itself the recovery |
| Context prepared once per scan | negative for filters reading the attached object, the source or chosen marks | FILT-4 is a perf lane by design |
| Combined patch codes, operand index in place of the X flag | none: new match arms, the same one flag test | n/a |
| Subtype set atom | up to 4 cells x 24 ids per test, only on filters refused today | none needed |
| Computed operands (count, greatest) | one scan of the slot table per evaluation (inferred, no figure yet), once per scan, only for about 30 cards | a per-decision memo, or the cross-decision listing memo, if a real deck shows it |
| X mask at castability | scans every candidate instead of stopping at the first, for the 16 X-target cards in hand | stop when the mask covers 0..=max X |
| Static scopes reading tapped, commander, final power | a tap or power change walks one slot, only while such a static is live | none needed |
| Enchant read-set widened | the attach chain re-tested on a status or power change, only for a program with an enchant filter | program flag; zero otherwise |
</details>

## What each phase unblocks

| Phase | Built or planned | Refusals it clears | In card-text terms |
|---|---|---|---|
| Today | built | none new; 12-04 landed attacking statics, "you control" enchant, named sets, X in searches | |
| 1 | planned | `filter clauses`, `patches`, static `tapped`, `commander`, `compare`: 38 cards | subtype lists, "you own and control", "tapped creatures you control get" |
| 2 | planned | `filter number`, `same object`: 56 cards | "power at most X", "at most the number of...", "another target" |
| 3 | planned | `enchant filter`, static `zone`: 20 cards | "Enchant tapped creature", statics that reach graveyards and the stack |

Six cards stay out on purpose: five compare with a property of an object paid as a cost and
wait for the paid-object carrier (`compile:paid object`, 22 cards on its own), and one is a
static scope compared with a count, which would need a walk trigger whenever the counted
set changes.

## Open questions

- A static scope that compares power or toughness inside layers 1 to 7 is a dependency
  question (CR 613.8). No refused card needs it, so it stays refused.
- Whether the count and greatest operands cost enough in real decks to need a listing memo
  is decided by the lanes' own measurements.
- The front end refuses about a dozen further filter atoms the compiler never sees; the
  largest by cards where each is the only gap are counters (101), "targets any" (82) and
  name (73). Each needs an IR variant and an owner decision. The record has room: 17 of 256
  atom kinds are used.
- Two owner decisions are open: the appended IR variant for FILT-9, and the layout-doc
  rewrite for FILT-11.
- Several checks are inferred and the lanes must confirm them, each with a scenario: that a
  rules-layer scope sees final power and toughness, that chars entries exist for
  graveyard and stack slots, and that the stack object holds each target as soon as it is
  announced.
