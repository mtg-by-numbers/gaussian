# CR 113 Abilities

An ability is an `AbilityRec` in the program: its kind (spell, activated,
triggered, static, mana, loyalty), the zones it functions in, and routine ids
for its cost, condition and effect. The zone rules of CR 113.6 compile into
each record's zone mask once, so no frame decides at run time where an
ability works. Abilities granted or removed by effects are layer-6 records in
`ce`. Mechanisms: [IR, program and filters](../hld/02-ir-program-filters.md),
[continuous effects and layers](../hld/06-layers.md),
[triggered abilities](../hld/08-triggers.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  IR["gx-ir Ability"] --> K{"kind"}
  K -- spell --> S["spell record"]
  K -- activated --> A["activated record"]
  K -- triggered --> T["triggered record"]
  K -- static --> ST["static record"]
  K -- keyword --> KW["keyword contract"]
  S & A & T & ST & KW --> Z["set zone mask"]
  Z --> P[("program ability table")]
  P --> V["chars ability list"]
```

A spell record works on the stack; an activated record holds its cost routine and
timing; a triggered record its event kind and filter; a static record a `ce`
template, a restriction check or a replacement. A keyword contract expands into
abilities, statics, replacements, checks and cast options. The zone mask follows
113.6 (default by card type, stated zones, the cost- and cast-modifying exceptions),
and `gx-view::chars` lists each object's printed abilities plus layer-6 grants
minus removals.

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` | by `cast_cand`, `trig_index`, `repl_index` | by `ce` layer 6 through `derive` |
| `ZONE` of the source | every zone-mask test | no |

Cost per transition: a zone-mask test is one AND of the object's zone bit with
the record's mask. No allocation: ability lists in `chars` are spans into the
program plus a fixed per-object grant list.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 113 | Group title | none | `definition` | none |
| 113.1 | An ability is one of three things | `gx-ir::ability` | `definition` | follows: ability IR categories |
| 113.1a | A characteristic that lets an object affect the game; granted abilities | `gx-ir::ability`, granted through `gx-view::ce` layer 6 | `front` | follows |
| 113.1b | An ability a player has | `gx-state::store` seat ability grants (a player's `ce` records) | `view` | follows |
| 113.1c | An activated or triggered ability on the stack is an object | `gx-state::store` stack object with an ability ref | `table` | follows |
| 113.2 | Abilities affect their object, other objects or players | `gx-ir::effect` | `definition` | follows |
| 113.2a | Beneficial or detrimental | none: no rules consequence | `definition` | follows |
| 113.2b | Additional and alternative costs are abilities of the card | `gx-compile::keyword` cast options; `gx-ir::cost` | `compile` | follows |
| 113.2c | One ability per paragraph; keyword lines; each instance functions independently | `gx-front::ogram` (paragraph split), `gx-compile::keyword` instances column | `front` | follows |
| 113.2d | One-shot and continuous effects, replacement and prevention | `gx-ir::effect` | `definition` | follows |
| 113.3 | Four general categories | `gx-ir::ability` kinds | `definition` | follows |
| 113.3a | Spell abilities | `gx-compile::routine` effect routine on the spell | `compile` | follows |
| 113.3b | Activated abilities: cost and effect, activation instructions | `gx-core::control::activate`, cost and timing in `AbilityRec` | `frame` | follows |
| 113.3c | Triggered abilities: trigger condition and effect | `gx-core::trigger` with `gx-view::trig_index` | `index` | follows |
| 113.3d | Static abilities create continuous effects | `gx-view::ce` from static records | `view` | follows |
| 113.4 | Mana abilities follow special rules | `gx-core::mana` (CR 605) | `op` | follows |
| 113.5 | Loyalty abilities follow special rules | `gx-core::control::activate` loyalty timing (CR 606) | `frame` | follows |
| 113.6 | Where abilities function by default | `gx-compile::layout` zone mask per `AbilityRec` | `compile` | partial: a spell's static functions on the battlefield unless it names the stack |
| 113.6a | Characteristic-defining abilities function everywhere | `gx-compile::layout` zone mask all; `gx-view::chars` applies CDAs in every zone | `compile` | none: no row |
| 113.6b | An ability that names its zones works only there | `gx-ir::scoped` wraps the ability with its zone (the hand only); `gx-compile::cycling` sets `AbilityRow.zone`; `gx-core::control::activate::hand` offers it from that zone alone | `compile` | none: no row |
| 113.6c | An ability that names zones it does not work in works everywhere else | `gx-compile::layout` zone mask complement | `compile` | none: no row |
| 113.6d | Alternative or modified cost of that object works where it could be cast | `gx-compile::keyword` cast option, zone mask = cast zones | `compile` | none: no row |
| 113.6e | Restrictions on how the object is played work where it could be played | `gx-compile::layout` zone mask = playable zones; `gx-view::cast_cand` | `compile` | none: no row |
| 113.6f | Changes to where the object can be cast from work everywhere | `gx-compile::layout` zone mask all; `gx-view::cast_cand` | `compile` | none: no row |
| 113.6g | "Can't be countered" or "can't be copied" works on the stack | `gx-compile::layout` zone mask stack; `gx-core::target` and counter op check | `check` | none: no row |
| 113.6h | Abilities that modify how the object enters work as it enters | `gx-core::replace` entering replacements, read from the entering object's definition | `index` | none: no row |
| 113.6i | "Counters can't be put on it" also works as it enters | `gx-core::replace` entering check | `check` | none: no row |
| 113.6j | An activated ability whose cost cannot be paid on the battlefield works where it can be paid | `gx-compile::layout` zone mask from the cost | `compile` | none: no row |
| 113.6k | A trigger condition that cannot trigger from the battlefield works where it can | `gx-compile::layout` zone mask from the event kind | `compile` | none: no row |
| 113.6m | An ability that moves its object out of a zone works only there | `gx-compile::layout` zone mask from the move | `compile` | none: no row |
| 113.6n | Deck-construction abilities work before the game | `gx-core::control::game` deck check at start | `check` | none: no row |
| 113.6p | Abilities of emblems and command-zone cards work in the command zone | `gx-compile::layout` zone mask command | `compile` | none: no row |
| 113.7 | The source of an ability | `gx-state::store` stack object's source ObjRef | `table` | none: no row |
| 113.7a | An ability on the stack is independent of its source; LKI for the source | `gx-state::store` LKI record referenced by the ability object; `gx-core::act::lki` gives every holder of a departure a reference on the source's shared `Lki` row (`SourceLki`) | `table` | follows: an ability object's stack exit is not a card changing zones |
| 113.8 | Controller of an activated or triggered ability on the stack | `gx-core::control::activate`, `gx-core::control::trigger` set `CONTROLLER` | `frame` | none: no row |
| 113.9 | Abilities on the stack are not spells; counter-ability effects | `gx-core::exec` counter op reads the stack object kind | `op` | none: no row |
| 113.10 | Effects add or remove abilities | `gx-view::ce` layer 6 | `view` | none: no row |
| 113.10a | An added activated ability keeps its activation instructions | `gx-compile::keyword` template carries timing and limits | `compile` | none: no row |
| 113.10b | Removing an ability removes all instances | `gx-view::chars` layer 6 removal by ability identity | `view` | none: no row |
| 113.10c | Add and remove of the same ability: timestamp order | `gx-view::ce` layer 6 timestamp order (CR 613.7) | `view` | none: no row |
| 113.11 | "Can't have" an ability | `gx-view::chars` layer 6 final filter after grants | `view` | none: no row |
| 113.12 | Setting a characteristic is not granting an ability | `gx-ir::effect` keeps "is" (characteristic set) and "has" (grant) as different IR nodes | `front` | none: no row |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 113: rule ids (of 42) each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 42
  bar [18, 31, 2, 1]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`ir.go#SA`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/ir.go#L11) | follows 17 of 18 rows, partial 1, 23 ids without a row | 113.6 partial: a spell's static ability functions on the battlefield unless its script names the stack. 113.6a to 113.6p and 113.7 to 113.12 have no rows. |
| Forge | [`AbilityFactory.getAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/AbilityFactory.java#L200) | not established | Ability kinds come from the script prefix (spell, activated, sub-ability), each built into a `SpellAbility`; zone rules were not traced. |
| XMage | [`CyclingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CyclingAbility.java#L23) | 113.6j correct for cycling; others not established | Each ability object names its zone in its constructor: cycling is built with the hand zone, which is where its cost can be paid. |
| phase.rs | [`keywords.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/keywords.rs#L518) | not established | Cites 113.6b 218 times and 113.7a 216 times; keyword abilities are synthesised into ordinary activated abilities at load. Zone behaviour not traced. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| A creature card with a CDA in the graveyard has its defined power for a "power 3 or greater" check | 113.6a |
| A card's "you may cast this from your graveyard" ability works from the graveyard and nowhere else | 113.6f, 113.6b |
| Destroy the source of an activated ability on the stack: it still resolves using LKI | 113.7a |
| Two effects add and remove flying; the later timestamp wins | 113.10c |
| "Can't have flying" beats a later flying grant | 113.11 |
| A spell that counters activated abilities cannot target a spell | 113.9 |

</details>
