# CR 707 Copying Objects

A copy effect is a layer 1a entry whose value is a 4-byte `CopyVal` snapshot of
the original's copiable values, with copy exceptions as a chained patch; tokens
and spell copies carry the same `CopyVal` as their base. Copies of spells and
abilities are new stack objects made by `memcpy` of the stack record.
Mechanism: [copies, faces and merged permanents](../hld/11-copy-faces.md),
[continuous effects and layers](../hld/06-layers.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 707 | Group title | none | `definition` | none |
| 707.1 | Becoming a copy, token copies, spell and ability copies | `gx-core::exec` copy ops | `op` | follows; gx follows |
| 707.2 | A copy takes the copiable values (defense among them); a copy of a spell also takes the choices made (reworded at the 2026-11-06 pin) | `gx-view::chars` layer 1a `CopyVal`; stack record choices copied | `view` | follows; gx partial (707.2 partial) |
| 707.2a | Colour and abilities come with the copied values, not as a separate copy | `gx-view::chars` colour derived from copied cost and indicator | `view` | follows; gx partial (707.2a partial) |
| 707.2b | Later changes to the original's copiable values do not reach the copy | `gx-state::event` `CeAdd` stores the snapshot | `event` | follows; gx follows |
| 707.2c | A copy effect from a static takes its values when it applies | `gx-view::chars` snapshot taken as the static's entry applies each walk | `view` | unknown: not located; gx not-impl: no copy-from-static layer-1 snapshot found (the copy layer is dropped, see 616.1c) |
| 707.3 | The copy's values are the copied information as modified by its status; copies of a copy see the same | `gx-view::chars` `CopyVal` with patch chain | `view` | follows; gx follows |
| 707.4 | A permanent that copies something else changes values without changing zone | `gx-state::event` `CeAdd` layer 1a on the same ObjRef | `event` | follows; gx follows: gx-front `lower/lanes/core_copy.rs` lowers "becomes a copy of" for real cards (oracle ids 6a84eda1-7e72-4b5a-849f-b6e177565aeb, 026b7221-0caf-4c8b-8c1b-e7de836797b7), gx-compile `layout/copy.rs` emits the layer-1a part; scenarios a-permanent-that-becomes-a-copy-triggers-no-enters-ability, a-permanent-that-becomes-a-copy-keeps-its-noncopy-effects |
| 707.5 | Entering "as a copy" means it is a copy as it enters | `gx-core::replace` enters-as-copy replacement sets the base before `ZoneMove` | `index` | follows; gx follows: 16 scenarios cite it (a-card-that-enters-as-a-copy-of-an-aura-is-attached-as-it-enters among them), and wrong engines kill it |
| 707.6 | Choices made for the original are not copied; as-enters choices are made again | `gx-core::control::choose` as-enters choice for the copy | `decision` | follows; gx follows |
| 707.7 | Copied linked abilities stay linked on the copy | `gx-compile::routine` links by ability index within a face | `compile` | partial: links per host object; gx follows: scenario a-copy-of-a-linked-ability-stays-linked-on-the-copy, and a wrong engine that unlinks the copy kills it |
| 707.8 | Copying a double-faced or melded permanent uses the face currently up (meld now cited as its own group, 713) | `gx-view::chars` snapshot names the face up | `view` | follows; gx follows (1 scn): `scenarios/707/a-token-copy-of-a-flipped-face-takes-the-face-up.scn` |
| 707.8a | A token copy of a double-faced object is double-faced too | `gx-core::exec` token base keeps the card and face | `op` | follows; gx follows (1 scn): `scenarios/707/a-token-copy-of-a-flipped-face-takes-the-face-up.scn` |
| 707.9 | Copy effects may carry modifications or exceptions | `gx-state::store` patch pool | `table` | follows; gx partial (707.9 partial until 707.9c, 707.9e and 707.9g follow): scenario a-copy-effect-with-several-exceptions-gives-the-copy-all-of-them, killed by a wrong engine that applies none of a copy effect's exceptions |
| 707.9a | An ability gained in the copying is part of the copiable values | patch kind "abilities" | `table` | partial: limited kinds; gx partial: scenario a-keyword-a-copy-gained-is-copied-again is killed by a wrong engine that loses the keyword on a second copy; the other kinds have no proof |
| 707.9b | A modified characteristic becomes part of the copiable values | patch pool, `gx-state::emit::patch`; applied in spec 55 | `table` | partial: size, colours, added subtypes and types, removed supertypes and plain keywords (types replaced, a name and other abilities refuse); gx follows: `CopyVal` patch chain carries exception characteristics (scenarios a-copy-of-a-copy-keeps-its-exception-values, a-token-copy-with-an-added-type-is-a-creature-and-keeps-its-ability, two-token-copies-that-are-not-legendary-both-stay); an object entering as a copy is read with them, through `act::entering::grant::Entering::face` and `chars::values_patched` (scenarios a-real-artifact-that-enters-as-a-copy-of-a-made-creature-enters-tapped, a-real-artifact-that-enters-as-a-copy-of-a-copy-of-a-made-creature-enters-tapped); a token's own staged patch is not read before it is written |
| 707.9c, 707.9d | Exceptions that keep original values, including CDAs tied to them | patch kind "keep", which drops the copied CDA for that characteristic | `table` | follows; gx not-impl: no scenario cites them |
| 707.9e | Additional effects that ride with a copy replacement | `gx-core::replace` rider routine after the copy is set | `index` | partial: no check for a later copy; gx not-impl: no scenario cites it |
| 707.9f | Conditional exceptions judged on the copy's values | `gx-view::chars` `add_values`: the `IF_CREATURE` flag of a copy-exception template gates its keywords on the copy's types after the effect's own type exception is applied | `view` | partial; gx follows for a token copy: scenarios a-conditional-copy-exception-judges-the-copy-not-the-animated-original and a-conditional-copy-exception-counts-the-type-the-same-effect-adds, each killed by its own wrong engine. Not for a permanent that enters as or becomes a copy: no such exception lowers (`shape:enter copy exceptions`, `CopyException::*`), so no real card proves it yet |
| 707.9g | Copy replacements linked to triggers in the same paragraph | `gx-compile::routine` link the replacement and trigger (603.11) | `compile` | unknown: not located; gx not-impl: no linking of copy replacement to triggers in one paragraph |
| 707.10 | Copying a spell or ability puts a copy on the stack; it is not cast or activated | `gx-core::exec` `COPY_STACK_OBJECT` | `op` | follows; gx partial (707.10 partial): a spell that left the stack before an ability copied it is copied as it last was, from the image its event group's LKI row keeps (X, flags, routine, cast-as mode, choices and targets; CR 608.2h), when the program has a copy routine; `COPY_STACK_OBJECT_SAME` makes a copy that keeps its targets and asks nothing; real cards lower and compile for targets, self, triggering spells (`EventSubject`), same-target copies (`NewTargets::Same`), and counted copy expressions (scenarios a-copy-that-keeps-its-targets-asks-nothing, a-spell-that-left-the-stack-is-copied-as-it-last-was, two-copy-triggers-copy-the-same-departed-spell-twice, a-copy-of-a-departed-spell-has-the-targets-it-last-had, a-real-cast-trigger-copies-permanent-and-targeted-spells-unchanged, a-real-delayed-copy-trigger-copies-a-countered-spell, a-real-delayed-trigger-copies-once-per-commander-cast) |
| 707.10a | Spell copies outside the stack, and card copies outside the stack or battlefield, cease to exist | `gx-core::control::sba` (704.5d) | `check` | follows; gx follows (2 scn): `scenarios/704/a-spell-copy-ceases-off-the-stack.scn` |
| 707.10b | An ability copy has the original's source | `gx-core::exec` copy keeps the source ObjRef | `op` | follows; gx follows: scenario a-copy-of-an-ability-has-the-same-source, and a wrong engine that drops the source kills it |
| 707.10c | The copy's controller may choose new targets | `gx-core::control::choose` new-targets decision during the copying resolution, posed to the copy's controller, who need not be the player resolving (`control::resolve::begin_cast`); `gx-core::exec` `restart_copy` (`copy_stack.rs`); a copy over a word "target" of several places opens its new-targets frame when a place can take a spare legal target, though the word has fewer legal targets than places, and a place whose target is gone is kept unasked when no later place could replace it (`modes::feasible_copy`, `joint::distinct_words`, `resolving::place_must_keep`, #6521; `scenarios/707/a-real-copy-of-a-two-target-spell-whose-targets-are-gone-takes-a-spare-creature.scn`, `scenarios/707/a-real-copy-of-a-six-target-spell-with-gone-targets-takes-a-spare-creature.scn`, `scenarios/707/a-real-copys-place-keeps-a-gone-target-no-later-place-could-replace.scn`); a second word "another target" may keep its illegal target, and a place of one word whose earlier place took its object may not (`joint::filter_word`, `resolving::list_keeping`, #6534; `scenarios/707/a-real-copys-another-target-may-keep-the-creature-the-first-target-took.scn`, `scenarios/707/a-real-copys-second-place-may-not-keep-the-creature-its-first-place-took.scn`, `scenarios/707/a-real-copys-filter-place-keeps-a-gone-target-the-other-place-still-needs.scn`) | `decision` | follows: a target no longer legal cannot be kept; gx follows |
| 707.10d | A copy for each player or object the original could target | `COPY_STACK_OBJECT_TO` in a loop over the set; the `Resolve` frame tests each object with `target::legal_from` and an illegal one gets no copy | `op` | follows for an object set; gx follows for an object set (`ORDER_COPIES` has the controller order two or more copies with the `TriggerOrder` decision, `control::resolve::copy_order`; scenarios a-real-cast-trigger-copies-a-spell-for-each-other-creature-it-could-target, a-real-cast-trigger-copies-go-on-the-stack-in-the-order-their-controller-chooses); players and "the sole target of" not-impl |
| 707.10e | A copy with a specified new target | `COPY_STACK_OBJECT_TO` writes the one object into each target of the copy, with no choice (a-real-cast-trigger-copy-targets-the-named-creature-without-asking) | `op` | follows for one object; gx follows (the copy's controller is the ability's) |
| 707.10f | A permanent spell copy becomes a token as it resolves | `gx-core::control::resolve` (608.3f) | `frame` | follows; gx follows (4 scn): `scenarios/608/a-permanent-spell-copy-enters-as-a-token-permanent.scn` |
| 707.10g | A copy of a double-faced permanent spell is double-faced | `gx-core::exec` copy keeps the card and face | `op` | follows; gx follows |
| 707.11 | Effects that refer to a permanent by name keep tracking it | `gx-compile::routine` self-reference by ObjRef, never by name | `compile` | follows; gx not-impl: no scenario cites it |
| 707.12, 707.12a | Casting a copy follows casting rules; each of several copies chosen separately | none built: no effect casts a copy of a card (`gx-core::exec::sets` marks the copy cast unbuilt) | `frame` | partial: copy made in a holding zone; gx unbuilt: no effect casts a copy of a card |
| 707.13 | Copy of a card defined by name | `gx-core::exec` token base from the program's card by name | `op` | not-impl; gx not-impl: no scenario cites it |
| 707.14 | Note a card's name in a graveyard, create a copy later | `gx-core::exec` stores the card id in a `CeRecord` register | `op` | unknown; gx not-impl: no card-name note stored for a later copy |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Object` copied face](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L820) | follows 22 of 34, partial 7, not-impl 1, unknown 3 | A copy reads a by-value snapshot of the source face; exceptions cover a fixed set of kinds; 707.13 not implemented. |
| Forge | [`Card.addCloneState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4243), [`copyCopiableCharacteristics`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardCopyService.java#L140) | 707.2b, 707.4 correct; others not established | Copy effects push a clone state keyed by timestamp onto the same card, so the latest copy wins and the object does not change zone. |
| XMage | [`CopyEffect.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/CopyEffect.java#L89) | 707.2, 707.2b correct; 707.9 not established | The effect keeps its own copy of the source taken at start and writes name, colour, cost, types and abilities at layer 1a after every reset. |
| phase.rs | [`become_copy::resolve`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/effects/become_copy.rs#L20) | not established | Copy values are read once through one authority, with last known values when the source has left; installed as a layer-1 modification. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Copy a creature, then pump the original: copy unchanged | 707.2b |
| Copy a copy that gained flying as an exception: second copy has flying | 707.9a, 707.3 |
| Copy with "except it isn't legendary" of a legendary creature with a CDA | 707.9b, 707.9d |
| Copy a spell and choose new targets; the copy is not cast (no cast trigger) | 707.10, 707.10c |
| Copy a permanent spell: resolves as a token | 707.10f |
| A real card copies a target spell, or the spell it is, and its copy's controller (the card's, or another player it names) chooses the new target; the copy is not cast (`scenarios/707/a-real-spell-copy-*.scn`) | 707.10, 707.10c, 112.2 |
| Token copy of a transformed permanent can transform back | 707.8, 707.8a |

</details>
