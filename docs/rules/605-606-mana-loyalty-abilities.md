# CR 605 Mana Abilities and CR 606 Loyalty Abilities

A mana ability is an `Activate` frame with the `no_stack` flag: it pays its
cost and runs its routine inside the frame, with no priority and no `Resolve`
frame (605.3b). Compile flags an ability as a mana ability from the IR (no
target, could add mana, not a loyalty ability), so the test is never made at
run time. Loyalty abilities are activated abilities whose cost part is an
`AddCounters` or `RemoveCounters` of loyalty, with a once-per-turn filter on
`ACT_LOG`. Mechanism:
[casting, activating and resolving](../hld/05-cast-resolve.md). Terms:
[glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  W{where activated?} --> A[Activate, no stack]
  A --> C[pay cost parts]
  C --> R[run routine]
  R --> B[caller frame resumes]
  T[Tap event] --> TI{triggered mana ability?}
  TI -- yes --> R2[run at once]
  TI -- no --> Q[normal pending trigger]
```

A mana ability is activated with priority, in `Cast` stage 6, or by `PAY_COST`
during `Resolve`; its routine (`AddMana` and the rest) runs with no stack, and the
caller frame resumes with the same decision refreshed. A `Tap` for mana that matches
a triggered mana ability in `trig_index` (605.1b) runs it at once, with no stack
(605.4a).

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` mana-ability bit | `mana_potential`, `legal` | none |
| `TAPPED`, `POOL` | cost, `mana_potential` | `Tap`, `AddMana` |
| `COUNTERS` loyalty, `ACT_LOG` | loyalty filters 606.3, 606.6 | `AddCounters`, `RemoveCounters`, `Tally` (activation count) |

Cost per transition: a mana ability is a few ops and one `AddMana`; the caller
frame's decision re-reads `cast_cand` for one seat. No allocation.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 605 | Group title | none | `definition` | none |
| 605.1 | Some activated and triggered abilities are mana abilities | `gx-compile::routine` mana-ability bit | `compile` | definition |
| 605.1a | Activated mana ability criteria | `gx-compile::routine` mana-ability bit from the IR | `compile` | follows |
| 605.1b | Triggered mana ability criteria | `gx-compile::routine` bit on a trigger from a mana ability | `compile` | partial: tap-for-mana shape only, no triggered mana |
| 605.2 | Still a mana ability when it can produce nothing | `gx-compile::routine` bit is static | `compile` | follows |
| 605.3 | Activating a mana ability follows 602.2 with exceptions | `gx-core::control::activate` `no_stack` | `frame` | follows |
| 605.3a | When a mana ability may be activated | `gx-core::legal` lists them at priority, in Cast stage 6 and in resolution payments | `decision` | partial: window gated |
| 605.3b | No stack; resolves at once | `control::activate` `no_stack` runs the routine inline | `frame` | follows |
| 605.3c | Not again until it has resolved | `control::activate` active bit on the ability instance | `check` | follows |
| 605.4 | Triggered mana abilities follow trigger rules with exceptions | `gx-core::trigger` mana-trigger bit | `index` | follows |
| 605.4a | Triggered mana ability resolves at once after its event | `gx-core::trigger` runs it before the next op | `index` | follows |
| 605.5 | Other abilities and spells are not mana abilities | `gx-compile::routine` bit cleared | `compile` | follows |
| 605.5a | An ability with a target is not a mana ability | `gx-compile::routine` targets clear the bit | `compile` | follows |
| 605.5b | A spell is never a mana ability | `gx-compile::routine` | `compile` | follows |
| 606 | Group title | none | `definition` | none |
| 606.1 | Loyalty abilities are activated abilities | `gx-ir::ability` loyalty kind | `definition` | definition |
| 606.2 | A loyalty symbol in the cost makes a loyalty ability | `gx-compile::routine` loyalty bit | `compile` | follows |
| 606.3 | Main phase, empty stack, once per turn per permanent | `gx-compile::filter` timing plus `ACT_LOG` loyalty count per permanent | `filter` | follows |
| 606.4 | The cost adds or removes loyalty counters | `gx-core::cost` counter part | `op` | none |
| 606.6 | A negative cost needs enough loyalty counters | `gx-core::cost` payability of the counter part | `check` | follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 605 and 606 | 605 partial: 10 follows, 2 partial; 606 follows | 605.1b: only the tap-for-mana shape, no triggered mana abilities; 605.3a: the window is gated (see 601.2g). |
| Forge | `PlaySpellAbility.playSpellAbilityNoStack` | not established | A no-stack entry exists ([L574](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L574)); not traced for mana abilities. |
| XMage | [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L452) | 605.3b partial | An activated mana ability pays its costs inside `activate` and is resolved without the stack; triggered mana is simulated separately in `ManaOptions` for affordability. |
| phase.rs | `game/mana_abilities.rs` | not established | 9 citations of 605, 5 of 606. |

## Scenarios

| Scenario | Proves |
|---|---|
| "Whenever a land is tapped for mana, its controller adds one more": the extra mana arrives before the payment continues | 605.1b, 605.4a |
| A mana ability with a target is put on the stack | 605.5a |
| A land that cannot produce mana now is still a mana ability (no priority after it) | 605.2 |
| Planeswalker with 2 loyalty cannot activate a minus-3 ability | 606.6 |
| Loyalty ability, then the permanent's second loyalty ability the same turn: not offered | 606.3 |

## Glossary additions

None beyond [the core topic](../hld/05-cast-resolve.md#glossary-additions).
