# CR 120 Damage

Damage is one op, `DEAL_DAMAGE`, that runs CR 120.4's four parts in order:
redirect, replace and prevent, turn into results, then the damage event. Each
part's output is an event through `emit`, so replacement, triggers and
state-based actions see damage the same way whatever dealt it. Mechanisms:
[replacement and prevention](../hld/07-replacement.md),
[triggered abilities](../hld/08-triggers.md),
[state-based actions](../hld/09-sba.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  op[DEAL_DAMAGE op<br/>source, recipients, amounts, combat flag, batch id] --> a
  subgraph a[120.4a: redirect]
    a1{excess redirect<br/>stated by the effect?} -- yes --> a2[split amount at lethal<br/>or loyalty or defense]
    a1 -- no --> a3[unchanged]
  end
  a --> b
  subgraph b[120.4b: replace and prevent]
    b1[repl_index lookup:<br/>DamageWouldBeDealt] --> b2[apply in CR 616 order] --> b3{amount > 0?}
    b3 -- no --> z[nothing dealt:<br/>no event, no trigger 120.8]
  end
  b3 -- yes --> c
  subgraph c[120.4c: results, each through repl_index again]
    c1{recipient} -- player --> p1{infect?} -- yes --> p2[AddCounters poison]
    p1 -- no --> p3[LoseLife]
    c1 -- planeswalker --> w1[RemoveCounters loyalty]
    c1 -- battle --> t1[RemoveCounters defense]
    c1 -- creature --> k1{wither or infect?} -- yes --> k2[AddCounters -1/-1]
    k1 -- no --> k3[MarkDamage]
    c2{source has lifelink?} -- yes --> l1[GainLife for its controller]
    c3{combat damage to a player<br/>and toxic?} -- yes --> x1[AddCounters poison = total toxic]
  end
  c --> d[120.4d: DamageDealt event<br/>one per batch, read by trig_index]
  d --> s[sba_cand: DAMAGE facet dirty<br/>704.5g lethal, 704.5h deathtouch]
```

A planeswalker that is also a creature takes both the loyalty and the creature
result (120.3c and 120.3e both apply). The source's abilities are read from
`chars` when the damage is dealt, or from its LKI if it has left its zone
(CR 608.2h).

```mermaid
sequenceDiagram
  participant Ctl as CombatDamage frame
  participant Op as DEAL_DAMAGE
  participant Rep as repl_index
  participant St as store
  participant Tr as trig_index
  Ctl->>Op: every assignment of this damage step, batch 17
  loop each source and recipient pair
    Op->>Rep: DamageWouldBeDealt
    Rep-->>Op: modified amount
    Op->>St: emit result events (LoseLife, MarkDamage, AddCounters...)
  end
  Op->>St: emit DamageDealt{batch 17}
  St->>Tr: one batch event: "whenever ... deals combat damage" sees all of batch 17
```

Combat damage, and any effect that deals damage to several recipients at once,
shares one batch id. CR 120.9 ("the damage dealt" by the named sources) and
CR 120.10 (excess damage) read the batch, never a running total.

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` keyword bits (infect, wither, lifelink, deathtouch, toxic) of the source | yes, through the source's signature | no |
| `CHARS_TYPES` of the recipient | yes | no |
| `DAMAGE`, `DEATHTOUCHED` | no | `MarkDamage` |
| `COUNTERS` | no | poison, -1/-1, loyalty, defense |
| `LIFE` | no | `LoseLife`, `GainLife` |
| `PENDING` batch record | no | `DamageDealt` |

Cost per transition: one `repl_index` probe per source and recipient pair, then
one per result. Empty indexes cost one mask test. No allocation: the batch
record is a fixed slot in the store's pending area.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 120 | Group title | none | `definition` | none |
| 120.1 | What can be dealt damage; the source is the object dealing it | `gx-core::exec` `DEAL_DAMAGE` | `op` | follows |
| 120.1a | Only battles, creatures and planeswalkers take damage | `gx-core::target` recipient check, re-run at 120.4b | `check` | partial: marks damage on other objects |
| 120.2 | Any object can deal damage | `gx-core::exec` `DEAL_DAMAGE` | `op` | follows |
| 120.2a | Combat damage equals power, in the combat damage step | `gx-core::control::combat` | `frame` | follows |
| 120.2b | A spell or ability names the source of its damage | `gx-compile::routine` source operand | `compile` | follows |
| 120.3 | Results depend on recipient and on source and recipient characteristics | `gx-core::exec` `DEAL_DAMAGE` results stage | `op` | follows |
| 120.3a | Player, no infect: loses life | results stage, `LoseLife` | `event` | follows |
| 120.3b | Player, infect: poison counters | results stage, `AddCounters` poison | `event` | follows |
| 120.3c | Planeswalker: loyalty counters removed | results stage, `RemoveCounters` loyalty | `event` | follows |
| 120.3d | Creature, wither or infect: -1/-1 counters | results stage, `AddCounters` -1/-1 | `event` | follows |
| 120.3e | Creature otherwise: damage marked | results stage, `MarkDamage` | `event` | follows |
| 120.3f | Lifelink: controller gains that much life | results stage, `GainLife` | `event` | follows |
| 120.3g | Toxic on combat damage to a player: poison equal to total toxic | results stage, `AddCounters` poison | `event` | follows |
| 120.3h | Battle: defense counters removed | results stage, `RemoveCounters` defense | `event` | follows |
| 120.4 | The four-part sequence | `gx-core::exec` `DEAL_DAMAGE` stage order | `op` | follows |
| 120.4a | Excess-damage redirection modifies the event first | `DEAL_DAMAGE` redirect stage | `op` | follows |
| 120.4b | Replacement and prevention apply; damage triggers see the result | `gx-core::replace` with `gx-view::repl_index` | `index` | follows |
| 120.4c | Results are processed, with their own replacements | `gx-core::replace` per result event | `index` | follows |
| 120.4d | The damage event occurs | `gx-state::event` `DamageDealt` | `event` | follows |
| 120.5 | Damage destroys nothing by itself | `gx-core::control::sba` (704.5g, 704.5h) | `check` | follows |
| 120.6 | Marked damage lasts until cleanup; lethal damage defined | `gx-state::store` `DAMAGE` facet; cleared by `control::step` cleanup | `event` | follows |
| 120.7 | What counts as a source when a player chooses one | `gx-core::control::choose` source choice filter | `decision` | unknown: not traced |
| 120.8 | Zero damage is not dealt | `DEAL_DAMAGE` after 120.4b: amount 0 emits nothing | `op` | follows |
| 120.9 | "The damage dealt" by named sources counts only those sources | `gx-core::trigger` batch read | `index` | unknown: not traced |
| 120.10 | Excess damage checked after all sources of a batch | `gx-core::trigger` batch read | `index` | follows |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 120: rule ids (of 25) each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "Forge cites", "XMage cites"]
  y-axis "rule ids" 0 --> 25
  bar [25, 23, 6, 0]
