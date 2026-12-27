# Glossary

One word per concept ([D13](hld/00-decisions.md)). Every doc uses these terms
and no synonyms. A doc that needs a new term adds a row here.

CR terms keep their CR meaning; where gaussian needs a narrower word, the table
says which. Each term is defined once, in the section of the doc that owns it.

```mermaid
flowchart LR
  subgraph build[Build time]
    OT[Oracle text] --> FE[front end] --> IR[IR] --> CO[compile] --> PR[(program)]
  end
  subgraph run[Run time, per game]
    PR --> EX[exec]
    EX -->|"act(event)"| ACT[act]
    ACT -->|emit| ST[(store)]
    ACT -->|emit| DV[(derived)]
    DV -->|"read, derive if dirty"| EX
    EX -->|decision| SEAT[seat]
    SEAT -->|action| EX
  end
  ST --> BL[state blob]
  DV --> SV[seat view] --> ENC[encoder]
```

## Build time

<details>
<summary>Build-time terms: 44 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **Oracle text** | A card's current official rules wording. Input to the front end only; never stored in the program. | printed text | [02](hld/02-ir-program-filters.md) |
| **front end** | The one translator from Oracle text to IR: oracle-grammar or our fork of it (`gx-front::ogram`). | a second front end (there is none) | [02](hld/02-ir-program-filters.md) |
| **reading** | One distinct meaning oracle-grammar returns for a card's text. | | [02](hld/02-ir-program-filters.md) |
| **selection** | A reviewed entry that picks one reading when several remain (`gx-front::readings`). | | [02](hld/02-ir-program-filters.md) |
| **refusal** | The answer that a card has no acceptable reading; the card is not in the pool. | | [02](hld/02-ir-program-filters.md) |
| **face release** | A pinned, immutable oracle-grammar data release (faces, outcomes, manifest). | | [02](hld/02-ir-program-filters.md) |
| **release diff** | What changes between two face releases, by card: lowered before and refused now (lost), lowers now and did not (gained), or a changed reading that lowers both times (changed), the case no census count shows (`tools/cards/origin.py` with `--prev-release`, #6188). | the census | [measurements](agents/skills/measurements/SKILL.md) |
| **IR** | The source-neutral, typed, closed description of what a card's rules text means. Published in the repo. | the program | [02](hld/02-ir-program-filters.md) |
| **compile** | Lowering IR to the program: filters to clauses, effects to routines, keywords expanded to abilities. | parse | [02](hld/02-ir-program-filters.md) |
| **link** | The build step that selects one game's card definitions, templates and tables into one program (`gx-compile::link`). The only meaning of "link". | a CR 607 linked ability; a zone segment | [02](hld/02-ir-program-filters.md) |
| **program** | The immutable, shared result of compile and link for one game. Never mutated; every fork shares it. | the store | [02](hld/02-ir-program-filters.md) |
| **card definition** | A card's entry in the program: face table, abilities as routine ids, keyword set. | an object; `CardDef` | [02](hld/02-ir-program-filters.md) |
| **token definition** | A program entry like a card definition, built from a token-creating effect or the predefined-token table (CR 111.10). | | [109](rules/109-111-objects-permanents-tokens.md) |
| **emblem definition** | A program entry holding only an emblem's abilities. | | [114](rules/114-emblems.md) |
| **face table** | A card definition's rows of characteristics, one per face or alternative frame. | | [11](hld/11-copy-faces.md) |
| **face-down profile** | A program row giving the characteristics of a face-down object (CR 708.2). | | [11](hld/11-copy-faces.md) |
| **keyword template** | A keyword's compiled abilities with parameter slots, shared by every card that has or grants it. | | [02](hld/02-ir-program-filters.md) |
| **name table** | Every Oracle card name of one pinned card-data release, sorted and deduplicated; a name's 32-bit id is its sorted index, so every program linked from that release shares the table and its ids (CR 201.4). | | [02](hld/02-ir-program-filters.md) |
| **alias class** | A group of interchangeable names that compare equal (CR 201.3). | | [200](rules/200-213-parts-of-a-card.md) |
| **type table** | The program table with one row per card type: timing, resolve destination, intrinsic abilities, checks. | | [300](rules/300-310-card-types.md) |
| **intrinsic ability** | An ability the CR gives a card type or subtype (CR 305.6, 306.5b, 310.4b), compiled into every face of that type. | | [300](rules/300-310-card-types.md) |
| **inherent triggered ability** | A sourceless triggered ability the rules attach to a designation or counter (monarch, initiative, rad), stored once in the program. | | [724](rules/724-730-control-designations-subgames.md) |
| **format table** | The `gx-prog::format` rows, one per format (Commander, Brawl, Legacy, Vintage, Pauper, Modern, Pioneer, Standard): deck size, copies, sideboard, starting life, hand, commander rules, commander damage threshold, mulligan and draw rules, seat range. Free-for-All and two-player are columns, not rows. | a row per seat count | [15](hld/15-everything-in.md) |
| **deck facts** | The per-card record deck checks read (`gx-prog::card::DeckFacts`, one per card definition at the same `CardId`): name id, colour identity, mana produced, basic land types, legality word, kinds, pairing kind. | the card definition | [15](hld/15-everything-in.md) |
| **zone mask** | An ability's set of zones it functions in (CR 113.6), including a keyword's or cast permission's zone. | zone gate | [113](rules/113-abilities.md) |
| **pairing kind** | The partner variant a card definition carries (partner, partner with, background, doctor's companion), compared by the deck check. | | [702-b](rules/702-b-multiplayer.md) |
| **engine link id** | A links-pool id the engine mints for its own mark, in a registered range: `0x7F00..=0x7FFF` for a mark that lasts as long as the object it names, `0x7E00..=0x7EFF` for a per-turn mark freed when any turn begins, `0x8000 \| routine` for a once-each-turn key, `0xFFFF` for a permanent's loyalty abilities; CR 607 card links stay `0x0000..=0x00FF`. `gx-core::marks` is the only place one is written (D-ARCH1). | link id, engine routine id | [05](hld/05-cast-resolve.md#linked-ability-record) |
| **linked-ability id** | A compile-time number naming one pair of linked abilities in a card definition (CR 607). | link id | [05](hld/05-cast-resolve.md) |
| **run word** | A target word whose count is the announced X, stored as one place whose picks are a counted run of the stack object's targets past the eight places, and read into a set register by `RUN_WORD` (`Program::run_word`; CR 601.2c, 107.3). | a target place | [05](hld/05-cast-resolve.md#x-bounded-target-word-past-eight-places-design-owner-decision-2026-12-18-6080) |
| **target slot** | One target requirement of an ability: filter, count range, uniqueness group. | | [115](rules/115-targets.md) |
| **text slot** | A word in a routine or filter that a text-changing effect may replace. | | [06](hld/06-layers.md) |

| **opcode** | An op's first byte, naming its row in the op table. Frozen and append-only. | | [02](hld/02-ir-program-filters.md) |
| **operand slot** | What one of an op's three operands may hold (`dst`, `val`, `obj`, `pc`, a table id); the op table fixes it per opcode. | | [02](hld/02-ir-program-filters.md) |
| **operand mode** | The 2 bits per operand saying where its value comes from: register, immediate, constant or context slot. | | [02](hld/02-ir-program-filters.md) |
| **context slot** | One of 8 values a routine reads from its context, not its registers (`ctx.self`, `ctx.controller`, `ctx.x`, ...). | | [02](hld/02-ir-program-filters.md) |
| **op page** | **Planned** ([D27](hld/00-decisions.md)): bits 14 to 15 of an op's first two bytes, the high 2 bits of its 10-bit opcode; page 0 is today's table, the deferred blocks move to page 3. | op group, escape op | [02](hld/02-ir-program-filters.md) |
| **op group** | A range of opcodes for one kind of op (control, register, query, choice, zone, status, amount, effect, turn). Not a family ([D13](hld/00-decisions.md)). | | [02](hld/02-ir-program-filters.md) |
| **op table** | `gx-prog::op`'s const table of every op's name, operand slots, read facets and emitted kinds. | | [02](hld/02-ir-program-filters.md) |
| **set register** | One of up to 6 routine registers of S/8 bytes in the `Resolve` frame's set tail, typed at compile time as an object set (one bit per slot) or a tally; written `s0` to `s5`. | | [02](hld/02-ir-program-filters.md) |
| **set tail** | The part of a `Resolve` frame after its 8 registers: k, the collect register, the collect batch id, then k set registers. | | [02](hld/02-ir-program-filters.md) |
| **set-valued receipt** | An IR receipt naming several objects built during one resolution ("the cards exiled this way"). | | [02](hld/02-ir-program-filters.md) |
| **collect register** | The set register into which the running set-producing op gathers the objects its own event batch moved or created (CR 400.7j). | | [02](hld/02-ir-program-filters.md) |
| **sweep** | The fold step that clears a slot's bit in every set register when its incarnation bumps, or sets it in the collect register. | | [02](hld/02-ir-program-filters.md) |
| **tally row** | 4 bytes of a tally register: option code, vote count, voters seat mask (CR 701.38). | | [02](hld/02-ir-program-filters.md) |
| **legality word** | A card's 16-bit per-format legality in `gx-prog::format`. | | [13](hld/13-multiplayer.md) |
</details>

## Evaluation

<details>
<summary>Full numbers: evaluation, 15 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **routine** | A flat sequence of ops for one effect, cost, condition or replacement ([D14](hld/00-decisions.md)). | a pointer tree; a Rust function | [02](hld/02-ir-program-filters.md) |
| **op** | One 8-byte instruction of a routine. Named in capitals: `DEAL_DAMAGE`, `PAY_COST`, `DELAY`, `REFLEX`, `FLIP`, `ROLL`, `FOLLOW`. | an event | [02](hld/02-ir-program-filters.md) |
| **`DEAL_DAMAGE`** | The op that deals damage in three parts: replacement, prevention, then the **results stage** (CR 120.4c) that emits `MarkDamage`, `LoseLife`, `DamageDealt`. | an event kind | [120](rules/120-damage.md) |
| **`PAY_COST`** | The op that pays one cost part. | | [118](rules/118-costs.md) |
| **`DELAY`**, **`REFLEX`** | The ops that create a delayed record or a reflexive trigger (CR 603.7, 603.12). | | [603](rules/603-triggered-abilities.md) |
| **`FLIP`**, **`ROLL`** | The ops that emit `Chance` for a coin or a die (CR 705, 706). | | [705](rules/705-706-coins-and-dice.md) |
| **register** | A 4-byte value slot of a routine in its frame, typed at compile time; the only way an ObjRef reaches an op. | | [02](hld/02-ir-program-filters.md) |
| **filter** | A compiled predicate over an object or seat: clauses, then a residual when needed. Carries read-sets. | a target | [02](hld/02-ir-program-filters.md) |
| **clause** | One `(sig & mask) == want` test of a filter, with an optional context patch. | | [02](hld/02-ir-program-filters.md) |
| **context patch** | The rule that ORs a context value (the source's controller, owner) into a clause's mask and want at test time. | | [02](hld/02-ir-program-filters.md) |
| **residual** | The routine a filter runs after a clause matches, for atoms the signature cannot hold. | | [02](hld/02-ir-program-filters.md) |
| **signature** | A 128-bit word per object summarising characteristics and status for clauses (types, colours, keyword bits, tapped, token). Part of `chars`. | a hash | [02](hld/02-ir-program-filters.md) |
| **read-set** | What a filter, routine or view reads: store facets as `self_reads` (the tested object) and `ctx_reads` (source, controller); chars fields as `chars_reads`; facets of other objects as `board_reads` ([D12](hld/00-decisions.md)). | | [02](hld/02-ir-program-filters.md) |
| **write-set** | The store facets an event kind can change. Static, declared with the kind. | | [03](hld/03-events-journal.md) |
| **check kind** | A compiled check the combat solver and target tests understand: `AttackForbid`, `BlockForbid`, `TargetForbid`. | | [10](hld/10-combat.md) |

</details>

## Store and state

<details>
<summary>Store and state terms: 55 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **store** | The flat, pointer-free, `Copy` buffer of canonical rules state: what the blob exports, the hash covers and undo restores ([D1](hld/00-decisions.md)). Its size is the total of 01's byte ledger. | the program; the stack zone; `derived` | [01](hld/01-store-identity-zones.md) |
| **derived** | The second pointer-free `Copy` buffer of a game: every view, dirty bit and generation. Never exported, hashed or journalled; `verify` rebuilds it. | the store | [01](hld/01-store-identity-zones.md) |
| **Scratch** | The per-thread working memory owned by the caller of `step()` and `apply()`: layer walk, combat solver, ETB projection, payload staging ([D2](hld/00-decisions.md)). Never forked; in neither buffer. | `derived` | [14](hld/14-speed-alloc.md) |
| **fork** | A copy of a game for search: two `memcpy`s, store and `derived`. | a thread | [01](hld/01-store-identity-zones.md) |
| **facet** | A named, separately versioned part of the store; at most 64, a facet set is a u64 ([catalogue](#facet-catalogue)). Facets are store-only. | a chars field; a view | [03](hld/03-events-journal.md) |
| **generation** | A facet's or view entry's version counter, bumped by every write; only goes up within a game epoch ([D11](hld/00-decisions.md)). Held in `derived`. | a timestamp | [03](hld/03-events-journal.md) |
| **dirty** | Written since last derived: per-slot facet masks plus generations, in `derived`. "Set dirty" is the verb. | "mark dirty" | [03](hld/03-events-journal.md) |
| **game epoch** | The span from game start or a blob import; generations start at zero in each. | | [03](hld/03-events-journal.md) |
| **slot** | A fixed index in the store's object table, reused after an object leaves. There are S slots; 01 sets S. | an object | [01](hld/01-store-identity-zones.md) |
| **object** | CR 109: a card, token, copy, spell, ability on the stack or emblem. In the store, a slot at one incarnation. | a card definition | [01](hld/01-store-identity-zones.md) |
| **incarnation** | A 16-bit counter on a slot, bumped by every event that changes its `ZONE` (CR 400.7). | a timestamp | [01](hld/01-store-identity-zones.md) |
| **ObjRef** | `(slot u16, incarnation u16)`: the only way to name an object. A stale ObjRef fails to resolve. | a pointer | [01](hld/01-store-identity-zones.md) |
| **segment** | The run of the store's order array that holds one zone's slots, in order. Changed by **insert** and **remove**. | a link | [01](hld/01-store-identity-zones.md) |
| **carry table** | The per-move list of fields that pass to the new object under CR 400.7 exceptions; every other field resets. | | [01](hld/01-store-identity-zones.md) |
| **known mask** | A slot's u8 set of seats that know its card and face in a hidden zone or face down. | | [01](hld/01-store-identity-zones.md) |
| **counter cell** | A 32-bit slot field holding one counter kind and its count. | | [122](rules/122-123-counters-stickers.md) |
| **spill pool** | A fixed region for records that overflow their inline home: the counter spill pool (store, more than three counter kinds), the `chars` spill pool (derived) and the LKI spill pool. Overflow is a capacity stall. | counter pool; a memory pool | [06](hld/06-layers.md) |
| **LKI spill pool** | The store region (S/8 16-byte entries after an 8-byte header) that holds copies of the `chars` spill entries an LKI record names, so no store record points into `derived` ([D17](hld/00-decisions.md)). | a reference into the `chars` spill pool | [06](hld/06-layers.md) |
| **physical field** | A slot field that belongs to the card and travels with it: `card`, `face`, `owner`, `origin`, `cmdr` ([D20](hld/00-decisions.md)). All others are **transient** and reset on a zone move, except a token's or copy's `TOKEN` and `COPY` status bits and `base`, carried until it ceases. | | [01](hld/01-store-identity-zones.md) |
| **origin** | The slot's physical u16: the outer game's slot a subgame card came from, 0xFFFF if none (CR 730.2, 730.5). | | [15](hld/15-everything-in.md) |
| **capacity stall** | A game that hits a fixed limit (slots, LKI records, frames, mark buffer, spill); counted and visible to the gate, never silent. | a fork fallback | [01](hld/01-store-identity-zones.md) |
| **LKI** | Last known information: an LKI record of an object as it last existed (CR 608.2h, 603.10), freed by reference count over its holders ([D17](hld/00-decisions.md)). | a snapshot of the store | [01](hld/01-store-identity-zones.md) |
| **LKI tail** | The `Resolve` frame's per-target last known information: `lki_n` 64-byte entries after the set tail, written by `TargetLki` before the move's `ZoneMove` and popped with the frame, so a resolution reads a target it moved as it last existed (CR 608.2h). | an LKI record; a snapshot of the store | [05](hld/05-cast-resolve.md) |
| **CeRecord** | A store record of a continuous effect from a resolving spell or ability (CR 611.2). | a `ce` entry | [06](hld/06-layers.md) |
| **locked set** | A store record of the slots a resolution effect fixed (CR 611.2c). | | [06](hld/06-layers.md) |
| **copy value** (`CopyVal`) | The 4-byte form of copiable values: card, face or profile, patch. | | [11](hld/11-copy-faces.md) |
| **patch** | A store record of copy exceptions (CR 707.9), chained to an earlier patch, freed at reference count zero. | | [11](hld/11-copy-faces.md) |
| **face state** | An object's face index, cast-as mode, face-down profile and flags in the store. | | [11](hld/11-copy-faces.md) |
| **pile** | The store record of the components of a merged or melded permanent. | | [11](hld/11-copy-faces.md) |
| **shield** | A store record for a prevention effect with a remaining amount (CR 615.7). | a `ce` entry | [07](hld/07-replacement.md) |
| **pending area** | The store rows of triggered abilities that have triggered but are not yet on the stack (CR 603.3); one **pending record** each. | | [08](hld/08-triggers.md) |
| **delayed record** | A store record for a CR 603.7 delayed trigger. | delayed row; delayed entry | [08](hld/08-triggers.md) |
| **trigger record** | A store record of a trigger's `last_turn` (CR 603.2h) and `on_stack` (CR 603.8) bookkeeping. | trigger mark | [08](hld/08-triggers.md) |
| **linked-ability record** | A stored value (choice, note or exile set) keyed by an object and a linked-ability id (CR 607); `LinkSet`, `LinkClear`. | link record; linked record | [05](hld/05-cast-resolve.md) |
| **exile set** | A set of ObjRefs in exile tagged with a linked-ability record. | | [607](rules/607-linked-abilities.md) |
| **designation** | A named marker on an object or seat with no other rules meaning (goaded, monstrous, foretold, plotted, monarch, speed, day or night, commander, battle protector), in `DESIGNATION`. | mark | [03](hld/03-events-journal.md) |
| **turn plan** | The store record of the steps and phases still to come this turn and the extra turns queued (CR 500.7 to 500.11). | | [04](hld/04-control-stack.md) |
| **outside-the-game slot** | A per-seat store slot holding a revealed companion; in no zone (CR 400.11). | a zone | [702-b](rules/702-b-multiplayer.md) |
| **combatant** | An object with a row in the combat table: an attacking or blocking creature, or an attacked planeswalker or battle. | | [10](hld/10-combat.md) |
| **left row** | A row at the end of the combat table for an attacker that has left this combat: the creature and the player it was attacking (CR 508.5). It is no combatant. | | [10](hld/10-combat.md) |
| **band** | An attacking band (CR 702.22c), held on the combatant row. | | [702-a](rules/702-a-combat-damage.md) |
| **first-strike snapshot** | The `fs_snap` bits of the combatant rows, set as the first combat damage step begins (CR 510.4). | | [10](hld/10-combat.md) |
| **legend group** | A (controller, name) count kept for CR 704.5j. | | [09](hld/09-sba.md) |
| **planar controller** | The seat that controls face-up planes and phenomena (CR 311.5), in the store header. | | [311](rules/311-315-nontraditional-card-types.md) |

| **padding row** | A byte-ledger row of named zero bytes that starts the next region aligned (a 64-byte line for a hot region) or rounds a buffer's total. | | [01](hld/01-store-identity-zones.md) |
| **byte ledger** | The one table of every store, `derived` and `Scratch` record with its owner doc and bytes at four and eight seats, and at two for the two-seat layout ([D8](hld/00-decisions.md), [D30](hld/00-decisions.md)). | | [01](hld/01-store-identity-zones.md) |
| **transient field** | A slot field that belongs to the object and resets on a zone move; the opposite of a physical field ([D20](hld/00-decisions.md)). | | [01](hld/01-store-identity-zones.md) |
| **store header** | The store's first 64-byte line. | | [01](hld/01-store-identity-zones.md) |
| **seat record** | The 96-byte per-seat record of the store. | | [01](hld/01-store-identity-zones.md) |
| **counter spill pool cell** | A 12-byte counter cell with a stamp and a next link, for counter kinds past three and keyword counters. | | [01](hld/01-store-identity-zones.md) |
| **Nest** | The caller-owned array of stores and `derived` buffers, one per subgame depth. | | [15](hld/15-everything-in.md) |
| **landing plan** | One group's table in 15: ids, kinds, facets, zones, frames, fields, pools, IR, tables, scenarios. | | [15](hld/15-everything-in.md) |
| **reservation** | Capacity named in 15 and held unused until its group lands. | | [15](hld/15-everything-in.md) |
| **carve** | Giving reserve bytes a field name in place, moving nothing. | | [15](hld/15-everything-in.md) |
| **identity default** | A hook's value that makes it a no-op, such as a seat's team being itself. | | [15](hld/15-everything-in.md) |
| **sticker record** | The store record, with its sticker pool, for CR 123 stickers. | | [15](hld/15-everything-in.md) |
| **command-zone segment** | A zone number that is part of the command zone (a supplementary deck or the junkyard). | | [15](hld/15-everything-in.md) |
</details>

## Seats and players

<details>
<summary>Full numbers: seats and players, 14 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **player** | CR 102. Stored at a seat. | seat | [13](hld/13-multiplayer.md) |
| **seat** | A player's index in the store (`N` 2, 4 or 8, one layout each), and the decision-maker attached to it (a human, a bot, a test). | player | [13](hld/13-multiplayer.md) |
| **APNAP order** | The seats from a starting seat in turn order, minus the left mask (CR 101.4). | | [13](hld/13-multiplayer.md) |
| **left mask** | The u8 of seats that have left the game. | | [13](hld/13-multiplayer.md) |
| **tail-owed bit** | Bit 3 of the seat header's `flags`: a split departure's rest is owed (CR 800.4a). `TailOwed` 1 in the departure's first batch sets it, `TailOwed` 0 in its last clears it; while it is set the rest runs before any decision. | a held-back card | [13](hld/13-multiplayer.md) |
| **answering seat** | The seat that answers a decision; differs from the decision's seat while one player controls another (CR 724). | | [04](hld/04-control-stack.md) |
| **commander marker** | The slot's 2-bit physical `cmdr` field (none, commander 0, commander 1), set at setup from the seat's `cmd_card`; it travels through `ZoneMove` and `Shuffle` with the card, and a token or copy never has it (CR 903.3, [D20](hld/00-decisions.md)). | a seat's `cmd_card` id alone | [13](hld/13-multiplayer.md) |
| **commander index** | 0 or 1: which of a seat's commanders; indexes the damage matrix and the tax. | | [13](hld/13-multiplayer.md) |
| **two-seat build** | The build mode in which the play layout is the two-seat layout `n2` (N = 2, 320 slots): the Cargo feature `two-seat` on `gx-state`, or the Bazel flag that selects it; never enabled by a manifest ([D30](hld/00-decisions.md)). | one binary that hosts both table sizes; a two-seat game on `n4` | [13](hld/13-multiplayer.md#two-seat-build) |
| **play layout** | `gx_state::play`, the one layout the crates outside the core name: `n4` by default, `n2` under the two-seat build ([D30](hld/00-decisions.md)). | the core's layouts, which build all at once | [13](hld/13-multiplayer.md#two-seat-build) |

| **team field** | The seat record's reserved `team` byte for Two-Headed Giant (CR 810), not yet used ([D23](hld/00-decisions.md), [D24](hld/00-decisions.md)). | | [13](hld/13-multiplayer.md) |
| **facts word** | The 8-byte word each slot has beside its slot record (`facts[slot]`): alternative cost, cast-from zone, spell options, mana spent, a seat and permanent designations, written only by `Designate` and `Undesignate`; bits 0 to 27 carry from the stack to the battlefield, any other move clears it. The registry is `gx-state::facts`. | a spare slot field; a designation in `status` | [01](hld/01-store-identity-zones.md#facts-word) |
| **seat facts record** | The 16-byte record each seat has beside its seat record (`seat_facts[seat]`): turns taken, ring-bearer and level, dungeon and room, experience, tickets; written by `Designate` with a seat. | a field of the seat record | [01](hld/01-store-identity-zones.md#facts-word) |
| **pending-return bit** | One bit per commander in the seat's `cmdr_flags`, the CR 903.9a edge: set when the commander is put into a graveyard or exile, cleared by `Undesignate` (designation `CMDR_RETURN`) when the `Sba` pass offers the return. | | [13](hld/13-multiplayer.md) |
</details>

## Events and journal

<details>
<summary>Events and journal terms: 27 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **event** | One 16-byte mutation record of one kind ([catalogue](#event-kinds)). At most 128 kinds, a u8 ([D24](hld/00-decisions.md)). | a trigger event (CR 603.2) | [03](hld/03-events-journal.md) |
| **event group** | The grouping of event kinds in the catalogue (zone, status, counter and so on). | family | [03](hld/03-events-journal.md) |
| **`emit`** | Journals an event, writes its facets, sets dirty and bumps generations. Never probes, derives or suspends ([D4](hld/00-decisions.md)). Called only by `act`. | `act` | [03](hld/03-events-journal.md) |
| **act** | The `gx-core` call every op uses to make an event happen: probe `repl_index`, run the `Replace` frame, `emit` the final events, observe triggers, then the combat check. | `emit` | [07](hld/07-replacement.md) |
| **probe** | One test of an event against a `repl_index` or `trig_index` bucket. | | [07](hld/07-replacement.md) |
| **observe** | The step of `act` that matches the event batch against `trig_index` and LKI and emits `TriggerPend` per match. | | [08](hld/08-triggers.md) |
| **look-back observe** | The observe pass for leaves-the-battlefield and other look-back entries, against the index as it stood before the batch (CR 603.10a). | | [08](hld/08-triggers.md) |
| **combat check** | The step of `act` that emits `RemoveFromCombat` for combatants whose types no longer allow combat (CR 506.4). | | [10](hld/10-combat.md) |
| **event batch** | Events that happen simultaneously; one **batch id** in every event, one look-back state. | batch | [03](hld/03-events-journal.md) |
| **cause** | The byte on a `ZoneMove` naming the action or rule that moved the object (`Destroy`, `Create`, `Cease`, `Meld`). | reason flag | [03](hld/03-events-journal.md) |
| **face-change code** | The cause byte on `SetFace`: transform, convert, flip, meld, merge, unlock, day and night. | | [03](hld/03-events-journal.md) |
| **MOVE** | The write-set of `ZoneMove`, shared by `Draw` and `PushSpell`. | | [03](hld/03-events-journal.md) |
| **bucket key** | The (kind, qualifier) pair that selects a `trig_index` or `repl_index` bucket ([D5](hld/00-decisions.md)). Kinds are a u8, ordinals 96 to 127 reserved ([D24](hld/00-decisions.md)); a **kind mask** is a u128 set of kinds. The qualifier is empty except for `ZoneMove`, where it is the zone-move class; an ability names it by `trig_qual`. | | [03](hld/03-events-journal.md) |
| **zone-move class** | A `ZoneMove` event's qualifier, from its cause, from-zone and to-zone: `Enter`, `Die`, `LeaveExile`, `LeaveHand`, `LeaveLibrary`, `Cease`, `ToGraveyard`, `ToExile`, `ToHand`, `ToLibrary`, `ToStack`, `ToCommand`, `Other`. | a cause | [03](hld/03-events-journal.md) |
| **qualifier row** | The program-table row an ability's `trig_qual` names: a zone-move class set, a cause mask, from- and to-zone masks. | | [02](hld/02-ir-program-filters.md) |
| **random result** | The value a `Chance` event carries (a flip's bit, a roll, a pick) or the order a `Shuffle` carries. Replays feed them back instead of a seed. | chance value | [03](hld/03-events-journal.md) |
| **ChanceSource** | The type parameter that supplies random results: `Rng` live, `Tape` scripted (replay, import, Forge and XMage replays), `Search` when determinising. | | [03](hld/03-events-journal.md) |
| **payload staging** | The `Scratch` region holding an event's variable-length data (a shuffle's order) during a transition. | | [03](hld/03-events-journal.md) |
| **journal** | The record of emitted events, a type parameter: `NoJournal`, `Undo`, `Full`. Frame events go in `Full` only. | the log | [03](hld/03-events-journal.md) |
| **undo mark** | A 16-byte record (mark-buffer offset, control header, decision record) that a rollback returns the store to, with a `Full` journal mark (ring tail, chain hash) under `Full`; the one rollback mechanism ([D6](hld/00-decisions.md)). The only meaning of "mark". | undo log; a designation | [03](hld/03-events-journal.md) |
| **mark buffer** | The fixed store region in every journal mode holding the undo records (**`UndoRec`**: an 8-byte header and the prior bytes) since the oldest open undo mark. | | [03](hld/03-events-journal.md) |
| **savepoint** | A mark-buffer position that an event batch under an open undo mark undoes back to if the batch fails. It takes no mark level and lives within one batch. | | [03](hld/03-events-journal.md) |
| **keep record** | A 16-byte final event of an irreversible mana ability, held in the mark buffer after an `UndoRec` of region `keep`; rollback re-emits it (CR 734.1: library moves, which since 605.1a at the 2026-11-06 pin reach a mana ability only through another object's replacement, shuffles and library reveals; a hand reveal is reversible). | moving the mark | [03](hld/03-events-journal.md), [05](hld/05-cast-resolve.md) |
| **internal kind** | **Planned** ([D5](hld/00-decisions.md)): an event kind at ordinal 128 to 255, a journal record that no trigger, replacement, bucket key, `emits` set or routine `events` mask can name; its kind mask is empty. | listened kind | [03](hld/03-events-journal.md) |
| **reserved-for-deferred kind** | An event kind (ordinals 96 to 103: `StickerPut`, `StickerRemove`, `OwnerChange`, `SeatSetup`, `SubgameBegin`, `SubgameEnd`, `MarkerPass`, `MarkerDrop`) fixed now and emitted only once its group lands; 104 to 127 stay free. | | [03](hld/03-events-journal.md), [15](hld/15-everything-in.md) |

| **picker** | What `Search` asks for each random result: a pick below a bound or a shuffle order, supplied by `gx-search`. | | [03](hld/03-events-journal.md) |
| **tape** | The recorded random results of a game, a stream of u32 words read in order. | | [03](hld/03-events-journal.md) |
</details>

## Control

<details>
<summary>Control terms: 45 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **control stack** | The engine's position in the rules procedure: a byte stack of variable-size frames in the store ([D7](hld/00-decisions.md)). | the **stack zone** (CR 405), always written in full | [04](hld/04-control-stack.md) |
| **frame** | One resumable procedure on the control stack, with its own registers ([table](#frames)). | a call stack frame | [04](hld/04-control-stack.md) |
| **frame header** | The 8 bytes at the start of every frame: kind, flags, size, pc and the offset of the frame below. | | [04](hld/04-control-stack.md) |
| **frame table** | The list of every frame kind with payload, size and owner doc. | | [04](hld/04-control-stack.md) |
| **stage** | A frame's position in its procedure (the pc). The only meaning of "stage". | a layer or sublayer | [04](hld/04-control-stack.md) |
| **exec** | The interpreter that runs routines and frames against the store. | the server | [04](hld/04-control-stack.md) |
| **step()** | Runs exec until a decision is needed or the game ends. | a turn step (CR 500), always written in full | [04](hld/04-control-stack.md) |
| **decision** | A point where a seat must choose; lists the legal actions. | a choice (CR) | [04](hld/04-control-stack.md) |
| **action** | A seat's answer to a decision: an index into its legal list. | an event; a keyword action (CR 701) | [04](hld/04-control-stack.md) |
| **legal list** | The current decision's actions in canonical legal order, in `Scratch` with a 16-byte tag. | | [04](hld/04-control-stack.md) |
| **action code** | A u32 naming one action: its class in bits 24 to 31, the class's operand in bits 0 to 23 (`legal::class`). | an action index | [04](hld/04-control-stack.md) |
| **canonical legal order** | A decision's action codes in strictly ascending order; `fill`, `nth` and `check` run one enumerator per posing frame, so they agree. | the blob's canonical order | [04](hld/04-control-stack.md) |
| **decision tag** | The `CONTROL` facet generation read right after the decision's `SetDecision`; `apply` refuses any other tag as stale. | a view generation | [04](hld/04-control-stack.md) |
| **transition** | `apply(action)` then `step()` to the next decision. The unit every speed budget counts. | a turn | [04](hld/04-control-stack.md) |
| **run** | A sequence of action indexes a seat proposes as a shortcut (CR 733.2), applied by `apply_run`. | | [04](hld/04-control-stack.md) |
| **pass counter** | The `Priority` frame byte counting consecutive passes since the last action (CR 117.4). The only pass state. | a passed mask | [04](hld/04-control-stack.md) |
| **loop fingerprint** | A 64-bit hash of the store with incarnations, timestamps and tallies masked (CR 733.4). | | [04](hld/04-control-stack.md) |
| **cost plan** | The `Cast` frame's record of the chosen costs, X, pip splits and object legs. | | [05](hld/05-cast-resolve.md) |
| **cost part** | One element of a cost (pips, tap, untap, life, an object leg, counters, energy), paid by one `PAY_COST`. | | [118](rules/118-costs.md) |
| **object leg** | A cost part that names objects (sacrifice, discard, exile, tap, return), with a filter and a count. | | [05](hld/05-cast-resolve.md) |
| **power-sum leg** | An object leg that taps creatures whose total power meets N (crew, saddle). | | [702-b](rules/702-b-activated.md) |
| **cast option** | An alternative cost, additional cost or permission the `Cast` frame offers at CR 601.2b, or a payment method at 601.2h. Keywords expand into them. | | [05](hld/05-cast-resolve.md) |
| **zone permission** | A cast option that lets a card be cast or played from a zone other than the hand, listed in `cast_cand`. | | [702-b](rules/702-b-zones.md) |
| **no dead end** | Every option a `Cast` or `Activate` decision offers keeps a completion reachable. | | [05](hld/05-cast-resolve.md) |
| **pip vector** | A cost's mana symbols as counts: one per type, generic, hybrid pairs. | | [05](hld/05-cast-resolve.md) |
| **mana unit** | One mana in a pool or one a source can make: type, restriction class, rider. | | [05](hld/05-cast-resolve.md) |
| **restriction class** | A program-wide id for a CR 106.6 spending restriction. | | [05](hld/05-cast-resolve.md) |
| **rider** | An effect attached to a mana unit that applies when it is spent (CR 106.6). | | [106](rules/106-mana.md) |
| **coupled source** | A mana ability with a mana cost, life, or a chosen sacrifice or discard; it is left out of the potential (no exact layer, retired 12-02), so a cast that needs one may go unlisted, never paid wrongly, and `env.mana_approx` counts the omission. | | [05](hld/05-cast-resolve.md) |
| **Hall's condition** | Pips can be paid from units iff, for every subset of the six mana types, the pips needing only those types are at most the units of those types. The first payability design; mana payment now uses one exact matching (`mana::pays`), and object cost legs still use the condition over leg subsets. | a payment simulation | [05](hld/05-cast-resolve.md) |
| **zeta transform** | Subset sums over the 64 type subsets, the table the first payability design read; its `Scratch` tables are unused. | | [05](hld/05-cast-resolve.md) |
| **applied set** | The bit set of replacement entries already applied to an event and its replacements (CR 614.5). | | [07](hld/07-replacement.md) |
| **replacement class** | A replacement entry's CR 616.1 step: can't, control, copy, back face, other. | class | [07](hld/07-replacement.md) |
| **ETB projection** | The entering object's `chars` computed in `Scratch` as if on the battlefield (CR 614.12). | | [07](hld/07-replacement.md) |
| **requirement maximum** (`M`) | The most requirement units any legal declaration obeys without paying a cost (CR 508.1d, 509.1c). | | [10](hld/10-combat.md) |
| **extendable** | An option that still admits a legal declaration reaching the requirement maximum. | | [10](hld/10-combat.md) |
| **SBA check** | One CR 704.5 or 704.6 condition with its read-set and candidates in `sba_cand`. | family | [09](hld/09-sba.md) |
| **summary word** | The 32-bit word of `sba_cand` with one bit per non-empty SBA check. | | [09](hld/09-sba.md) |
| **seat check** | A check the `Sba` frame runs per seat that sets a designation or speed (ascend, start your engines!). | | [702-b](rules/702-b-state.md) |
| **immediate pass** | A non-CR-704 check run at the `Sba` frame's points (daybound and nightbound). | | [702-b](rules/702-b-state.md) |

| **mana attribute** | A per-pip limit carried by a mana unit: `snow` (pays `{S}`, CR 107.4h) and `generic` (may pay generic pips); six bits are reserved. | | [05](hld/05-cast-resolve.md) |
| **dual use** | An object that is both a mana source and a convoke or improvise candidate; one `Multi` bucket of exclusive alternatives, so it pays one tap. | | [05](hld/05-cast-resolve.md) |
| **automatic payment** | The game option under which the engine pays a cast's mana by one documented rule from mechanical sources instead of posing the mana window. | | [05](hld/05-cast-resolve.md) |
| **mechanical source** | A permanent with a mana ability whose only cost is `{T}`, with no target and an effect of `ADD_MANA` ops whose amounts are constant or counted from the board; the only sources automatic payment chooses. | | [05](hld/05-cast-resolve.md) |
| **band spread** | The event batch that, after blockers are declared, copies each block declared on a band member to every bandmate (CR 702.22h). | | [10](hld/10-combat.md) |
</details>

## Views and derive

<details>
<summary>Views and derive terms: 25 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **view** | Data in `derived` computed from the store: `chars`, `ce`, `trig_index`, `repl_index`, `sba_cand`, `mana_potential`, `cast_cand`, `seat_view`. | a store facet; a UI | [06](hld/06-layers.md) |
| **derive** | Pull-based refresh: an entry is recomputed when read while dirty, in order `ce`, `chars`, then indexes ([D4](hld/00-decisions.md)). | compile | [06](hld/06-layers.md) |
| **`CHAR_INPUTS`** | The facet set the layer walk reads; an object whose dirty facets meet it joins the re-derive set. | | [06](hld/06-layers.md) |
| **re-derive set** (R) | The objects one refresh walks through the layers. | | [06](hld/06-layers.md) |
| **chars** | The view of each slot's characteristics after CR 613 and its signature; one entry of at most 48 bytes per slot ([D9](hld/00-decisions.md)). | printed characteristics | [06](hld/06-layers.md) |
| **chars field** | One named output of the layer walk ([list](#chars-fields)), a bit of a 16-bit field mask. | a facet | [02](hld/02-ir-program-filters.md) |
| **`ce`** | The continuous effect set: active effects with layer, timestamp, dependencies and members. One **CeEntry** per part per layer or sublayer. | a CeRecord | [06](hld/06-layers.md) |
| **member set** | A derived record of the slots a CeEntry affects, kept by per-object re-tests. | | [06](hld/06-layers.md) |
| **dependency candidate** | A pair of entries whose read-sets and write-sets allow a dependency; confirmed by trial. | | [06](hld/06-layers.md) |
| **dependency cluster** | The objects a layer's candidate pairs could reach, walked together. | | [06](hld/06-layers.md) |
| **text map** | The per-object list of text-slot replacements after layer 3. | | [06](hld/06-layers.md) |
| **`trig_index`**, **`repl_index`** | Kind-mask buckets of trigger and replacement entries. | | [08](hld/08-triggers.md), [07](hld/07-replacement.md) |
| **state entry** | A `trig_index` entry for a CR 603.8 state trigger. | | [08](hld/08-triggers.md) |
| **`sba_cand`** | Objects and seats that may need a state-based action, per SBA check. | | [09](hld/09-sba.md) |
| **`mana_potential`** | What each seat could pay: its `Supply` (the pool's cells, flexible and multi-unit buckets), cached per seat under a key of facet generations. | | [05](hld/05-cast-resolve.md) |
| **listing memo** | A seat's last priority list of mana abilities, casts and activations, kept in `cast_cand` and read again while its key (facet generations and the seat's timing bit) is unchanged. | a cache of the whole legal list | [05](hld/05-cast-resolve.md) |
| **`cast_cand`** | The view that holds each seat's listing memo: castable and activatable candidates, zone permissions included. | | [05](hld/05-cast-resolve.md) |
| **seat view** | The `seat_view` view: what one seat may know, with hidden information removed or abstracted. | the state blob; a UI | [12](hld/12-state-blob.md) |
| **encoder** | Turns a seat view into fixed-layout rows of numbers. | a serializer | [12](hld/12-state-blob.md) |
| **verify** | A planned build feature (not built: `gx-core`'s `verify.rs` is a stub and no Cargo feature exists) that would recompute `derived` from scratch after each transition and fail on any difference. | a test | [14](hld/14-speed-alloc.md) |

| **plane** | One 64-cell histogram of a seat's `mana_potential`, holding the units of one key (restriction class and attributes). | | [05](hld/05-cast-resolve.md) |
| **can't-have mask** | A 16-byte `Scratch` set per object in the re-derive set of the abilities it can't have or gain (CR 113.11), built and tested in layer 6 of one walk and never committed. | | [06](hld/06-layers.md) |
| **chars epoch** | The `chars` view's u32 counter in `derived`, bumped when a slot's 16-bit `gen` wraps; readers compare (epoch, `gen`). | | [06](hld/06-layers.md) |
| **effect id** | The id shared by every `CeEntry` of one continuous effect (its `CeRecord`, or a static's source and ability); CR 613.6 "started" is kept per effect id. | | [06](hld/06-layers.md) |
| **walk-made entry** | A `Scratch` entry for a static that a layer-1 copy, a layer-3 text change, or a layer-6 grant created during the walk; it joins layer 6 and later layers of the same walk (granted ones are rebuilt each walk under `FULL_WALK` and never committed). | | [06](hld/06-layers.md) |
| **fresh mask** | One u32 in `derived` with a bit per view, set by a pull that left the view fresh and cleared by every bump of a facet the view reads; a pull whose closure is all set does no work. | | [14](hld/14-speed-alloc.md) |
</details>

## Blob and correctness

<details>
<summary>Blob and correctness terms: 25 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **state blob** | The canonical, engine-neutral, full-information byte form of a game ([D10](hld/00-decisions.md)). | the store's bytes | [12](hld/12-state-blob.md) |
| **L0 blob** | Engine-neutral state at a sync point, no frames; every reference engine exports it. | | [12](hld/12-state-blob.md) |
| **L1 blob** | An L0 blob plus the control stack and the open undo mark; gaussian only, at any decision. | | [12](hld/12-state-blob.md) |
| **seat blob** | A blob with what one seat may not know removed (`gx-blob::redact`). | | [12](hld/12-state-blob.md) |
| **sync point** | A seat receiving priority with nothing pending, the game's start, its end: where L0 blobs are compared. | | [12](hld/12-state-blob.md) |
| **canonical index** (CIx) | An object's position in the blob's canonical order; the only object name in a blob. | an ObjRef | [12](hld/12-state-blob.md) |
| **card key** | Oracle name plus face index: the card identity in a blob's card table. | | [12](hld/12-state-blob.md) |
| **coverage mask** | The facets an engine's harness can export; hashes and certification compare only those. | | [12](hld/12-state-blob.md) |
| **harness** | The `gx-oracle` process that runs one reference engine, loads and exports blobs, applies actions. | | [12](hld/12-state-blob.md) |
| **replay** | A state blob plus the actions and random results after it. | a log | [12](hld/12-state-blob.md) |
| **intent** | An engine-neutral record of what a seat does between two sync points (cast card X with these modes, targets and payment; this attacker map), in CIx and Oracle ordinals; each harness translates it into its engine's decisions ([D22](hld/00-decisions.md)). | an engine decision | [12](hld/12-state-blob.md) |
| **reference engine** | gorge, Forge, XMage or phase.rs, at the pins in `tools/spike/pins.toml`. | | [12](hld/12-state-blob.md) |
| **family** | Engines that share design lineage with gaussian. Inside the lowering, compile, census and Choose code it is short for a **lowering family** ([D13](hld/00-decisions.md)). | an event group; an SBA check | [12](hld/12-state-blob.md) |
| **lowering family** | A group of IR kinds that the front end lowers and the pipeline builds together under one version: its kinds and version in its own `gx-front/src/lower/<family>.rs`, registered in `lower/families.rs`; a card's census family (`gx-compile::family`) is the newest lowering family it needs. | an event group; an SBA check | [02](hld/02-ir-program-filters.md) |
| **certified A** | gaussian's result equals that of at least two of Forge, XMage and phase.rs on covered facets; gorge counts only beside one of them. | | [12](hld/12-state-blob.md) |
| **certified B** | gaussian's result equals that of one of Forge, XMage and phase.rs on covered facets, and no second one does (gorge may agree beside it). Reported in the ledger's `cert` column; never counts toward a rule's status. | | [12](hld/12-state-blob.md) |
| **certified C** | Only gorge agrees with gaussian, or abstentions leave fewer than two engines. Reported in the `cert` column; never counts toward status. | | [12](hld/12-state-blob.md) |
| **home** | Where gaussian implements a rule: a module from the [module map](hld/00-overview.md#module-map) plus a mechanism. | | [README](README.md) |
| **mechanism** | One of `frame`, `op`, `event`, `view`, `filter`, `check`, `index`, `table`, `compile`, `front`, `decision`, `definition`, `deferred` (lands later, additively, through its landing plan in [15](hld/15-everything-in.md#landing-plans), on capacity reserved now; D23, D24). | | [README](README.md) |
| **check** | A predicate exec evaluates at a fixed point: a state-based action, a legality test, a restriction. | | [09](hld/09-sba.md) |
| **index** | An entry in `trig_index` or `repl_index` that matches events cheaply. | | [08](hld/08-triggers.md) |
| **scenario** | A test: a starting state, actions, expected results and the CR ids it proves. | | [README](README.md) |
| **ledger** | The generated table of every CR id with a status computed from scenarios. | the byte ledger in [01](hld/01-store-identity-zones.md) | [README](README.md) |
| **follows / partial / deviates / absent** | A rule's status in an engine, from evidence; *not established* when there is none. | | [README](README.md) |
| **rule-map reference status** | The leading word of a rule map's `Reference status` cell, from the eight-word set: `follows` (reference matches the rule), `partial` (missing clause named), `deviates` (divergence named), `not-impl` (absent in reference), `unknown` (untraced), `n/a` (definitional or outside the game), `none` (title with no operative rule text), `deferred` (planned in [15](hld/15-everything-in.md)). | gaussian's ledger status | [README](README.md) |
| **gaussian suffix (`; gx ...`)** | Optional tail on a rule-map `Reference status` cell summarising gaussian's own state beside the reference word: `; gx follows (N scn)` when N scenarios on main cite an id in the row, `; gx unproven` when only engine code cites it, `; gx unbuilt` when neither does. Informational; the generated ledger stays the sole status source. | a second status column | [16](hld/16-scenarios.md) |

| **intent tape** | The intents of a replay between sync points, which each harness translates into its engine's own decisions. | | [12](hld/12-state-blob.md) |
</details>

## Speed and allocation

<details>
<summary>Full numbers: speed and allocation, 15 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **sign-off file** | `alloc/signoffs.toml`: the protected list of allocation scope ids with owner, memory pool and per-transition limits. | | [14](hld/14-speed-alloc.md) |
| **scope id** | An entry of the sign-off file; `alloc_scope!(id)` opens it for the current thread. | | [14](hld/14-speed-alloc.md) |
| **memory pool** | One of store slab, node slab, bump arena, ring: memory with one user and one lifetime. | a mana pool; a spill pool | [14](hld/14-speed-alloc.md) |
| **differenced count** | Instructions per transition from two run lengths, so setup cancels. | | [14](hld/14-speed-alloc.md) |
| **search sim** | One simulation of a search, the unit of the search-sim bench: make a child of a root, apply one root action, roll out D more common decisions with the fixed policy, read the leaf, drop the child. | a whole tree search; one `apply` | [search sim](bench/methods.md#search-sim) |
| **root** | A position a search sim starts from: the first decision with two or more common actions at or after every 50th common decision of the real-card game. | the game's first decision | [search sim](bench/methods.md#search-sim) |
| **child** | The search sim's working copy of a root: an undo mark on the root itself, or a live-bytes fork of it. Dropping it leaves the root's live bytes unchanged. | a seat view | [search sim](bench/methods.md#search-sim) |
| **rollout** | The D common decisions a search sim answers with the fixed policy after its root action. | a random playout (unless the policy says random) | [search sim](bench/methods.md#search-sim) |
| **leaf** | Where a rollout ends: each seat's life and whether the game is over. | an evaluator's score | [search sim](bench/methods.md#search-sim) |
| **common decision** | A decision both engines pose: every posed decision except gaussian's mana-window and mulligan decisions and a reference engine's lone closing `Done` of a declaration. | a posed decision | [search sim](bench/methods.md#search-sim) |
| **decision elision** | Answering a decision that has one option without posing it; a per-decision figure from an engine that elides counts its elided decisions beside it. | a skipped rule | [search sim](bench/methods.md#search-sim) |
| **redeal** | Determinising the cards a seat cannot see, by the known masks, before a search plays a line for that seat. | a mulligan | [01](hld/01-store-identity-zones.md) |
| **runout** | A rollout played to the end of the game. | a rollout of D decisions | [search sim](bench/methods.md#search-sim) |
| **dirac** | gorge's fast engine, the second public reference engine; its measured rows, each with its workload and commit, are on the [comparison](bench/methods.md#reference-engines) page ([D18](hld/00-decisions.md)). | a gaussian crate | [14](hld/14-speed-alloc.md) |
| **G0** | The first gate: the end of build phase 1 (Foundations: store, control stack, events, the gate pipeline). Open capacities (frame depth, pools, mark buffer) and the first instruction counts are measured there. Its date is open (scope doc row 15). | | [14](hld/14-speed-alloc.md) |

</details>

## Tree search

Terms of the [search primer](blog/13-search-primer.md). gaussian's search sim, rollout, leaf and redeal keep their meanings above.

<details>
<summary>Full numbers: tree search, 16 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **tree search** | A search that grows a tree of decisions from the search root, one node per simulation, and plays the most-visited option ([primer](blog/13-search-primer.md)). | a search sim; a rules lookup | [13](blog/13-search-primer.md) |
| **search root** | The decision a tree search is answering now; the tree grows down from it. | a search-sim root | [13](blog/13-search-primer.md) |
| **simulation** | One trip of a tree search: walk down the tree in one world, add one node, score it once, add the score to every edge passed. | a search sim (the bench unit) | [13](blog/13-search-primer.md) |
| **budget** | Simulations per searched decision; never seconds. | a wall cap | [13](blog/13-search-primer.md) |
| **wall cap** | A hosted seat's per-decision time limit; when it fires the base policy's answer is played and counted. | the budget | [13](blog/13-search-primer.md) |
| **visit count** | How many simulations went through a node or edge. |  | [13](blog/13-search-primer.md) |
| **prior** | A tree search's starting share for each candidate at a node, adding to 1; uniform without a network. | a prior event | [13](blog/13-search-primer.md) |
| **PUCT** | The edge rule: mean value plus a bonus scaled by the prior and shrinking with visits. | UCT | [13](blog/13-search-primer.md) |
| **value vector** | One win estimate per seat at a position; a seat that has left gets 0. | a single value | [13](blog/13-search-primer.md) |
| **max-n** | Opponent model in which each seat's node picks what is best for that seat's own value. | paranoid | [13](blog/13-search-primer.md) |
| **paranoid** | Opponent model in which every opponent picks what is worst for the searching seat. | max-n | [13](blog/13-search-primer.md) |
| **base policy** | The fast policy that answers every decision a tree search does not own, for every seat. | the search seat | [13](blog/13-search-primer.md) |
| **world** | One full guess, made by a redeal, of every card the searching seat cannot see. | the real game | [13](blog/13-search-primer.md) |
| **IS-MCTS** | One shared tree over many worlds; a candidate's exploration counts only simulations where it was legal. | PIMC | [13](blog/13-search-primer.md) |
| **PIMC** | A few worlds each searched face up, root answers summed. | IS-MCTS | [13](blog/13-search-primer.md) |
| **strategy fusion** | The error of planning as if a later choice could see the hidden cards. |  | [13](blog/13-search-primer.md) |

</details>

## Scenarios, service and encoders

Terms of the scenario, wire protocol, service, analytics and encoder docs.

<details>
<summary>Scenario, service, analytics and encoder terms: 32 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **scenario file** | A `.scn` file under `scenarios/<group>/`, one scenario in the grammar of 16. | | [16](hld/16-scenarios.md) |
| **word group** | The card-table words of a scenario `def` line that one `crates/gx-scenario/src/dsl/words/<group>.rs` file owns. Not a family: "family" is engine lineage only ([D13](hld/00-decisions.md)). | family | [16](hld/16-scenarios.md) |
| **mutant group** | The deliberately wrong engines that one `crates/gx-scenario/src/run/engine/mutant/<group>.rs` file owns. Not a family: "family" is engine lineage only ([D13](hld/00-decisions.md)). | family | [16](hld/16-scenarios.md) |
| **handle** | `@name`, a scenario's name for the object a setup statement creates; it holds that ObjRef, so it goes stale when the object moves (CR 400.7). | | [16](hld/16-scenarios.md) |
| **outcome** | A run's result: `pass`, `fail`, `dry` (well formed, not executed), `not-impl` (well formed, stopped at a statement the engine cannot run yet; counted as `dry`) or `invalid` (does not parse or fails a static check). | | [16](hld/16-scenarios.md) |
| **ledger status** | `follows`, `partial`, `not-impl`, `n/a` or `deferred`, computed per CR id by the ledger derivation. | | [16](hld/16-scenarios.md) |
| **dry engine** | The `Engine` that executes nothing and observes nothing; its runs are `dry`. | | [16](hld/16-scenarios.md) |
| **scenario budget** | A scenario's transition cap, the clock-free time limit. | | [16](hld/16-scenarios.md) |
| **multiplayer list** | `scenarios/multiplayer.txt`, the ids that need a four-seat pass to follow. | | [16](hld/16-scenarios.md) |
| **interaction template** | A scenario template whose cases put two or more effects on one event (replacement order, layer order), its expected facts worked out from a formula written from the rule, never read from the engine (planned, #6182). | a single-mechanic template | [16](hld/16-scenarios.md#templates) |
| **affected scenarios** | The scenarios a change selects through homes and citations. | | [16](hld/16-scenarios.md) |
| **session** | One seated game held by `gx-server`: store, `derived`, `Scratch`, program, setup, answers so far, and each seat's waiting lines. | | [17](hld/17-wire-protocol.md) |
| **wire protocol** | The versioned message set between a client and the server, one JSON object per line. | | [17](hld/17-wire-protocol.md) |
| **option** | One legal action of a posed decision as sent to a seat: a stable id (the action code) and a structured description. | | [17](hld/17-wire-protocol.md) |
| **answer** | A seat's reply to a decision: the decision's tag and one option id, or several for a declaration. | | [17](hld/17-wire-protocol.md) |
| **seat token** | The secret issued per seat when a game is created; a connection that shows it acts for that seat. | | [17](hld/17-wire-protocol.md) |
| **table (service)** | A game being set up: format, seats, decks, spectator policy; it becomes a session when every seat holds a checked deck. | | [18](hld/18-production-service.md) |
| **game record** | The pins, setup and every answer and recorded leave of one game, append-only; the system of record. | | [18](hld/18-production-service.md) |
| **version pins** | The protocol version, engine build, program hash and face release a game was played on. | | [18](hld/18-production-service.md) |
| **divergence alarm** | A replay whose event hash differs from the hash the live game recorded. | | [18](hld/18-production-service.md) |
| **seatless view** | What is known to every live seat; what a spectator is sent, behind a delay. | | [18](hld/18-production-service.md) |
| **analytics row** | The measures of one commit on main, counts and kind names only. | | [19](hld/19-analytics.md) |
| **sole kind** | A refusing kind that is the only gap on its cards; its count is the cards one engine gap unlocks. | | [19](hld/19-analytics.md) |
| **card reach** | The pool cards that lower and compile; a measure, not the target. | | [19](hld/19-analytics.md) |
| **ever covered** | Engine source lines executed on at least one measured commit in corpus line coverage. | | [25](hld/25-coverage.md) |
| **lost coverage** | Engine source lines that were previously covered and still exist in the tree, but were not executed on the current commit. | | [25](hld/25-coverage.md) |
| **schema hash** | An encoder schema's FNV-1a 64 digest; a net header carries it. | | [22](hld/22-encoders.md) |
| **row reference** | What a `Row` column of an encoder schema names: the state block its cells index (-1 none), fixed or chosen by a kind column of the same row; hashed with the schema. | a link | [22](hld/22-encoders.md) |
| **seat encoder** | An encoder over one seat's view; may be seated. | | [22](hld/22-encoders.md) |
| **hidden encoder** | An encoder over the whole store; never resolved for a seat. | | [22](hld/22-encoders.md) |
| **option row** | One legal action, encoded against a seat view. | | [22](hld/22-encoders.md) |
| **conformance kit** | The checks every encoder passes, hidden information first. | | [22](hld/22-encoders.md) |

</details>

## Policies and parity

Terms of the bot policy, deterministic seeding, view mode and cross-engine parity docs.

<details>
<summary>Policies and parity terms: 22 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **policy** | A bot implementing `gx_policy::Policy` that answers one decision for one seat from its `SeatView`, `Pending` decision and `Ctx`, returning a legal-list index. | a driver; the engine | [26](hld/26-policies.md), [Bots and policies](policies.md) |
| **baseline policy** | A pinned reference policy in `gx-policy` (`first`, `random`, `replay`, `fixed`, `fixed-commander`, `heuristic`) whose answers serve as a contract and cost yardstick. | an experimental or out-of-tree policy | [26](hld/26-policies.md) |
| **driver** | The outer runner (bench runner, parity driver, server session, scenario runner, search) that owns stores, stepping, seeds, forks, batching and counts and calls a policy. | a policy | [26](hld/26-policies.md) |
| **canonical decision** | An engine-neutral parity decision (`gx-oracle::canon`) holding a seat, kind, purpose and sorted `u64` canonical actions, answered by its sorted index. | an engine-native legal list | [26](hld/26-policies.md), [22](hld/22-encoders.md#built-today-the-rows1-layout) |
| **canon contract** | The cross-engine wording of every canonical decision: its codes, option order, compared records and named gaps, pinned by the conformance fixtures both adapters pass. | an adapter's own mapping | [26](hld/26-policies.md#canonical-decisions) |
| **question shape** | A difference where two engines offer the same legal choices in different words; both adapters normalise it to one canonical form. | a capability gap; a rules disagreement | [26](hld/26-policies.md#classify-every-difference-first) |
| **capability gap** | A difference where one engine or driver cannot reach a legal action in the mode tested; fixed in the driver that lacks it, never hidden by an adapter. | a question shape; a rules disagreement | [26](hld/26-policies.md#classify-every-difference-first) |
| **rules disagreement** | A difference where two engines offer different legal choices for one state; fixed in the wrong engine with CR and corroborating evidence. | a question shape; a capability gap | [26](hld/26-policies.md#classify-every-difference-first) |
| **canonical action** | One `u64` option in a canonical decision (`act:8 \| a:16 \| b:16 \| x:16 \| flags:8`), naming objects by deal id or creation order rather than store slots. | an engine action code | [26](hld/26-policies.md), [22](hld/22-encoders.md#built-today-the-rows1-layout) |
| **deal id** | The `u16` object ref (`16 + seat*128 + pos`) assigned to a card from its seat and position in the shared start file (commanders, hand, then library top first). | a store slot; a CIx | [26](hld/26-policies.md), [22](hld/22-encoders.md#built-today-the-rows1-layout) |
| **bot view** | The canonical record (`gx_oracle::canon::BotView`) a portable bot reads at one canonical decision: sync-point projection, answering seat's hand, castable card facts, current permanent facts and earlier declaration picks. | a seat view; a state blob | [26](hld/26-policies.md), [Bots and policies](policies.md) |
| **card facts** | Printed mana value and card types per deck card (`gx_oracle::canon::CardFacts`), read from the run's facts file and joined by deal id. | deck facts (`gx-prog::card::DeckFacts`); engine `chars` | [26](hld/26-policies.md) |
| **portable heuristic** | The stateless, integer-only bot (`canon-heuristic`, `gx_oracle::canon::canon_heuristic`) that every parity engine runs over a bot view, pinned across Rust and Go by shared golden files. | gaussian's native `heuristic` baseline | [26](hld/26-policies.md), [Bots and policies](policies.md) |
| **parity run** | A four-engine run (gaussian, gorge, dirac, third-party engine) over shared start deals under one canonical policy, compared offline by trace (`parity.py`). | a standalone perf run | [26](hld/26-policies.md), [Bots and policies](policies.md) |
| **first divergence** | The earliest trace line where two engines disagree in a parity game, classified as `start`, `sequence`, `options`, `botview`, `policy`, `projection`, `payment` or `terminal`. | a majority vote | [26](hld/26-policies.md) |
| **agreement depth** | The number (or fraction) of canonical decisions two engines agree on in a parity game before the first divergence. | decision count | [26](hld/26-policies.md) |
| **full view** | `gx_encode::FullView`: the unmasked projection of a store that adds opponents' hands and every library to the seat view's layout, for analysis only. | a seat view | [22](hld/22-encoders.md#built-today-the-rows1-layout) |
| **clairvoyant policy** | A bot implementing `gx_policy::ClairvoyantPolicy` over `&FullView`; never a `Policy`, refused at live server tables and excluded from parity runs. | a fair masked policy | [26](hld/26-policies.md) |
| **view mode** | The runtime driver switch (`ViewMode`: `--view=masked` default, or `--view=clairvoyant`) recorded in every trace header and report; never a Cargo feature. | a compile-time feature flag | [26](hld/26-policies.md), [22](hld/22-encoders.md#built-today-the-rows1-layout) |
| **seat seed** | A seat's per-game seed derived as `game_seed ^ (seat + 1)` (`gx_policy::seed::seat_seed`). | a carried RNG state | [Seeding](seeding.md) |
| **decision seed** | The stateless seed for one decision derived as `splitmix64(seat_seed ^ splitmix64(ordinal))` (`gx_policy::seed::decision_seed`). | a game seed | [Seeding](seeding.md) |
| **domain-separation tag** | A unique 8-byte big-endian ASCII constant (`gx_policy::seed::tag`) mixed into a decision seed so simulation, redeal, chance, tie-break and random streams stay independent. | a salt reused across streams | [Seeding](seeding.md) |

</details>

## Landing

Terms of the landing docs: how a change reaches main (the `pr` check, the sweeper, the 2-hourly gate on main; the merge queue is not in use).

<details>
<summary>Landing terms: 9 rows</summary>

| Term | Meaning | Not | Owner |
|---|---|---|---|
| **gate** | The checks a change passes before it reaches main, run by `tools/gate.sh`. | CI, the build | [23](hld/23-merge-queue.md) |
| **gate group** | One part of the gate that runs as one job: `static`, `lint`, `test`, `bench`. | stage, tier | [23](hld/23-merge-queue.md) |
| **shard (of a gate group)** | One of the K jobs a gate group is split into; the shards are disjoint and cover the group. | slice, part | [23](hld/23-merge-queue.md) |
| **queue batch** | Earlier design, not in use: the pull requests the merge queue would test together on one branch and merge together. | batch (alone, where an event batch could be meant), train | [23](hld/23-merge-queue.md) |
| **pr check** | A pull request's own short run of the gate: `static`, `lint` and the tests of the crates it touches. | precheck, fast gate | [23](hld/23-merge-queue.md) |
| **verdict** | The one status a gate run posts from all its groups: `pr` on a pull request (the 2-hourly run on main posts none; its conclusion is the result). | result, summary check | [23](hld/23-merge-queue.md) |
| **culprit** | Earlier design, not in use: the pull request a split finds to have made a queue batch red. | offender, bad unit | [23](hld/23-merge-queue.md) |
| **intersection (of pull requests)** | Two pull requests intersect when landing one can change the other's result; graded textual, shared file or shared crate. | conflict (alone: that is the textual grade only) | [23](hld/23-merge-queue.md) |
| **runner pool** | The runners one kind of job may use, named by a repository variable. | fleet, runner group | [23](hld/23-merge-queue.md) |

</details>

## Facet catalogue

Every store facet, as named in the write-sets of [03](hld/03-events-journal.md): 41 of 64 in use, and 5 reserved for deferred groups (46).

<details>
<summary>Every store facet: 43 rows</summary>

| Facet | Holds | Owner |
|---|---|---|
| `ZONE` | each slot's zone | [01](hld/01-store-identity-zones.md) |
| `INCARNATION` | each slot's incarnation | [01](hld/01-store-identity-zones.md) |
| `ORDER` | each slot's position in its segment | [01](hld/01-store-identity-zones.md) |
| `LKI` | LKI records | [01](hld/01-store-identity-zones.md) |
| `TIMESTAMP` | CR 613.7 timestamps | [06](hld/06-layers.md) |
| `CONTROLLER` | the controller events set (not the layer-2 result) | [01](hld/01-store-identity-zones.md) |
| `CONTROL_SINCE` | the turn an object came under its controller (CR 302.6) | [10](hld/10-combat.md) |
| `KNOWN` | known masks | [01](hld/01-store-identity-zones.md) |
| `TAPPED` | tapped bits | [01](hld/01-store-identity-zones.md) |
| `PHASING` | phased-out bits | [01](hld/01-store-identity-zones.md) |
| `FACE_DOWN` | face-down bits | [11](hld/11-copy-faces.md) |
| `CHARS_BASE` | card, face state, copy value and patches: the `chars` input | [11](hld/11-copy-faces.md) |
| `COUNTERS` | counter cells and the counter spill pool | [01](hld/01-store-identity-zones.md) |
| `SEAT_COUNTERS` | poison, rad, energy | [13](hld/13-multiplayer.md) |
| `DAMAGE` | marked damage | [01](hld/01-store-identity-zones.md) |
| `DEATHTOUCHED` | damaged-by-deathtouch flag (CR 704.5h) | [09](hld/09-sba.md) |
| `ATTACH` | what each object is attached to | [01](hld/01-store-identity-zones.md) |
| `DESIGNATION` | designations on objects and seats | [03](hld/03-events-journal.md) |
| `PILE` | piles | [11](hld/11-copy-faces.md) |
| `LIFE` | life totals | [13](hld/13-multiplayer.md) |
| `LIFE_TALLY`, `DRAW_TALLY`, `CAST_TALLY`, `TALLY` | this-turn counts: life, draws, casts (and commander casts), the rest | [03](hld/03-events-journal.md) |
| `ACT_LOG` | activations this turn | [05](hld/05-cast-resolve.md) |
| `HISTORY` | notifications and per-object history (attacked, stored dice) | [03](hld/03-events-journal.md) |
| `POOL` | mana pools | [05](hld/05-cast-resolve.md) |
| `STACK` | stack objects: routine, modes, targets | [05](hld/05-cast-resolve.md) |
| `CONTROL` | the control stack and the current decision | [04](hld/04-control-stack.md) |
| `TURN` | turn number, active seat, step | [04](hld/04-control-stack.md) |
| `TURN_PLAN` | the turn plan | [04](hld/04-control-stack.md) |
| `COMBAT` | the combat header, combatant rows, attacking and blocking bits | [10](hld/10-combat.md) |
| `CE` | CeRecords and locked sets | [06](hld/06-layers.md) |
| `SHIELDS` | shields | [07](hld/07-replacement.md) |
| `DELAYED` | delayed records | [08](hld/08-triggers.md) |
| `PENDING` | the pending area and trigger records | [08](hld/08-triggers.md) |
| `LINK` | linked-ability records | [05](hld/05-cast-resolve.md) |
| `RNG` | the random source's position | [03](hld/03-events-journal.md) |
| `SEAT_STATUS` | in, left, lost, won per seat | [13](hld/13-multiplayer.md) |
| `CMDR_DAMAGE` | the commander damage matrix | [13](hld/13-multiplayer.md) |
| `GAME` | game over and restart | [04](hld/04-control-stack.md) |
| `OWNER` | each slot's owner; the signature's owner byte reads it (reserved writer `OwnerChange`) | [01](hld/01-store-identity-zones.md), [15](hld/15-everything-in.md) |
| `STICKERS` | the sticker pool (reserved) | [15](hld/15-everything-in.md) |
| `TEAM` | the seat reserve's team, range and modifier bytes and the header's options (reserved) | [15](hld/15-everything-in.md) |
| `MARKERS` | the header's turn markers and removal mask (reserved) | [15](hld/15-everything-in.md) |
| `NEST` | the header's nest depth and the `Subgame` frame's result (reserved) | [15](hld/15-everything-in.md) |
| `SEAT_MARKS` | seat flags only the state-based pass reads: drew from an empty library (CR 704.5b), commander pending return (CR 903.9a, 704.6d) | [09](hld/09-sba.md), [13](hld/13-multiplayer.md) |

</details>

## Chars fields

Outputs of the layer walk in `derived`, read through `chars_reads`, versioned by
view generations; never written by an event ([D12](hld/00-decisions.md)). Owner: [06](hld/06-layers.md).

<details>
<summary>Full numbers: chars fields, 10 rows</summary>

| Field | Holds |
|---|---|
| `CHARS_COPY` | copiable values after layer 1, mana cost included |
| `CHARS_NAME` | name |
| `CHARS_TEXT` | the text map after layer 3 |
| `CHARS_TYPES` | card types and supertypes |
| `CHARS_SUBTYPES` | subtypes (4 inline plus a changeling flag; more spill) |
| `CHARS_COLORS` | colours |
| `CHARS_ABILITIES` | abilities after layer 6, spill pool included |
| `CHARS_PT` | power and toughness after layer 7 |
| `CHARS_CONTROLLER` | the layer-2 controller filters read |
| `CHARS_RULES` | rules effects that are not the four flags-byte rule bits (the signature's spare byte) |

</details>

## Frames

From the frame table in [04](hld/04-control-stack.md); sizes are there.

<details>
<summary>Full numbers: frames, 14 rows</summary>

| Frame | Does | Decides | Module |
|---|---|---|---|
| `Game` | start, mulligans, loop ring | mulligans | `control::game` |
| `Turn` | turn number, active seat | no | `control::turn` |
| `Step` | step, phase, cleanup repeat | no | `control::step` |
| `Priority` | pass counter, live seats | yes | `control::priority` |
| `Cast` | casting, undo mark, cost plan | via `Choose` | `control::cast` |
| `Activate` | activating, as `Cast` | via `Choose` | `control::activate` |
| `Resolve` | object, routine, 8 registers, a set tail of k set registers (planned) | via `Choose` | `control::resolve` |
| `Choose` | one player choice | yes | `control::choose` |
| `TriggerOrder` | putting pending triggers on the stack | yes | `control::trigger` |
| `Sba` | one round of SBA actions | via `Choose` | `control::sba` |
| `Replace` | proposed event, applied and candidate sets | via `Choose` | `control::replace` |
| `DeclareAttackers` | one attacker per action | yes | `control::combat` |
| `DeclareBlockers` | one blocker per action, per defending seat | yes | `control::combat` |
| `CombatDamage` | assignment, first strike or regular | via `Choose` | `control::combat` |

</details>

## Event kinds

The catalogue in [03](hld/03-events-journal.md), by event group: 82 kinds below ordinal 96 (measured at 43dd21fb), ordinals 66 to 69, 71 to 75, 77 to 79 and 94 to 95 free, 96 to 103 reserved for deferred groups, 104 to 127 free.

<details>
<summary>Event kinds by group: 16 rows</summary>

| Event group | Kinds |
|---|---|
| zone | `ZoneMove`, `Draw`, `Shuffle`, `LibraryOrder`, `Reveal`, `LookAt`, `Conceal`, `LibraryRandomBottom` |
| status | `Tap`, `Untap`, `PhaseOut`, `PhaseIn`, `TurnFaceUp`, `TurnFaceDown`, `SetFace`, `Attach`, `Unattach`, `ControlChange`, `Designate`, `Undesignate` |
| counter | `AddCounters`, `RemoveCounters` |
| life | `GainLife`, `LoseLife` |
| damage | `MarkDamage`, `ClearDamage`, `DamageDealt`, `DeathtouchSeen` |
| mana | `AddMana`, `SpendMana`, `EmptyPool` |
| stack | `PushSpell`, `PushAbility`, `PopStack`, `CastCommitted`, `StackWord`, `CopyStack` |
| choice | `ChoiceMade`, `SetDecision` |
| control | `FramePush`, `FramePop`, `FrameSet`, `SbaChecked`, `EmptyBatch`, `MarkOpen`, `MarkClose`, `SaveLine` |
| turn | `TurnBegin`, `StepBegin`, `StepEnd`, `PriorityTo`, `AddTurn`, `AddStep`, `SkipNext`, `DropTurn` |
| combat | `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`, `CombatSnap`, `ReselectAttack` |
| effect | `CeAdd`, `CeEnd`, `ShieldUse`, `DelayedAdd`, `DelayedEnd`, `TriggerPend`, `TriggerPut`, `LinkSet`, `LinkClear`, `ShieldEnd`, `PendingLki`, `ShieldAdd`, `TargetLki`, `GroupLki`, `SourceLki` |
| random | `Chance` |
| game | `SeatLeaves`, `GameOver`, `Restart`, `GameSetup`, `TailOwed` |
| history | `Tally`, `Act` |
| deferred (reserved, 96 to 103) | `StickerPut`, `StickerRemove`, `OwnerChange`, `SeatSetup`, `SubgameBegin`, `SubgameEnd`, `MarkerPass`, `MarkerDrop` |

</details>

`ZoneMove` causes: `Effect`, `Destroy`, `Sacrifice`, `Exile`, `Discard`,
`Mill`, `Counter`, `Resolve`, `Play`, `Cost`, `Sba`, `Leave`, `Create`,
`Cease`, `Meld`. There are no compensating events (`CastReversed` is gone).

## Retired words

Words the docs used for a concept that has one name above. A doc using the
left column is wrong.

<details>
<summary>Retired words and their replacements: 36 rows</summary>

| Retired | Use |
|---|---|
| mark (a status bit), `MARKS` | designation, `DESIGNATION` |
| mark dirty | set dirty |
| undo log, cast undo log | undo mark |
| chance value | random result |
| batch (of events) | event batch |
| link id, link record, linked record | linked-ability id, linked-ability record |
| link (zone segment) | insert, remove |
| trigger mark, delayed row, delayed entry | trigger record, delayed record |
| zone gate | zone mask |
| class (of a replacement) | replacement class |
| family (of events, of SBAs) | event group, SBA check |
| stage (of layers) | layer, sublayer |
| counter pool | counter spill pool |
| pool (memory) | memory pool |
| `CardDef` | card definition |
| trivial object | none: every slot has a `chars` entry ([D9](hld/00-decisions.md)) |
| `CastReversed` | none: roll back to the undo mark |
| `PHASED` | `PHASING` |
| `FACE`, `PATCH` | `CHARS_BASE` |
| `DAY_NIGHT`, `SPEED`, `COMMANDER`, `PROTECTOR` | `DESIGNATION` |
| `STATUS` | `TAPPED`, `PHASING`, `FACE_DOWN` |
| `TARGETS` | `STACK` |
| mark record, undo mark record | **undo mark** (16 bytes, `03-mark.toml`); `UndoRec` is one event row inside the mark buffer |
| out-of-scope (mechanism) | `deferred` |
| moving the mark past a mana ability | rollback re-emits the keep records |
| `CMD_DAMAGE` | `CMDR_DAMAGE` |
| `CMD_CASTS` | `CAST_TALLY` |
| `SEAT_LEFT`, `SEATS` | `SEAT_STATUS` |
| `POISON` | `SEAT_COUNTERS` |
| `SUMMONING` | `CONTROL_SINCE` |
| `STORED_ROLLS` | `HISTORY` |
| `DREW_FROM_EMPTY`, `DRAW_EMPTY` | `SEAT_MARKS` (the drew-from-empty flag, CR 704.5b); `Draw` also writes `DRAW_TALLY` |
| `CHARS_SUPERTYPES` | `CHARS_TYPES` |
| `CHARS_COST` | `CHARS_COPY` |
| `REPL_INDEX`, `TRIG_INDEX`, `SBA_CAND` (as facets) | the views `repl_index`, `trig_index`, `sba_cand` |
| `gx-core::store`, `zone`, `event`, `journal`, `rng` | `gx-state::store`, `zone`, `event`, `journal`, `rng` |

</details>

## The same idea in each engine

Concepts gaussian keeps and where the reference engines hold them. The columns
are pinned source; `tools/spike/refs.py` gives line-level links per rule.

<details>
<summary>Full numbers: the same idea in each engine, 11 rows</summary>

| gaussian | gorge | Forge | XMage | phase.rs |
|---|---|---|---|---|
| store | [`state.Game`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go) | `Game` + `GameState` objects | [`GameState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java) | `GameState` ([types/game_state.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs)) |
| event, `emit` | [`events.Apply`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply.go#L155) | none: direct mutation | none: direct mutation, `GameEvent` for triggers | none: direct mutation |
| control stack, frame | Go call stack plus pending asks | Java call stack, [`PhaseHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java) | Java call stack, [`Turn`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java) | `WaitingFor` ([types/game_state.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201)) |
| `chars` view (CR 613) | [`chars.Compute`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/derive.go) | [`GameAction.checkStaticAbilities`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1076) | [`ContinuousEffects.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L973) | [game/layers.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs) |
| `repl_index` | engine/rules replacement | [`ReplacementHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementHandler.java) | [`ReplacementEffect`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ReplacementEffect.java) in `ContinuousEffects` | [game/replacement.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs) |
| `trig_index` | engine/rules/trigmatch | [`TriggerHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java) | [`TriggeredAbilities`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java) | [game/trigger_index.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs) |
| `Sba` frame, checks | engine/rules SBA | [`GameAction.checkStateEffects`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1400) | [`GameImpl.checkStateBasedActions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2389) | [game/sba.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs) |
| stack zone | engine/state stack | [`MagicStack`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java) | [`SpellStack`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/stack/SpellStack.java) | [game/stack.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/stack.rs) |
| routine, op | `effects` package, IR handlers | `AbilityEffect` per [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java) | `OneShotEffect` subclasses | game/effects/ |
| watcher-style history | event log reads | card-level remembered state | [`Watcher`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/Watcher.java) | per-feature state |
| fork | `state.Game` clone | `GameSnapshot` | `GameState.copy()` | `GameState` `Clone` |

</details>
