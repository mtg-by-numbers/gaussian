# From Oracle text to bytes

A card reaches gaussian's engine through one path. oracle-grammar parses its
Oracle text, `gx-front` lowers each reading into `gx-ir`, `gx-compile` turns the
IR into records and ops, and link packs one game's cards into a `gx-prog` program.
This article walks that path and follows one invented card through every stage.

Status: the path is designed in
[02-ir-program-filters.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md)
(cited below as **02**). The `gx-prog` op table and encoding are built (#211);
the front-end crates exist as stubs, and the front end is planned for wave 6
([Building with agents](08-building-with-agents.md)).

## The pipeline

<figure class="strip"><ol>
<li><b>Oracle text</b><span>the card as printed</span></li>
<li><b>oracle-grammar</b><span>every reading of it</span></li>
<li><b>gx-front</b><span>one gx-ir card</span></li>
<li><b>gx-compile</b><span>a card definition</span></li>
<li class="hi"><b>link</b><span>with keyword templates and the name table: the program</span></li>
</ol><figcaption>Oracle text becomes program bytes in four steps; the grammar or the front end may refuse a card into refusals.tsv instead.</figcaption></figure>

<details>
<summary>Full numbers: the pipeline, 6 rows</summary>

| Stage | Takes | Emits | Runs | Allocation scope |
|---|---|---|---|---|
| oracle-grammar | Oracle text of one card | every distinct reading, or a refusal | once per Oracle update | upstream |
| `gx-front::ogram` | readings in `oracle-ir` form | one `gx-ir` card, or a refusal row | once per Oracle update | `front.parse`, `front.lower` |
| `gx-front::readings` | readings that still differ in `gx-ir` | the reviewed selection, or a refusal | when a card has several readings | `front.lower` |
| `gx-compile` | one `gx-ir` card | a card definition: faces, abilities, filters, routines | once per card | `compile.card` |
| `gx-compile::link` | the cards of every deck and sideboard in one game | one program: cards, templates, tables, name table | once per game | `compile.link` |
| `gx-core`, `gx-view` | the program as a borrowed byte slice | nothing: read-only | every transition | none |

</details>

Source: 02 [Context](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#context)
and [Cost and allocation](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#cost-and-allocation).
Everything left of the program may allocate inside a signed-off scope; nothing
right of it may allocate at all.

## Why our own IR

oracle-grammar already publishes an IR, `oracle-ir`. gaussian lowers it into its
own `gx-ir` rather than reading it directly.

| Question | `oracle-ir` | `gx-ir` |
|---|---|---|
| Serves | printing and round trips back to text | execution |
| Keeps | receipts, spellings, `Named` forms ([`cards.rs`](https://github.com/vishvananda/oracle-grammar/blob/b2bad48c9095c4fd8bf4003fc9b8f884885c946b/crates/oracle-ir/src/ir/cards.rs#L40)) | only what changes the game |
| Schema churn | version 239, with 60 frozen versions since 180 ([`ir.rs`](https://github.com/vishvananda/oracle-grammar/blob/b2bad48c9095c4fd8bf4003fc9b8f884885c946b/crates/oracle-ir/src/ir.rs#L9)) | one version constant; enums are protected paths |
| Who absorbs a schema change | every reader | one module, `gx-front::ogram` |
| One-shot effect kinds | 162 `Operation` variants | lowered to 109 ops ([What it lowers to](03-what-it-lowers-to.md)) |

<figure class="bars">
<div class="bar"><span>gorge APICode</span><span class="t"><i style="--v:0.351"></i><b>84</b></span></div>
<div class="bar"><span>oracle-ir</span><span class="t"><i style="--v:0.678"></i><b>162</b></span></div>
<div class="bar"><span>Forge ApiType</span><span class="t"><i style="--v:0.854"></i><b>204</b></span></div>
<div class="bar"><span>phase.rs Effect</span><span class="t"><i style="--v:1.000"></i><b>239</b></span></div>
<div class="bar hi"><span>gaussian ops</span><span class="t"><i style="--v:0.456"></i><b>109</b></span></div>
<figcaption>gaussian lowers every one-shot effect to 109 ops, a smaller vocabulary than any front end it reads except gorge's.</figcaption></figure>

Counts are enum variants at the pins listed in 02's
[reference section](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#how-the-reference-engines-do-it);
gaussian's bar is the built catalogue, against a target of 120. A smaller
vocabulary is the point: scenarios and `verify` must be able to cover every op.

## Pinned face releases

gaussian reads a pinned **face release**, `faces-oracle-<snapshot>-s<schema>-g<version>`,
plus its frozen JSON schema, and never builds the grammar in its own tree.
Release tags are immutable and carry asset hashes
([`releases.md`](https://github.com/vishvananda/oracle-grammar/blob/b2bad48c9095c4fd8bf4003fc9b8f884885c946b/docs/releases.md)).
`ogram` lowers exactly one schema version; any other fails the build (02, Failure modes).

## Readings and selections

oracle-grammar returns every distinct reading of a card and never ranks them
([SPEC](https://github.com/vishvananda/oracle-grammar/blob/b2bad48c9095c4fd8bf4003fc9b8f884885c946b/SPEC.md#L65)).
gaussian lowers all of them and lets the IR decide which differences matter.

Two readings that differ only in printing collapse to one `gx-ir` card. Readings
that still differ need a reviewed entry in `front/readings.toml`, and the entry
must cite a CR rule or a ruling. There is no "first reading wins".

## Refusals

A card with no acceptable reading is not in the pool. It is a row in
`refusals.tsv` with a kind, never a partial card that plays wrong silently.

| Refusal kind | Raised by | Cause |
|---|---|---|
| lexical, limit, no parse, binding | oracle-grammar ([`Refusal`](https://github.com/vishvananda/oracle-grammar/blob/b2bad48c9095c4fd8bf4003fc9b8f884885c946b/src/engine.rs#L155)) | the text has no parse |
| `unreduced` | `gx-front::ogram` | the IR holds an upstream `Named` form |
| `ambiguous` | `gx-front::readings` | several readings differ in `gx-ir`, no selection entry |
| `no-lowering` | `gx-compile` | an IR construct has no op pattern; the row names the variant |
| `keyword` | `gx-compile::keyword` | a keyword has no contract row |

Source: 02 [Failure modes](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#failure-modes).
Compare phase.rs, which turns unread text into `Effect::Unimplemented` and plays
the rest of the card (02, reference table).

## One invented card, every stage

The card is invented for this article.

> **Fenmoor Lantern-Keeper** {2}{U}, Creature — Spirit, 2/2.
> Flying. Whenever another creature you control dies, you may draw a card.

<details>
<summary>Full numbers: one invented card, every stage, 11 rows</summary>

| Stage | What the card is here |
|---|---|
| Oracle text | the two lines above |
| reading | one reading: a creature face, the keyword flying, one triggered ability |
| `gx-ir` | face (cost {2}{U}, types Creature, subtype Spirit, 2/2); keyword `Flying`; ability `Triggered{ event: dies, subject: filter(another, creature, you control), effect: Optional(Draw 1) }` |
| keyword expansion | flying: signature bit 80 on the face; check `BLOCK_EVASION_FLYING` in `control::combat` (509.1b); no abilities |
| trigger key | `trig_kind` = `ZoneMove`, `trig_qual` = the qualifier row `{Die}` |
| filter | one clause: creature bit set, controller bit `one-hot(ctx.controller)` with patch `CTRL_EQ`; residual `NE r2, r0, ctx.self` then `RETURN r2` |
| read-sets | `chars_reads` {`CHARS_TYPES`, `CHARS_CONTROLLER`}; `self_reads` {`ZONE`}; `ctx_reads` {`SRC_CONTROLLER`, `SRC_SELF`} |
| effect routine | `CHOOSE_MAY r0, ctx.controller`; `JUMP_IF_NOT r0, 3`; `DRAW ctx.controller, #1`; `RET` |
| card definition | 1 face, 1 ability, 1 filter of 1 clause, 2 routines (residual, effect) |
| link | joins the game's program beside the flying template and the name table |
| run time | a creature dies: `act` probes the `{Die}` bucket, tests the filter, emits `TriggerPend` |

</details>

The filter and its read-sets are 02's own worked example for "another creature
you control" ([Algorithms](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#algorithms)).
The routine uses catalogue ops: `CHOOSE_MAY` 0x31, `JUMP_IF_NOT` 0x04, `DRAW` 0x48, `RET` 0x00.

### The card's bytes

<details>
<summary>Full numbers: the card's bytes, 8 rows</summary>

| Record | Size | Count | Bytes |
|---|---:|---:|---:|
| card definition | 16 B | 1 | 16 |
| face | 48 B | 1 | 48 |
| ability record | 24 B | 1 | 24 |
| filter record | 24 B | 1 | 24 |
| clause | 32 B | 1 | 32 |
| routine header | 40 B | 2 | 80 |
| ops | 8 B | 2 + 4 | 48 |
| **total** | | | **272** |

</details>

Record sizes are 02's layouts ([Data](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#data));
the typical card (one face, two abilities, two filters, three routines of 12 ops)
is about 620 B in 02. The total leaves out constant pools and the qualifier row,
which are shared. A four-seat game of four 100-card Commander decks, about 350
distinct cards, links to about 220 KB plus the shared name table.

## What the front end promises the engine

| Promise | Why the engine cares |
|---|---|
| a card is lowered whole or refused | no run-time "unimplemented" branch exists |
| one reading per card | no run-time choice between meanings |
| a pinned schema | the IR in the repo is reproducible from the pin |
| print-back from oracle-grammar | the IR can be checked against the text it came from |
| no text in the program | the engine compares integers, never strings |