```

Naming a rule is not following it. The chart shows where to look, the verdicts
below say what was found.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`foldDamage`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply_combat.go), [`Engine.emit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go) | follows 22 of 25, partial 1, unknown 2 | Coverage rows: 120.1a marks damage on objects that are not battles, creatures or planeswalkers; 120.7 and 120.9 never traced. |
| Forge | [`Card` damage results](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L6196), [`GameAction.dealDamage`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L2695) | 120.3c, d, e and h correct; others not established | Loyalty and defense removal and the creature branch are separate `if`s, so a planeswalker creature takes both results, as 120.3 requires. Damage is marked only inside the creature branch, so 120.1a holds. The `DamageDone` trigger runs before the results are applied, which matches 120.4b. |
| XMage | [`PermanentImpl.doDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L1157), [`PlayerImpl.doDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L2399) | 120.3 results correct; simultaneity partial; others not established | Combat damage is marked first and applied later in [`applyDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L1298), so a batch is seen together. Infect and lifelink are checked by ability id on the source ([1241](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L1241), [2443](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L2443)). The batch exists only for combat. |
| phase.rs | [`effects/deal_damage.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/effects/deal_damage.rs#L28), [`combat_damage.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L1708) | not established | Cites 23 of the 25 ids, the densest citation of any engine here; no behaviour read for this doc. |

What gaussian takes from them: XMage's mark-then-apply split for a batch,
extended to every multi-recipient damage effect, not only combat; and
Forge's independent result branches, which make the planeswalker-creature
case fall out of the structure without a special case.

## Scenarios

| Scenario | Proves |
|---|---|
| Lifelink and infect source hits a player: poison, no life loss, controller gains life | 120.3b, 120.3f |
| Animated planeswalker takes 3: three loyalty counters removed and 3 damage marked | 120.3c, 120.3e |
| Prevent all damage from a source with lifelink: no life gained, no damage trigger | 120.4b, 120.8 |
| Two attackers deal combat damage to one creature; "excess damage" trigger counts the batch total | 120.9, 120.10 |
| Damage to a noncreature artifact from an effect that names it: nothing marked | 120.1a |

## Glossary additions

- **batch**: the set of damage (or other simultaneous events) dealt together, sharing one batch id in the store's pending area.
- **results stage**: the third part of `DEAL_DAMAGE` (120.4c).
