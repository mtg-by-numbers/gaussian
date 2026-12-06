# How a filter is lowered: text to inline record

A card says "target creature an opponent controls with power 3 or less". The engine
tests a 240-byte record (320 B on main now, measured at 1f5d0c29c). This page follows one such phrase through the three steps
between them: the parser's form, the lowering into the IR filter, and the compile into
the record the engine runs. It says what each step decides and where each one refuses.
How the engine uses the record, and the plan for the refused cards, are in
[Filters](16-filters.md); this page does not repeat them.

![One phrase, five stages: the text ends as one clause and one atom, tested as a masked compare and a power check.](img/21-pipeline.svg)

The values in stages 3 and 4 are what main produces, printed by a throwaway test that
lowered the stage 2 JSON with `gx_front::lower::filter::filter` and compiled it with
`gx_compile::filter::compile`. The stage 2 JSON is written by hand in the parser's
shape (the shape the front-end tests use); the parser itself is not run here.

<div class="stats cols3"><a class="stat" href="#4-the-compiled-record"><span class="stat-q">Compiled record</span><span class="stat-v">240 B</span><span class="stat-u">fixed, 1 clause or 4</span><span class="stat-c">size_of, release build, 4a4f0f51b</span></a><a class="stat" href="#4-the-compiled-record"><span class="stat-q">Routine encoding</span><span class="stat-v">12 words</span><span class="stat-u">this example, 48 B; at most 45 words</span><span class="stat-c">read from code, 4a4f0f51b</span></a><a class="stat" href="#5-what-is-refused-and-where"><span class="stat-q">Refused by a filter</span><span class="stat-v">120 cards</span><span class="stat-u">16 at lowering, 104 at compile</span><span class="stat-c">measured at 2c8ba9840, upper bound</span></a></div>

Read from gaussian at commit `4a4f0f51b` (2026-12-04). The card counts come from
[Filters](16-filters.md) and were taken at `2c8ba9840`. Paths are under `crates/`.

## 1. What the parser hands over

The parser's output is JSON: every node is `{"kind": ..., "args": ...}`. The filter for the
running example is an `AllOf` of three nodes: a card type, "controlled by the opponents
of the ability's controller", and a property test (`Power`, `Compare`, `LessOrEqual`,
a `Constant` 3). Nothing here knows what a bit or a seat is; it is the sentence as a tree.

The front-end reads that tree with a small JSON reader and keeps no copy of the text. A
node the lowering has not been taught is a refusal, not a guess (section 5).

## 2. Lowering: names the meaning

`gx-front` walks the tree once, node by node, in `lower/filter.rs` (`filter()`). Each arm
turns a kind into an IR variant:

| Parsed node | IR `Filter` | What lowering decided |
|---|---|---|
| `CardType Creature` | `Type(Creature)` | the name must be a known type, else `CardType::<name>` |
| `ControlledBy (OpponentsOf AbilityController)` | `Controller(Opponent)` | only "you" and "an opponent" are relations; anything else is `shape:relation` |
| `Property Power (Compare LessOrEqual (Constant 3))` | `Compare(Power, Le, Fixed(3))` | a number is `Fixed`, `X`, a count or an expression |
| `AllOf [...]` | `AllOf([...])` | the algebra is kept as written |

Some arms decide more than a rename. A colour-count test ("monocoloured") becomes the
colour atoms the filter has, not a number. "Owned by every player" becomes `Any`, since
every object has an owner (CR 108.3). A zone with a player scope becomes a zone clause
and an owner clause. Several kinds are handed to lane code first
(`lanes::filter`), which may answer before the common arms run.

The IR type, `gx_ir::filter::Filter`, is a full boolean algebra: `AllOf`, `AnyOf`, `Not`
over types, subtypes, colours, controller and owner relations, zone, identity, status,
keywords and `Compare(Prop, Cmp, Value)`. Lowering never counts clauses and never looks
at a byte budget.

## 3. Compile: fits it to the record

`gx-compile` (`filter.rs`) pushes the IR tree to negation normal form and then to
disjunctive form: a list of conjunctions. Each conjunction becomes one clause. A literal
goes one of three ways:

- **Signature bits** (type, supertype, colour, zone, status, keyword) set `mask` and
  `want`. `Type(Creature)` is bit 3 of the types field, so mask 0x8, want 0x8.
- **A context patch** for "you control", "an opponent controls" and the owner forms.
  `Controller(Opponent)` is patch 2 (`CTRL_NE`): at test time the ability's controller
  seat is OR-ed into the mask, and a different seat must be set.
- **A residual atom** for what the signature cannot say: power, toughness, mana value,
  a subtype id, "is the source". `Compare(Power, Le, Fixed(3))` is atom kind 1, compare 3,
  value 3, applied to clause 0.

Then the compiler drops contradictory conjunctions, merges clauses that differ in one bit,
drops subsumed ones, folds the six permanent types into one atom, and reads five colours as "not colourless".
A pure multi-type union ("creature or artifact") is peeled off a target before
compile, into the target's type bitmask (`peel_types`). Subtype names are numbered per
program (`Subtypes`), so the record holds an id, never a name.

![Each stage refuses what it cannot carry, so the engine never meets a filter that does not fit.](img/21-decisions.svg)

## 4. The compiled record

