# CR 607 Linked Abilities

Compile gives every pair of linked abilities a **link id** in the card
definition; at run time each pair on each object has a **link record** in the
store, keyed by the object's ObjRef and a link instance id. The writing
ability stores a value (a choice, a note, a paid amount, an exile set) and the
reading ability looks it up by the same key. gorge keeps one chosen value per
object, which is where 8 of its 9 partial or deviating 607 rows come from;
keying by the pair makes those cases separate by construction. Mechanism:
[casting, activating and resolving](../hld/05-cast-resolve.md#data). Terms:
[glossary](../glossary.md).

## Mechanism

```mermaid
flowchart LR
  subgraph prog[program]
    D[card definition:<br/>ability 2 writes link 7,<br/>ability 3 reads link 7]
  end
  subgraph store
    LR[(link records<br/>owner ObjRef, instance, value)]
    ES[(exile sets<br/>set id to ObjRefs in exile)]
  end
  W[ability 2 resolves:<br/>NoteLink event] --> LR
  X[exile with ability 2:<br/>ZoneMove + exile-set tag] --> ES
  R[ability 3 reads link 7] --> LR
  LR -- value is an exile set --> ES
  Z[owner changes zone:<br/>incarnation bumps] -. stale key .-> LR
```

The instance id is the printed pair (link id) for printed abilities and the
granting effect's id for a pair gained together (607.5); a gained ability
whose partner was not gained with it has no record and reads "undefined"
(607.5a). Copying an object's copiable values (layer 1) never copies records.
An exile-set member whose incarnation has moved on is no longer "exiled with"
it (CR 400.7).

| Facet | Read | Written |
|---|---|---|
| `LINK` | the reading ability's ops | `NoteLink`, `ClearLink` |
| `ZONE` of exile-set members | the reading ability | `ZoneMove` |

Cost per transition: a lookup is a scan of at most 128 records of 8 bytes;
exile sets share a 256-entry ObjRef pool. No allocation.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 607 | Group title | none | `definition` | none |
| 607.1 | Two printed abilities where one acts and the other refers to it | `gx-compile::layout` link ids; `gx-core::store` link records | `compile` | partial: links per object, not per pair |
| 607.1a | A granted ability printed inside the granting ability counts as printed | `gx-compile::layout` link id spans the granted ability | `compile` | unknown: not audited |
| 607.1b | Both faces of a nonmodal double-faced object count | `gx-compile::layout` link id shared across faces | `compile` | unknown: not audited |
| 607.1c | An ability can be linked to itself | `gx-compile::layout` same ability writes and reads | `compile` | unknown: not audited |
| 607.1d | Linked across a permanent and the token or emblem it made | `gx-core::store` link record keyed on the creator, read by the made object | `table` | unknown: not audited |
| 607.2 | Kinds of linked abilities | none | `definition` | definition |
| 607.2a | Exile cards, then refer to "the exiled cards" | exile set in a link record | `table` | follows |
| 607.2b | A replacement exiles cards, another ability refers to them | exile set written from `gx-core::replace` | `table` | unknown: not audited |
| 607.2c | Put objects onto the battlefield, then refer to them | ObjRef set in a link record | `table` | unknown: not audited |
| 607.2d | "Choose a value" and the ability that refers to it | link record value | `table` | partial: one value per object |
| 607.2e | Noted information and the ability that refers to it | link record value | `table` | partial: one value per object |
| 607.2f | A choice between words and the ability that uses it | link record value | `table` | partial: one value per object |
| 607.2g | A cost paid on entering and the ability that refers to it | link record value set by the entering replacement | `table` | partial: one value per object |
| 607.2h | A static and triggered abilities in one paragraph | `gx-compile::layout` one link id per paragraph | `compile` | unknown: not audited |
| 607.2i | An additional cost and the ability that refers to it | link record set at `Cast` stage 8 | `table` | follows |
| 607.2j | A variable additional cost and the ability that refers to it | link record amount set at `Cast` stage 8 | `table` | follows |
| 607.2k | Champion's two abilities | `gx-compile::keyword` expands champion with one link id | `compile` | unknown: not audited |
| 607.2m | Anchor words link to the choosing ability | link record value | `table` | partial: one value per object |
| 607.2n | Cards exiled before the game, referred to later | exile set written by `control::game` at start | `table` | unknown: not audited |
| 607.2p | A choice for a characteristic-defining ability | link record value read by `gx-view::chars` | `view` | partial: one value per object |
| 607.2q | Cards exiled while paying a cast cost, referred to later | exile set written at `Cast` stage 7 | `table` | unknown: not audited |
| 607.3 | "The exiled card" with several exiled | the reading op takes the set; a single-object reference reads its only member | `op` | unknown: not traced |
| 607.4 | One ability in several pairs | `gx-compile::layout` an ability may carry several link ids | `compile` | follows |
| 607.5 | Pairs acquired together stay linked to each other | link instance id = the granting effect's id | `table` | partial: acquired pairs share printed slots |
| 607.5a | A gained ability whose partner was not gained refers to nothing | no record for that instance: reads undefined | `table` | deviates: a copy keeps its earlier chosen colour |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 607 | partial: 4 follows, 8 partial, 1 deviates, 11 unknown | All partial rows share one cause: one chosen value per object. 607.5a deviates: a permanent that becomes a copy keeps its own earlier chosen colour. |
| Forge | card-level remembered objects and chosen values | not established | 2 citations. |
| XMage | exile zones keyed by source and zone change counter | not established | 0 citations. |
| phase.rs | `game/` link handling | not established | 13 citations. |

## Scenarios

| Scenario | Proves |
|---|---|
| A permanent with two "choose a colour" pairs keeps two separate choices | 607.2d, 607.1 |
| A creature that becomes a copy of a chosen-colour permanent reads no choice | 607.5a |
| Two objects each gain the same exile-and-return pair from one effect: each returns only its own cards | 607.5 |
| The exiling card leaves and returns: the new object has no exiled cards | 607.2a, 400.7 |
| Champion a creature, then the champion leaves: that creature returns | 607.2k |

## Glossary additions

- **link id**: a compile-time number naming one pair of linked abilities in a card definition.
- **link record**, **exile set**: the stored value of a linked pair, and a set of ObjRefs in exile tagged with a link instance.
