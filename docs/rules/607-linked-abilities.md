# CR 607 Linked Abilities

Compile gives every pair of linked abilities a **linked-ability id** in the card
definition; at run time each pair on each object has a **linked-ability record** in the
store, keyed by the object's ObjRef and a linked-ability instance id. The writing
ability stores a value (a choice, a note, a paid amount, an exile set) and the
reading ability looks it up by the same key. gorge keeps one chosen value per
object, which is where 8 of its 9 partial or deviating 607 rows come from;
keying by the pair makes those cases separate by construction. Mechanism:
[casting, activating and resolving](../hld/05-cast-resolve.md#data). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 607 from card definition to incarnation bump: 7 boxes, coloured steps, decisions and stores.](img/607-linked-abilities-1.svg)

In the card definition, ability 2 writes linked-ability id 7 and ability 3 reads
it. A record holds the owner ObjRef, the instance and a value; a value may name an
exile set, the ObjRefs a `ZoneMove` tagged as exiled with ability 2. When the owner
changes zone its incarnation bumps and the record's key goes stale.

The instance id is the printed pair (linked-ability id) for printed abilities and the
granting effect's id for a pair gained together (607.5); a gained ability
whose partner was not gained with it has no record and reads "undefined"
(607.5a). Copying an object's copiable values (layer 1) never copies records.
An exile-set member whose incarnation has moved on is no longer "exiled with"
it (CR 400.7).

| Facet | Read | Written |
|---|---|---|
| `LINK` | the reading ability's ops | `LinkSet`, `LinkClear` |
| `ZONE` of exile-set members | the reading ability | `ZoneMove` |

Cost per transition: a lookup is a scan of at most 128 records of 8 bytes;
exile sets share a 256-entry ObjRef pool. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 607 | Group title | none | `definition` | none |
| 607.1 | Two printed abilities where one acts and the other refers to it | `gx-compile::layout` linked-ability ids; `gx-state::store` linked-ability records | `compile` | partial: links per object, not per pair; `gx-compile::routine::linked` compiles a set read of the exiled-with cards (`LINKED_SET`) and the `LINK` after an exile on a face that reads one, from hand-built IR; the front lowers the set of the cards exiled with the source (`ObjectFilter::ExiledWith(Source)` read out of exile) to link 0 in `lower::lanes::core_link`; the per-object test and the linking ability's own id are left (#1940) |
| 607.1a | A granted ability printed inside the granting ability counts as printed | `gx-compile::layout` linked-ability id spans the granted ability | `compile` | unknown: not audited; gx n/a: definition of what counts as printed for linking |
| 607.1b | Both faces of a nonmodal double-faced object count | `gx-compile::layout` linked-ability id shared across faces | `compile` | unknown: not audited; gx n/a: definition covering both faces of a double-faced object |
| 607.1c | An ability can be linked to itself | `gx-compile::layout` same ability writes and reads | `compile` | unknown: not audited; gx n/a: definition allowing an ability to link to itself |
| 607.1d | Linked across a permanent and the token or emblem it made | `gx-state::store` linked-ability record keyed on the creator, read by the made object | `table` | unknown: not audited; gx n/a: definition of links across a permanent and its token or emblem |
| 607.2 | Kinds of linked abilities | `gx-core::chosen` marks; `gx-prog::filter` atoms `CHOSEN_TYPE` and `CHOSEN_COLOUR`; `gx-view::chars::chosen` (layer 4); lowered by `gx-front::lower::enter` (the entry choice, `Entry::choose`, and the `Chosen` filter leaf), `gx-front::lower::cda` (`ChosenType`) and `gx-front::lower::mana` (`Chosen` mana), compiled by `gx-compile::enter`, `filter`, `cda` (tests `chosen_value`; a grant over the chosen type refuses `engine:entry grant chosen`); a creature type chosen as a spell or ability resolves (608.2d; `Effect::ChooseCreatureType`, lowered by `gx-front::lower::choose_value`, compiled by `gx-compile::routine::choose_type` to `CHOOSE_VALUE rD, #CHOICE_TYPE`, or `#CHOICE_TYPE_EXCEPT` where one type is not offered) is kept on the resolving object as its chosen type by `gx-core::control::choose::chosen`, which the routine's later filters read before the source's own (`gx-core::chosen::fill_resolving`; scenarios `a-real-spell-destroys-the-creature-type-chosen-as-it-resolves`, `a-real-ability-reads-the-creature-type-chosen-after-its-source-left`) | `table` | n/a |
| 607.2a | Exile cards, then refer to "the exiled cards" | exile set in a linked-ability record, read into a set register by the `LINKED_SET` op (`gx-core::exec::linked`); the exile of a target, of objects chosen as the ability resolves and of an optional single-object payment each write it, on a face that reads it (`gx-compile::routine::linked`; `a-real-land-exiled-by-a-choice-returns-when-the-permanent-leaves`, wrong compile `ChosenExileUnlinked`; `a-real-creature-exiled-to-pay-returns-when-the-permanent-leaves`, wrong compile `PaidExileUnlinked`); a card hidden face down by `HIDEAWAY` keeps its own row beside earlier ones, and "play the cards exiled with it" marks each with `PERMIT` (`Library::MayPlayLinked`, `each-card-a-real-relic-hid-is-playable-when-it-opens`, mutant `HideawayLinkReplaced`); "a copy of a card exiled with it" is a pick among them (`gx-front::lower::lanes::m1p_copytok`, mutant `CopyOfAnyExiledCard`); a static reads the last card exiled with its source through `gx-view::ce::linked` (`a-linked-exile-gives-its-size-and-types-to-the-exiler`, `the-last-card-exiled-with-it-wins`); "a card exiled with this" is one pick list over that set (`gx-compile::routine::put_from_hand`, `CHOOSE_HAND` set mode), so a card another source exiled is not offered (`a-real-pick-among-cards-exiled-with-this-offers-only-its-own`, engine point `LinkedSetEveryExiled`); a count, a target or a condition over "cards exiled with this" asks each card by the filter atom `EXILED_WITH` (`gx-core::facts`, the same rows as `LINKED_SET`; `gx-core/tests/exiled_with_filter.rs`, scenarios `a-real-artifact-copies-only-a-creature-card-exiled-with-it` and those of `ExiledWithAny`), and a face with no instruction that writes the link, or one that exiles to pay, refuses; the row of an exiler that left stays while its card is in exile, as its ability may be on the stack (CR 113.7a, `two-exilers-that-die-at-once-each-return-the-card-they-exiled`, engine point `LinksOfAGoneExilerFreed`); a ban on casting spells with the name of the exiled card asks the same rows (`gx-core::control::cast::ban`, `a-real-ban-on-the-exiled-cards-name-ends-as-the-card-leaves-exile`, engine point `CastBanNamesAllExile`) | `table` | follows; gx follows |
| 607.2b | A replacement exiles cards, another ability refers to them | none built: no replacement writes a linked exile set; `LINK` records only cards a resolving instruction exiled, and the madness mark `replace::rider` stages is internal | `table` | unknown: not audited; gx unbuilt: a replacement's exiled cards are not linked to an "exiled with" ability (rules sub-orch run 38) |
| 607.2c | Put objects onto the battlefield, then refer to them | tokens "created with" an object: on a face with an ability that asks for them, `gx-compile::routine::created` links each token a creation made (`LINK` under `CREATED_WITH`, 0x7FC4), and the filter atom `EXILED_WITH` with that link reads the rows through `gx-view::ce::linked::card_of`; the row goes with the token, or once its creator is gone and nothing waiting asks (`gx-core::control::links`) | `table` | partial: a trigger on such a token refuses by name (its row leaves with it), and nothing reads what an ability put onto the battlefield that is no token; scenarios two-real-creatures-of-a-kind-each-exile-only-the-tokens-they-created, a-real-creature-exiles-both-tokens-it-created-where-one-is-doubled, a-real-enchantment-destroys-forty-tokens-it-created-and-no-other, each killed by a wrong engine |
| 607.2d | "Choose a value" and the ability that refers to it | `gx-core::chosen` mark read by the `CHOSEN_TYPE` and `CHOSEN_COLOUR` atoms, by `SOURCE_NAME` for a card name (scenario a-real-name-chosen-on-entry-is-read-by-the-cast-trigger) and by the chosen mana; lowered by `gx-front::lower::enter` (`Entry::choose`, the `Chosen` filter leaf) and `gx-front::lower::mana`; scenarios a-lord-pumps-only-the-chosen-type and mana-of-the-chosen-colour, wrong engines `ChosenAtomIgnoresMark` and `ChosenManaColourless`; an ability on the stack keeps the choice made for it when its source becomes a copy or leaves (`gx-core::chosen::marks_resolving`, scenario a-real-ability-activated-before-its-source-became-a-copy-reads-its-choice) | `table` | partial: one value per object |
| 607.2e | Noted information and the ability that refers to it | linked-ability record value | `table` | partial: one value per object; gx not-impl: no scenario cites it |
| 607.2f | A choice between words and the ability that uses it | `gx-core::chosen` word mark (`CHOSEN_WORD`, the index in the face's choice; `gx-core::act::entering::chosen` stages it, `gx-core::control::choose` asks it); lowered by `gx-front::lower::lanes::core_word` (`Choose::Word`), compiled by `gx-compile::enter` (`Entry::choose`, `gx-prog::chosen`) | `table` | partial: one value per object |
| 607.2g | A cost paid on entering and the ability that refers to it | linked-ability record value set by the entering replacement | `table` | partial: one value per object; gx not-impl: no scenario cites it |
| 607.2h | A static and triggered abilities in one paragraph | `gx-compile::routine::linked::paragraph`: one link id per paragraph, from `Card::paragraphs` (CR 603.11) | `compile` | follows: built, proven at compile only (`gx-compile/tests/paragraph_link.rs`); gx partial (no scenario: `gx-core::control::resolve::linked` reads link rows by id and the 607.2a scenarios prove that) |
| 607.2i | An additional cost and the ability that refers to it | linked-ability record set at `Cast` stage 8 by `gx-core::control::cast` (the kick bits of the spell's `cast_flags`, read by an `if-kicked` condition) | `table` | follows; gx follows: `gx-front::lower::mech` `Kicker` and `gx-front::lower::flow` `ObjectState::Kicked`, `ObjectFilter::KickedWith`; scenarios an-if-kicked-ability-reads-whether-the-cost-was-declared, each-kicker-is-read-by-the-ability-that-names-it |
| 607.2j | A variable additional cost and the ability that refers to it | linked-ability record amount set at `Cast` stage 8 by `gx-core::control::cast` (the multikicker count in the spell's `cast_flags`, read as `Value::Kicks`) | `table` | follows; gx follows: `gx-front::lower::mech` `Multikicker` and `gx-front::lower::arith` `Expr::TimesKicked`; scenarios a-multikicker-ability-reads-the-count-chosen-as-cast |
| 607.2k | Champion's two abilities | `gx-compile::keyword` expands champion with one linked-ability id | `compile` | unknown: not audited; gx not-impl: no Champion keyword linking found |
| 607.2m | Anchor words link to the choosing ability | `gx-front::lower::lanes::core_word` (`Ability::Anchored`, the word's index in its own face's choice), `gx-compile::anchor` (a trigger-time condition, never an intervening "if", CR 603.4), read by `gx-core::trigger::cond` (`cond::CHOSEN_WORD`); an anchored "triggers an additional time" keeps the word in its own row (`gx-prog::again`); another word-anchored static refuses `shape:anchor word on Static` | `table` | partial: one value per object |
| 607.2n | Cards exiled before the game, referred to later | exile set written by `control::game` at start | `table` | unknown: not audited; gx not-impl: no link to cards exiled before the game |
| 607.2p | A choice for a characteristic-defining ability | linked-ability record value read by `gx-view::chars` | `view` | partial: one value per object; gx not-impl: no scenario cites it |
| 607.2q | Cards exiled while paying a cast cost, referred to later | `gx-core::control::cast::cost_link`: a `LINK` row (the face's first link id) on each card exiled by a cost leg or delve, only for a face with a `LINKED_SET` reader (a `LINKED_SET` in its routines), re-pointed at the permanent when the spell resolves (a new object, CR 400.7); no new field; a full pool or staging buffer is a counted stall, never a short list | `table` | unknown: not audited; gx follows: scenarios a-card-exiled-to-pay-is-found-by-each-card-exiled-with-it, a-countered-spell-links-the-card-that-paid-to-nothing, cards-delved-to-pay-are-all-found-by-the-permanent, two-permanents-each-find-only-their-own-paid-cards, a-real-attack-returns-an-instant-or-sorcery-card-it-delved |
| 607.3 | "The exiled card" with several exiled | `gx-core::exec::linked` `LINKED_SET` reads every card the source exiled under the link into the set, and the action runs on each member (scenario `a-reader-of-the-exiled-card-acts-on-each-card-exiled`, scoped engine point `LinkedFirstOnly`) | `op` | unknown: not traced; gx partial: proven with a scenario routine only; the compile of the set read is `gx-compile::routine::linked` (the front lowers the set read to link 0, `filter::linked_set`; as a test of one object it is the filter atom of the 607.2a row), and the summed answer for a variable is not observed |
| 607.4 | One ability in several pairs | `gx-compile::layout` an ability may carry several linked-ability ids; `gx-core::control::cast::costmods` reads the source's choice for a cost modification beside the static pump that reads it (scenario `one-choice-is-read-by-two-linked-abilities`, scoped engine point `SecondLinkedReaderUnread`) | `compile` | unknown; gx partial: one choice read by a pump and a cost reduction of one permanent, proven through scenario words only; no real card with two linked readers is checked (no queued follow-up) |
| 607.5 | Pairs acquired together stay linked to each other | linked-ability instance id = the granting effect's id | `table` | partial: acquired pairs share printed slots; gx partial: a pair a copy effect gives is linked to no choice the object made before (scenario a-copy-of-the-same-card-reads-no-type-chosen-before-it-became-the-copy); no scenario shows an acquired pair reading its own choice. A pair had as "all activated abilities of" a set of cards keeps the card it is of (`marks::link::LINK_ORIGIN`, read by `gx-view::ce::linked::card_of`): scenarios two-real-artifacts-that-give-the-same-pair-each-give-their-own, a-real-creature-given-its-own-text-keeps-the-two-pairs-apart, a-real-ability-given-by-two-cards-counts-the-resolutions-of-each-apart. The cards exiled before by the object are linked to none of the abilities a copy effect gives it (`Choices::copied`), nor counted by the condition, the subject or the replacement effect of one (`gx-core::filter_cx::asked_by`): scenarios a-real-copy-counts-no-card-that-its-own-ability-exiled, a-real-exiler-that-became-a-copy-does-not-give-back-what-it-exiled-before, a-real-exiler-that-became-a-copy-of-its-own-card-does-not-give-back-what-it-exiled-before. Two copy effects of the same card give two pairs: scenarios a-real-artifact-that-is-a-copy-of-the-same-card-again-does-not-give-back-what-the-first-copy-exiled, a-real-artifact-made-a-copy-of-the-same-card-twice-in-a-turn-has-two-pairs |
| 607.5a | A gained ability whose partner was not gained refers to nothing | no record for that instance: reads undefined | `table` | gx follows: while a copy effect newer than the entry copy gives a permanent its abilities, its chosen type, colour and word are read as none (`gx-view::chars::chosen::Choices::unlinked`); scenarios a-copy-of-a-chosen-ability-has-no-choice-to-read, a-copied-static-reads-no-type-chosen-for-another-ability, a-copied-anchored-ability-reads-no-word-chosen-for-another-ability, a-copy-of-the-same-card-reads-no-type-chosen-before-it-became-the-copy, each killed by a wrong engine. A merged permanent keeps its choice. An ability on the stack reads what its source was when the ability was made: one made while the choice was unlinked carries the mark `MADE_UNLINKED` and reads none, though its source left or stopped being a copy (`gx-core::chosen::marks_resolving`; scenarios a-real-ability-gained-as-a-copy-reads-no-choice-after-its-source-left, a-copied-trigger-reads-no-choice-after-its-source-left, a-copy-of-an-ability-made-with-no-choice-has-none). Known limits, reached by no compiled card found: a mana ability whose cost removes its source, and a trigger whose source left before it was put on the stack, get no mark and read the old choice in a game without an ability linked to cards in exile (with one, `gx-core::act::left_copy` keeps the copy effect as the source leaves) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 607 | partial: 4 follows, 8 partial, 1 deviates, 11 unknown | All partial rows share one cause: one chosen value per object. 607.5a deviates: a permanent that becomes a copy keeps its own earlier chosen colour. |
| Forge | card-level remembered objects and chosen values | not established | 2 citations. |
| XMage | exile zones keyed by source and zone change counter | not established | 0 citations. |
| phase.rs | `game/` link handling | not established | 13 citations. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| A permanent with two "choose a colour" pairs keeps two separate choices | 607.2d, 607.1 |
| A creature that becomes a copy of a chosen-colour permanent reads no choice | 607.5a |
| Two objects each gain the same exile-and-return pair from one effect: each returns only its own cards | 607.5 |
| The exiling card leaves and returns: the new object has no exiled cards | 607.2a, 400.7 |
| Champion a creature, then the champion leaves: that creature returns | 607.2k |
| A lord pumps only the creature type its own entry choice named, and a creature whose layer-4 static adds that chosen type becomes one | 607.2, 613.1d |
| Two wardens each exile a creature; one dies and only the card its own ability exiled returns | 607.1, 607.2a |
| Two exilers leave at once: each returns the card it exiled, unless that card has left exile | 607.2a, 113.7a, 400.7 |
| An exiler leaves with its exile on the stack and comes back eight times or more: that card stays in exile as the last one leaves | 607.2a, 400.7 |
| Two artifacts each exile a creature card; an ability of one has as target only the card exiled with it | 607.2a |
| Two permanents each exile a land chosen as they enter; each returns its own as it leaves | 607.2a |
| An exiler that left and returned is a new object: its reader finds none of the old exiles | 607.2a, 400.7 |
| "{T}: add one mana of the chosen colour" adds the colour the permanent chose | 607.2, 106.1 |
| An ability preceded by the word its object chose functions, and one preceded by the other word does not; a trigger already on the stack still resolves from a source destroyed with it | 607.2m, 614.12b |
| Two objects that chose different words each read their own choice: neither one's word stands in for the other's | 607.2f |

</details>