`gx_prog::filter::Filter` has four clause slots, four atom slots, a count of each, a flag
byte and three read-sets that `with_reads` fills so the incremental views know which
changes can alter an answer. It is `Copy` and holds no reference, so a target spec
carries it inline. The size is the same, 240 B, whether it uses one clause or four.

![The record is 240 bytes whatever it holds; this filter fills one of four clauses and one of four atoms.](img/21-record.svg)

To test a candidate, the engine patches each clause's mask from the context, compares the
candidate's 128-bit signature, and if that matches, checks the atoms tagged for that
clause. Any clause that passes passes the filter. The cost and the call sites are in
[Filters](16-filters.md#what-a-check-costs).

## 5. What is refused and where

A refusal is a string naming the first thing a stage could not do. The card is not
compiled, and the census counts the string. The two stages refuse differently.

<details>
<summary>Full table: every refusal and its stage, 6 rows</summary>

| Stage | Refusal | Example (running example, changed) |
|---|---|---|
| Lowering, unknown kind | `ObjectFilter::<kind>` | a counters test: `ObjectFilter::Counters` |
| Lowering, known kind, unknown shape | `shape:<reason>` | a relation other than you or an opponent: `shape:relation` |
| Lowering, unknown name | `CardType::<n>`, `SubType::<tag>` | a land subtype test: `SubType::Land` |
| Compile, unbuilt literal | `engine:...` | a number that is a count or a property: `engine:filter number` |
| Compile, over capacity | `compile:filter clauses`, `atoms`, `patches` | five subtypes in a union: five clauses |
| Compile, X at a spell target | `engine:filter number` | `power <= X` on a spell's target: refused on purpose |

</details>

The last row is the one case that looks like a gap and is a decision. A routine's filter
reads the announced X (`compile_x`), but a spell's target does not yet, because
castability cannot tell whether some payable X leaves a legal target
([Filters](16-filters.md#why-120-cards-are-refused) says why).

Two of the examples above were run, not assumed. `Compare(Power, Le, X)` lowers and then
`compile` answers `engine:filter number`; a counters node answers `ObjectFilter::Counters`
at lowering; a land-subtype node answers `SubType::Land`. The unbuilt `engine:` literals
(counters, damage history, a target player's relation) are named in `literal()`.

Of the 120 cards a filter refuses today, 104 stop at compile and 16 at lowering; the 16
are an Aura's enchant restriction, refused in `lower/mech.rs` as `engine:enchant filter`.
Each count is an upper bound, because a card reports only its first refusal.

## Planned at the pin, since landed

The design in [Filters](16-filters.md) changed two stages: compile folds a subtype list into one atom
and places computed operands, and the record grows. That landed after the pin: FILT-1, a needs word,
combined patches, subtype sets and operand slots (#2168), then FILT-5 to FILT-8 (#2194). The record is
320 B at 1f5d0c29c (`size_of::<Filter>()` in a throwaway test, 48 B a clause, 6 B an atom), not the 240 B
of the pin; the walk-through below is the pin's. The enchant restriction, the 16 lowering refusals,
was not re-checked.

## 6. After the record: scopes and sets

**Static scope.** A static ability's filter is tested in the layer walk, not by the target
check. `chars/scope.rs` runs five cheap tests first (the source only, the attached object,
card types, the controller relation, "other"). A scope that needs more (a subtype, a colour, a
keyword, a negation, counters) also carries a compiled program filter, tested against the entry
the walk holds. With no filtered static in the game the walk never asks the program for a
filter, so a slot pays nothing for it.

**Sets and counts.** An `ObjSet` is what an effect or a number ranges over: one object, a zone
with a filter, the objects of the triggering event, or a union of those. `ObjectSet` lowers in
`lower/filter.rs` (`set`): a `Zone` node becomes `ObjSet::Zone` with the kind and the filter
joined by `AllOf`. A count of objects is `Value::Count` over a set. A union of sets counts as
a sum only when every arm names a different zone, so no object is counted twice; any other
union refuses as `shape:count union`.

Counters now lower too. The bare `ObjectFilter::Counters` refusal above is the node with no
lane for its shape; a named counter with a comparison is lowered by a lane before the common
arms run.

## Coming next

Not covered here: the parser's own filter grammar. The release is read as JSON and its grammar
is not in this repository, so this page starts from the tree it prints. The changes planned
at the pin (subtype pool, computed operands) have landed since (#2168).

<details>
<summary>Full numbers: the running example, field by field</summary>

| Stage | Value at `4a4f0f51b` |
|---|---|
| IR | `AllOf([Type(Creature), Controller(Opponent), Compare(Power, Le, Fixed(3))])` |
| Clause 0 | mask `8`, want `8`, patch `2` |
| Clauses used | `n = 1`; slots 1 to 3 are all zero |
| Atom 0 | kind `1`, cmp `3`, value `3`, clauses `1` |
| Atoms used | `atoms_n = 1` |
| Flags | `0` |
| Read-sets | chars `392`, own facets `0`, context facets `32` |
| Size | 240 B (`size_of_val`, release build) |
| Routine encoding | 1 count word + 9 for the clause + 2 for the atom = 12 words |

The lowering and compile were run with the site set to a spell's target
(`Site::SpellTarget`). Where it lives: `gx-front/src/lower/filter.rs`,
`gx-ir/src/filter.rs`, `gx-compile/src/filter.rs`, `gx-compile/src/layout/parts.rs`
(the target site), `gx-prog/src/filter.rs`.

</details>
