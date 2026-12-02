# CR 702 (evasion group) Keyword Abilities That Restrict Declarations

Ten keywords decide who may attack or block. Each compiles to a check of a
kind the combat solver models: `AttackForbid`, `BlockForbid`, a permission
read by the candidate filter, or a flag on the tap step. A `BlockForbid`
removes an arc from the pair graph, so evasion costs one signature mask test
per (blocker, attacker) pair at declaration and nothing at any other time.
Design: [combat](../hld/10-combat.md#algorithms),
[IR, program and filters](../hld/02-ir-program-filters.md). Terms:
[glossary](../glossary.md).

## Mechanism

```mermaid
flowchart LR
  KW[keyword in IR] --> CO["gx-compile::keyword"]
  CO --> AF["AttackForbid: defender"]
  CO --> BF["BlockForbid: flying, intimidate, landwalk,<br/>shadow, horsemanship, fear"]
  CO --> PB["permission or flag:<br/>haste, reach, vigilance"]
  AF & BF --> G[solver pair graph: arc removed]
  PB --> F["candidate filter, flying mask, tap step"]
  G --> D[DeclareAttackers / DeclareBlockers options]
  F --> D
```

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES`, `CHARS_TYPES`, `CHARS_COLORS` of both sides | yes, through signatures | no |
| lands of each defending player (landwalk) | yes, once per declaration | no |
| `CONTROL_SINCE` (haste) | yes | no |

Cost per transition: zero outside declarations; one mask test per pair
during them. A check compiled with residual ops (landwalk on a nonbasic
type) costs one filter run per defending player, not per pair.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md): sig bit, abilities, statics, replacements, checks, cast options, instances (`independent` or `redundant`, CR 113.2c) and events. A check named here as `AttackForbid`, `BlockForbid` or `TargetForbid` is the kind of the contract's named check (for flying, `BLOCK_EVASION_FLYING` is a `BlockForbid`).

<details>
<summary>Full numbers: keywords, 10 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Defender (702.3) | `AttackForbid(self, any)` | [`DEFENDER`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L51) | [`DefenderAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DefenderAbility.java) |
| Flying (702.9) | `BlockForbid(self, blocker lacks flying and reach)` | [`FLYING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L89) | [`FlyingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FlyingAbility.java) |
| Haste (702.10) | permission bit read by the 508.1a candidate filter and by `control::activate` for {T} and {Q} costs | [`HASTE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L100) | [`HasteAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/HasteAbility.java) |
| Intimidate (702.13) | `BlockForbid(self, blocker is neither artifact creature nor shares a colour)` | [`INTIMIDATE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L112) | [`IntimidateAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/IntimidateAbility.java) |
| Landwalk (702.14) | `BlockForbid(self, defending player controls a land matching the type)`, the land test evaluated once per declaration | [`LANDWALK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L116) | [`LandwalkAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/LandwalkAbility.java) |
| Reach (702.17) | signature bit read by the flying check | [`REACH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L155) | [`ReachAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ReachAbility.java) |
| Vigilance (702.20) | flag read by `DeclareAttackers` (no `Tap` emitted) | [`VIGILANCE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L206) | [`VigilanceAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/VigilanceAbility.java) |
| Shadow (702.28) | `BlockForbid(self, blocker lacks shadow)` and `BlockForbid(any attacker without shadow, self)` | [`SHADOW`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L169) | [`ShadowAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ShadowAbility.java) |
| Horsemanship (702.31) | `BlockForbid(self, blocker lacks horsemanship)` | [`HORSEMANSHIP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L105) | [`HorsemanshipAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/HorsemanshipAbility.java) |
| Fear (702.36) | `BlockForbid(self, blocker is neither artifact creature nor black)` | [`FEAR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L83) | [`FearAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FearAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.3-702.3a | Defender: a static ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.3b | Defender: can't attack | `AttackForbid` check in `gx-core::control::combat::solver` | `check` | follows; gx follows (1 scn) |
| 702.3c | Defender: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.9-702.9a | Flying: an evasion ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.9b | Flying: blockable only by flying or reach | `BlockForbid` check: blocker signature mask | `check` | follows; gx follows (1 scn) |
| 702.9c | Flying: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.10-702.10a | Haste: a static ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.10b-702.10c | Haste: attacks and pays {T} or {Q} without continuous control | `gx-core::control::combat` candidate filter and `gx-core::cost` {T} check, both read `CONTROL_SINCE` | `check` | follows; gx follows (2 scn) |
| 702.10d | Haste: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.13-702.13a | Intimidate: an evasion ability | `gx-compile::keyword` sig bit | `compile` | partial: artifact test reads printed face (bf.IsArtifact), colour derived; gx follows (1 scn) |
| 702.13b | Intimidate: blockable only by artifact creatures and creatures sharing a colour | `BlockForbid` check: blocker signature mask on `chars` types and colours | `check` | partial: artifact test reads printed face (bf.IsArtifact), colour derived; gx follows (1 scn) |
| 702.13c | Intimidate: redundant instances | sig bit, instances `redundant` | `compile` | partial: artifact test reads printed face (bf.IsArtifact), colour derived; gx follows (1 scn) |
| 702.14-702.14b | Landwalk: the generic term, an evasion ability | `gx-compile::keyword` keyword with a land filter operand | `compile` | follows; gx follows (1 scn) |
| 702.14c-702.14d | Landwalk: unblockable while the defending player controls a matching land; kinds do not cancel | `BlockForbid` check with a per-defender land filter; a phased-out land does not count | `check` | follows; gx follows (4 scn) |
| 702.14e | Landwalk: redundant instances of one kind | one bit per landwalk kind | `compile` | follows; gx follows (1 scn) |
| 702.17-702.17a | Reach: a static ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.17b | Reach: may block flying creatures | read by the flying `BlockForbid` mask | `check` | follows; gx follows (1 scn) |
| 702.17c | Reach: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.20-702.20a | Vigilance: a static ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.20b | Vigilance: attacking does not tap it | `DeclareAttackers` tap step (508.1f) | `check` | follows; gx follows (1 scn) |
| 702.20c | Vigilance: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.28-702.28a | Shadow: an evasion ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.28b | Shadow: blocks and is blocked only by shadow creatures | two `BlockForbid` checks: attacker and blocker masks | `check` | follows; gx follows (1 scn) |
| 702.28c | Shadow: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.31-702.31a | Horsemanship: an evasion ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.31b | Horsemanship: blockable only by horsemanship creatures | `BlockForbid` check: blocker signature mask | `check` | follows; gx follows (1 scn) |
| 702.31c | Horsemanship: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.36-702.36a | Fear: an evasion ability | `gx-compile::keyword` sig bit | `compile` | partial: artifact test reads printed face (helper); gx follows (1 scn) |
| 702.36b | Fear: blockable only by artifact or black creatures | `BlockForbid` check: blocker signature mask on `chars` | `check` | partial: artifact test reads printed face (helper); gx follows (1 scn) |
| 702.36c | Fear: redundant instances | sig bit, instances `redundant` | `compile` | partial: artifact test reads printed face (helper); gx follows (1 scn) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`CanBlock`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat/block.go#L16), [`LandwalkEvades`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat/block.go#L185) | mostly correct; intimidate and fear partial | Coverage: intimidate and fear test "artifact" on the printed face, not the current characteristics (702.13, 702.36 notes). The rest follow. |
| Forge | [`CombatUtil.canBlock`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L907) | not established | Evasion is checked in one pairwise `canBlock` over keyword names and static abilities; not read line by line for this doc. |
| XMage | [`FlyingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FlyingAbility.java) and the classes in the table | not established | Each keyword is an evasion ability class with its own can-be-blocked test, so the pair test is spread over the classes. |
| phase.rs | [`collect_block_restriction_statics`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L2198) | not established | Evasion becomes block-restriction statics gathered once per declaration; not read further for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Defender creature is never offered as an attacker | 702.3b |
| Reach blocks a flier; a flier blocks a ground creature | 702.9b, 702.17b |
| Haste creature that changed control this turn attacks and taps for mana | 702.10b, 702.10c |
| Intimidate attacker: an artifact creature that became non-artifact can no longer block it | 702.13b |
| Swampwalk with a matching land, without one, and after a layer-4 subtype grant | 702.14c, 613.1d |
| Shadow creature cannot block a creature without shadow | 702.28b |
| Vigilance attacker stays untapped and can block next turn | 702.20b |

</details>
