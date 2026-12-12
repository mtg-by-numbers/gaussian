# CR 702 (costs group) Alternative and Additional Cost Keywords

Twenty-four keywords change what a spell costs or how it is paid. Every one
compiles to a **cast option** row the `Cast` frame reads at 601.2b (an
alternative cost index, an additional cost bit, a payment rule) plus, for
some, ordinary entry triggers, delayed triggers or replacements. The cost
plan records the choice, so "if its X cost was paid" is one bit read from
the cost plan or a linked-ability record. Design: [casting and resolving](../hld/05-cast-resolve.md),
[IR, program and filters](../hld/02-ir-program-filters.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to LINK: linked-ability record: 11 boxes, coloured steps, decisions and stores.](img/702-b-costs-1.svg)

Alternative cost rows: dash, awaken, surge, emerge, spectacle, cleave, blitz,
freerunning, impending, web-slinging, sneak. Additional cost rows: escalate,
casualty, squad, bargain, spree, gift, offspring, tiered, teamwork; payment
rules: improvise, assist, undaunted. The gate reads `TALLY`, `CAST_TALLY` and
the `Step` frame; the total applies increases and reductions (118.7); the
linked-ability record keeps what resolution reads (bargained, promised, count).

![Flow for CR 702 from cast option blitz to resolution reads plan.alt: 7 boxes, coloured steps, decisions and stores.](img/702-b-costs-2.svg)

Blitz has no listing gate, so `cast_cand` lists it whenever the card can be
cast. The total is the blitz cost plus additional costs minus reductions. At
resolution the entry reads `plan.alt`, grants haste, and registers the
dies-draw trigger and the end-step delayed trigger.

| Facet | Read | Written |
|---|---|---|
| `CAST_TALLY`, `TALLY` (spells cast, life lost, combat damage this turn) | yes, by the surge, spectacle and freerunning gates | no |
| `CONTROL` frame stack (`Step` = declare blockers, the attacker set) | yes, by the sneak gate | no |
| cost plan `alt`, `addl`, legs | yes, by the total and by entry routines | `Cast` frame stage 601.2b |
| `LINK` | yes, by "if it was bargained / promised / paid N times" | at 601.2b |
| `TAPPED`, `ZONE` | no | object legs (tap, sacrifice, return to hand) |

Cost per transition: a gate is one tally compare in `cast_cand`, refreshed
when `TALLY` or `CAST_TALLY` is dirty. An alternative cost adds one
`cast_cand` entry per card, not a new frame. No allocation: the plan and link
records are fixed store slots.

## Keywords

<!-- main-table -->
| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Dash (702.109) | cast option: alternative cost `alt=Dash`; on entry a static grants haste and a delayed trigger returns it to hand at the next end step | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md) | [`DASH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L47) | [`DashAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DashAbility.java) |
| Awaken (702.113) | cast option: alternative cost `alt=Awaken`; the awaken target slot exists only when chosen (601.2c); routine tail: counters, land becomes a 0/0 Elemental creature with haste | [05 casting](../hld/05-cast-resolve.md) | [`AWAKEN`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L21) | [`AwakenAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AwakenAbility.java) |
| Surge (702.117) | cast option: alternative cost `alt=Surge`, gated by a `cast_cand` check on `CAST_TALLY` of the caster and teammates | [05 casting](../hld/05-cast-resolve.md), [13 multiplayer](../hld/13-multiplayer.md) | [`SURGE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L189) | [`SurgeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SurgeAbility.java) |
| Emerge (702.119) | cast option: alternative cost `alt=Emerge` plus an object leg (sacrifice a creature or quality); reduction by the sacrificed object's mana value | [05 casting](../hld/05-cast-resolve.md) | [`EMERGE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L66) | [`EmergeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EmergeAbility.java) |
| Escalate (702.120) | cast option: additional cost per mode beyond the first, added to the cost plan at 601.2f | [05 casting](../hld/05-cast-resolve.md) | [`ESCALATE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L74) | [`EscalateAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EscalateAbility.java) |
| Undaunted (702.125) | static: cost reduction of {1} per opponent still in the game, applied in the 118.7 reduction order | [05 casting](../hld/05-cast-resolve.md), [13 multiplayer](../hld/13-multiplayer.md) | [`UNDAUNTED`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L201) | [`UndauntedAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/UndauntedAbility.java) |
| Improvise (702.126) | payment rule: generic pips may be paid by tapping untapped artifacts; a `mana_potential` source class, not a cost change | [05 casting](../hld/05-cast-resolve.md) | [`IMPROVISE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L107) | [`ImproviseAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ImproviseAbility.java) |
| Assist (702.132) | payment rule: another player chosen at 601.2g may pay generic mana; a payer field in the cost plan | [05 casting](../hld/05-cast-resolve.md), [13 multiplayer](../hld/13-multiplayer.md) | [`ASSIST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L19) | [`AssistAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AssistAbility.java) |
| Spectacle (702.137) | cast option: alternative cost `alt=Spectacle`, gated by a `cast_cand` check on opponents' life-lost `TALLY` this turn | [05 casting](../hld/05-cast-resolve.md) | [`SPECTACLE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L177) | [`SpectacleAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SpectacleAbility.java) |
| Cleave (702.148) | cast option: alternative cost `alt=Cleave` plus a text-change static on the spell that removes its bracketed spans (612) | [05 casting](../hld/05-cast-resolve.md), [06 layers](../hld/06-layers.md) | none by name | [`CleaveAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CleaveAbility.java) |
| Compleated (702.150) | replacement: a planeswalker cast with Phyrexian pips paid by life enters with two fewer loyalty counters per such pip | [07 replacement](../hld/07-replacement.md) | [`COMPLEATED`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L40) | [`CompleatedAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CompleatedAbility.java) |
| Blitz (702.152) | cast option: alternative cost `alt=Blitz`; on entry haste, a dies trigger to draw, a delayed sacrifice at the next end step | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md) | [`BLITZ`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L29) | [`BlitzAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BlitzAbility.java) |
| Casualty (702.153) | cast option: additional optional cost (sacrifice a creature with power N or more) + cast trigger that copies the spell | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`CASUALTY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L34) | [`CasualtyAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CasualtyAbility.java) |
| Squad (702.157) | cast option: additional cost payable any number of times; an entry trigger creates that many token copies | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`SQUAD`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L181) | [`SquadAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SquadAbility.java) |
| Bargain (702.166) | cast option: additional optional cost (sacrifice an artifact, enchantment or token); `bargained` link bit | [05 casting](../hld/05-cast-resolve.md) | [`BARGAIN`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L25) | [`BargainAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BargainAbility.java) |
| Spree (702.172) | cast option: each chosen mode adds its own additional cost; at least one mode | [05 casting](../hld/05-cast-resolve.md) | [`SPREE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L180) | [`SpreeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SpreeAbility.java) |
| Freerunning (702.173) | cast option: alternative cost `alt=Freerunning`, gated by a `TALLY` of combat damage to a player this turn by an Assassin or commander the caster controlled | [05 casting](../hld/05-cast-resolve.md) | [`FREERUNNING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L93) | [`FreerunningAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FreerunningAbility.java) |
| Gift (702.174) | cast option: additional optional cost: choose an opponent (`gift promised` link bit); an entry trigger or a first spell step gives the gift | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md) | [`GIFT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L96) | [`GiftAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/GiftAbility.java) |
| Offspring (702.175) | cast option: additional optional cost; entry trigger creates a 1/1 token copy | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`OFFSPRING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L139) | [`OffspringAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/OffspringAbility.java) |
| Impending (702.176) | cast option: alternative cost `alt=Impending`; entry replacement adds N time counters; a type-removing static while it has time counters; an end-step trigger removes one | [05 casting](../hld/05-cast-resolve.md), [06 layers](../hld/06-layers.md), [07 replacement](../hld/07-replacement.md) | [`IMPENDING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L106) | [`ImpendingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ImpendingAbility.java) |
| Tiered (702.183) | cast option: one mode, its own additional cost | [05 casting](../hld/05-cast-resolve.md) | [`TIERED`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L192) | [`TieredAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/TieredAbility.java) |
| Web-slinging (702.188) | cast option: alternative cost `alt=WebSlinging` plus an object leg (return a tapped creature you control) | [05 casting](../hld/05-cast-resolve.md) | [`WEB_SLINGING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L209) | [`WebSlingingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/WebSlingingAbility.java) |
| Sneak (702.190) | cast option: alternative cost `alt=Sneak`, offered only in the declare blockers step, plus an object leg (return an unblocked attacker); entry tapped and attacking the same defender | [05 casting](../hld/05-cast-resolve.md), [10 combat](../hld/10-combat.md) | [`SNEAK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L172) | [`SneakAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SneakAbility.java) |
| Teamwork (702.194) | cast option: additional optional cost (tap creatures with total power N or more); `teamwork` link bit | [05 casting](../hld/05-cast-resolve.md) | [`TEAMWORK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L191) | [`TeamworkAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/TeamworkAbility.java) |

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

<details>
<summary>Rule map, every rule id to its home: 69 rows</summary>

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.109 | Dash: group title | `gx-front::lower::mech::kw2::dash` lowers real cards; scenario `a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step` (`DashRiderDropped`) | `compile` | follows; gx follows on real cards (1 scn) |
| 702.109a | Dash: alternative cost; haste and return to hand at the next end step | `gx-front::lower::mech::kw2::dash` lowers real cards to `Casting::AlternativeCost` and `Casting::DashRider` (`gx-compile::casting` `Rows.rider`, served as `Program::alt_rider`); as the spell resolves `gx-core::control::cast::origin::rider` reads the paid alternative cost (`facts::ALT`), writes the once-only next-end-step record (routine `DASH_RETURN`, `trigger::inherent`) and stages the `ALT_HASTE` mark `gx-view::ce::riot` reads as haste; scenarios `a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step` (`DashRiderDropped`, `AltHasteIgnored`, `DashReturnSacrifices`) and `a-real-dash-creature-cast-for-its-mana-cost-stays` (`AltRiderIgnoresPayment`) | `decision` | follows; gx follows on real cards (2 scn) |
| 702.113 | Awaken: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.113a | Awaken: alternative cost; the land-animating spell ability | `gx-core::control::cast` 601.2b alternative cost choice | `decision` | follows; gx unbuilt |
| 702.113b | Awaken: the land target exists only if the awaken cost is chosen | `gx-core::control::cast` 601.2c target slots from the cost plan | `frame` | follows; gx unbuilt |
| 702.117 | Surge: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.117a | Surge: alternative cost if you or a teammate cast another spell this turn | `gx-view::cast_cand` permission check on `CAST_TALLY` | `check` | follows; gx unbuilt |
| 702.119 | Emerge: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.119a-702.119b | Emerge and emerge from a quality: alternative cost with a sacrifice, reduced by its mana value | `gx-core::control::cast` 601.2b alternative cost choice with an object leg | `decision` | follows; gx unbuilt |
| 702.119c | Emerge: choose at 601.2b, sacrifice at 601.2h | `gx-core::cost` payment order | `op` | follows; gx unbuilt |
| 702.120 | Escalate: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (escalate-charges-per-extra-mode) |
| 702.120a | Escalate: an additional cost per extra mode | `gx-core::control::cast::modes` surcharge (`ModePick::surcharge`) once per chosen mode past the first, joined to the total at stage 5 (601.2f) | `op` | follows; gx follows (1 scn) |
| 702.125 | Undaunted: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.125a-702.125b | Undaunted: {1} less per opponent; departed players not counted | `gx-core::cost` total cost (601.2f), reduction over live seats | `op` | follows; gx unbuilt |
| 702.125c | Undaunted: instances are cumulative | keyword `independent` | `compile` | follows; gx unbuilt |
| 702.126 | Improvise: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (improvise-taps-artifacts-for-generic) |
| 702.126a-702.126b | Improvise: tap artifacts for generic after the total is locked; not an alternative or additional cost | `gx-core::control::cast::convoke` (`flag::TAP_PAY` payment actions in `control::pay` and affordability in `cast`); lowering: `gx-front::lower::mech` (`Improvise` to `Casting::Improvise`), `gx-compile::casting` (`flag::TAP_PAY` record, deduplicated for 702.126c) | `op` | follows; gx follows (1 scn); gx follows 702.126b (improvise-taps-artifacts-for-generic) |
| 702.126c | Improvise: instances are redundant | `gx-compile::casting` (`flag::TAP_PAY` deduplication) | `compile` | follows; gx follows |
| 702.132 | Assist: group title | `gx-compile::keyword` keyword row | `compile` | partial: follows with two seats; with more, every other seat is offered in APNAP order instead of; gx unbuilt |
| 702.132a | Assist: another player may pay generic mana | `gx-core::control::choose` payer choice at 601.2g, then that seat's `mana` payment | `decision` | partial: follows with two seats; with more, every other seat is offered in APNAP order instead of; gx unbuilt |
| 702.137 | Spectacle: group title | `gx-front::lower::mech::kw2::spectacle` lowers real cards to `Casting::If(Cond::OpponentHistory(History::LifeLost, Ge, 1), AlternativeCost(cost))`; `gx-compile::routine::m1p::costred` compiles `flag::ALTERNATIVE \| flag::AT_LEAST \| flag::TALLY` with `tally::LIFE_LOST \| tally::ANY_OPPONENT` | `compile` | follows; gx follows on real cards (2 scn) |
| 702.137a | Spectacle: alternative cost if an opponent lost life this turn | `gx-core::control::cast::affinity::holds` reads opponents' `LIFE_LOST` tally (`flag::TALLY`) for `origin::alt_cast` listing and announce; `gx-front::lower::flow` lowers `ObjectState::CostPaid("Spectacle")` to `Cond::AltCostPaid`; scenarios `a-real-spectacle-spell-is-offered-only-after-an-opponent-loses-life` (`SpectacleUnconditional`, `AltCostConditionIgnored`, `OpponentHistoryReadsController`) and `a-real-spectacle-creature-triggers-only-when-cast-for-its-spectacle-cost` (`AltPaidCondIgnored`) | `check` | follows; gx follows on real cards (2 scn) |
| 702.148 | Cleave: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.148a | Cleave: alternative cost | `gx-core::control::cast` 601.2b alternative cost choice | `decision` | follows; gx unbuilt |
| 702.148b | Cleave: the bracket removal is a text-changing effect | `gx-view::ce` layer 3 entry on the spell | `view` | follows; gx unbuilt |
| 702.150 | Compleated: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.150a | Compleated: fewer loyalty counters for each Phyrexian pip paid with life | `gx-core::replace` entry-counters replacement reading the cost plan | `index` | follows; gx unbuilt |
| 702.152 | Blitz: group title | `gx-front::lower::mech::kw2::dash` lowers real cards; scenario `a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card` (`BlitzRiderDropped`) | `compile` | follows; gx partial (open: 702.152b); the title's own part follows on real cards (1 scn) |
| 702.152a | Blitz: alternative cost; haste, dies-draw trigger, sacrifice at the next end step | `gx-front::lower::mech::kw2::dash` lowers real cards to `Casting::AlternativeCost`, `Casting::BlitzRider` and a dies trigger whose "if" is `Cond::AltCostPaid`; `gx-core::control::cast::origin::rider` writes the next-end-step sacrifice (routine `BLITZ_SAC`) and the `ALT_HASTE` haste mark as for dash; scenarios `a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card` (`BlitzRiderDropped`, `BlitzDrawDropped`, `AltHasteIgnored`) and `a-real-blitz-creature-cast-for-its-mana-cost-dies-without-a-draw` (`AltPaidCondIgnored`) and `a-blitzed-creature-another-player-controls-is-not-sacrificed` (`BlitzSacksStolen`: `trigger::inherent::rider_move` sacrifices only a permanent the trigger's controller still controls, CR 701.21a; dash's return needs no control) | `decision` | follows; gx follows on real cards (2 scn) |
| 702.152b | Blitz: one instance per cast; each permanent instance reads its own payment | cost plan `alt` index + linked-ability record (`LinkSet`) per instance | `table` | follows; gx unbuilt |
| 702.153 | Casualty: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.153a | Casualty: optional sacrifice of power N or more; copy the spell when cast | `gx-core::control::cast` 601.2b additional cost choice; cast trigger in `gx-core::trigger` | `decision` | follows; gx unbuilt |
| 702.153b | Casualty: each instance paid and triggers on its own | keyword `independent`, one `addl` bit per instance | `compile` | follows; gx unbuilt |
| 702.157 | Squad: group title | `gx-front::lower::mech::kw2::squad` lowers real cards; scenario `a-real-squad-creature-paid-twice-makes-two-token-copies` (`SquadMakesOne`) | `compile` | follows; gx follows on real cards (3 scn) |
| 702.157a | Squad: repeatable additional cost; entry trigger makes that many token copies | `gx-front::lower::mech::kw2::squad` (through `kickcopy`) lowers a mana squad cost to `Casting::Multikicker` and an enters trigger `If Kicked` that makes `Value::Kicks` token copies of the source (`Effect::CreateTokenCopies`); a face with squad beside kicker, multikicker, entwine, buyback or a second squad refuses `engine:mechanic Squad`, so a squad payment is never read as a kicker's (CR 702.33d); a non-mana squad cost stays refused by name; `gx-core::control::cast` asks the count at 601.2b; a token copy was never cast, so its own trigger reads zero and makes nothing; scenarios `a-real-squad-creature-paid-twice-makes-two-token-copies` (`SquadMakesOne`), `a-real-squad-creature-paid-once-makes-one-token-copy`, `a-real-squad-creature-cast-without-its-cost-makes-no-token` | `decision` | follows; gx follows on real cards (3 scn) |
| 702.157b | Squad: instances paid and counted separately | linked-ability record (`LinkSet`) count per instance | `table` | follows; gx unbuilt |
| 702.166 | Bargain: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.166a-702.166b | Bargain: optional sacrifice of an artifact, enchantment or token; the spell is bargained | `gx-core::control::cast` 601.2b additional cost choice; `bargained` link bit | `decision` | follows; gx unbuilt |
| 702.166c | Bargain: abilities linked to the bargain ability | linked-ability record (`LinkSet`) (607) | `table` | follows; gx unbuilt |
| 702.166d | Bargain: targets of a bargained-only part chosen only if bargained | `gx-core::control::cast` 601.2c target slots from the cost plan | `frame` | follows; gx unbuilt |
| 702.172 | Spree: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.172a | Spree: choose one or more modes, pay each mode's additional cost | `gx-core::control::cast` 601.2b mode choice + `gx-core::cost` total cost (601.2f) | `decision` | follows; gx unbuilt |
| 702.172b | Spree: the plus-sign symbols are reminders only | none | `definition` | follows; gx unbuilt |
| 702.173 | Freerunning: group title | `gx-front::lower::mech::kw2::freerunning` lowers real cards; scenario `a-real-freerunning-spell-is-offered-only-after-assassin-combat-damage` (`FreerunningConditionDropped`, `FreerunningDamageUntallied`) | `compile` | follows; gx follows on real cards (1 scn) |
| 702.173a | Freerunning: alternative cost after combat damage by an Assassin or commander you controlled | `gx-front::lower::mech::kw2::freerunning` lowers real cards to `Casting::If(Compare(TurnHistory(One(You), FreerunningDamage), Ge, 1), AlternativeCost)` (`gx-compile::routine::m1p_costred` sets `flag::ALTERNATIVE`, `flag::AT_LEAST`, `flag::TALLY` with `tally::FREERUNNING_DAMAGE`); `gx-core::act::tally` writes `FREERUNNING_DAMAGE` for the controller of an Assassin or commander dealing combat damage to a player (CR 510.2, 903.3); `gx-core::control::cast::affinity::holds` gates the alternative cost; scenarios `a-real-freerunning-spell-is-offered-only-after-assassin-combat-damage` (`FreerunningConditionDropped`, `FreerunningDamageUntallied`) and `a-real-freerunning-spell-is-enabled-by-commander-combat-damage` (`FreerunningIgnoresCommander`) | `check` | follows; gx follows on real cards (2 scn) |
| 702.174 | Gift: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx partial: 702.174c ("gives a gift" triggers), 702.174g (extra turn) and 702.174i open; lowered (`gx-front::lower::gift`) |
| 702.174a-702.174b | Gift: optional additional cost of choosing an opponent; the gift effect on entry or first on resolution | `gx-core::control::cast::gift` 601.2b announce, `facts::id::GIFT` and `REF_SEAT` on the stack object (D-ARCH1); an enters trigger tests `cond::GIFT_PROMISED` (601.2b, 603.4) | `decision` | follows; gx follows (2 scn) |
| 702.174c | Gift: "gives a gift" triggers on the gift resolving | `gx-state::event` `Act` (gift given) for `trig_index` | `event` | follows; gx unbuilt |
| 702.174d | Gift a Food: the chosen player creates a Food | `gx-front::lower::gift` lowers a real card's gift instructions for `PlayerRef::GiftedPlayer` (`gx-front::lower::filter`), read from the facts word by `gx-compile::routine`; scenario `a-real-gift-of-a-food-gives-the-chosen-player-a-food`, mutant `GiftToCaster` (`cr_compile_kw2b`) | `compile` | follows; gx follows (a-real-gift-of-a-food-gives-the-chosen-player-a-food) |
| 702.174e | Gift a card: the chosen player draws a card | `gx-front::lower::gift` lowers a real card's gift instructions for `PlayerRef::GiftedPlayer` (`gx-front::lower::filter`), read from the facts word by `gx-compile::routine`; scenario `a-real-gift-of-a-card-makes-the-chosen-player-draw`, mutant `GiftToCaster` (`cr_compile_kw2b`) | `compile` | follows; gx follows (a-real-gift-of-a-card-makes-the-chosen-player-draw) |
| 702.174f | Gift a tapped Fish: the chosen player creates a tapped 1/1 blue Fish | `gx-front::lower::gift` lowers a real card's gift instructions for `PlayerRef::GiftedPlayer` (`gx-front::lower::filter`), read from the facts word by `gx-compile::routine`; scenario `a-real-gift-of-a-tapped-fish-gives-the-chosen-player-a-tapped-fish`, mutant `GiftToCaster` (`cr_compile_kw2b`) | `compile` | follows; gx follows (a-real-gift-of-a-tapped-fish-gives-the-chosen-player-a-tapped-fish) |
| 702.174g | Gift an extra turn: the chosen player takes an extra turn after this one | `gx-front::lower::gift` | `compile` | follows; gx unbuilt: `KeywordAction::TakeExtraTurn` refuses |
| 702.174h | Gift a Treasure: the chosen player creates a Treasure | `gx-front::lower::gift` lowers a real card's gift instructions for `PlayerRef::GiftedPlayer` (`gx-front::lower::filter`), read from the facts word by `gx-compile::routine`; scenario `a-real-gift-of-a-treasure-gives-the-chosen-player-a-treasure`, mutant `GiftToCaster` (`cr_compile_kw2b`) | `compile` | follows; gx follows (a-real-gift-of-a-treasure-gives-the-chosen-player-a-treasure) |
| 702.174i | Gift an Octopus: the chosen player creates an 8/8 blue Octopus | `gx-front::lower::gift` | `compile` | follows; gx unproven: the release's one card refuses other clauses |
| 702.174j | Gift: the gift happens before the other spell abilities; nothing if the spell leaves first | `gx-core::control::cast::gift` announces the gift after the kickers, before modes and X; `gx-front::lower::gift` puts the gift in the first `If` (M1L-23b) | `compile` | follows; gx follows (1 scn) |
| 702.174k, 702.174m | Gift: promised; targets of a promised-only part chosen only if promised | `gx-core::control::cast::gift` skips a `Target::gift_only` slot until `facts::id::GIFT` is set (601.2c) and `gx-core::control::cast::announce::gift_dead_end` omits and refuses the promise when a required gift-only target has no legal candidate (734.1, mutant `gift-dead-end-unchecked` killed by `a-gift-with-no-legal-gift-only-target-is-not-offered`); `gx-front::lower::gift` puts those slots after every plain target and reads `Cond::GiftPromised`; 702.174k: the declared gift is the promise, recorded as `facts::id::GIFT` (scenarios `a-promised-gift-is-given-first` and `a-real-gift-of-a-card-makes-the-chosen-player-draw`, mutant `GiftNeverPromised`, `cr2_costs`) | `frame` | follows; gx follows (1 scn); gx follows 702.174m (2 scn: `a-gift-only-target-is-chosen-only-when-promised`, `a-gift-with-no-legal-gift-only-target-is-not-offered`); gx follows 702.174k (2 scn, one a real card) |
| 702.175 | Offspring: group title | `gx-compile::keyword` keyword row | `compile` | partial: First instance only; gx unbuilt |
| 702.175a | Offspring: optional additional cost; entry trigger creates a 1/1 token copy | `gx-core::control::cast` 601.2b additional cost choice; entry trigger | `decision` | partial: First instance only; gx unbuilt |
| 702.175b | Offspring: instances paid and trigger separately | keyword `independent`, one `addl` bit per instance | `compile` | partial: First instance only; gx unbuilt |
| 702.176 | Impending: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.176a | Impending: alternative cost, enter with time counters, not a creature while it has them, one removed each end step | `gx-core::control::cast` 601.2b alternative cost choice; `gx-core::replace` entry counters; `gx-view::ce` layer 4 entry | `decision` | follows; gx unbuilt |
| 702.183 | Tiered: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.183a | Tiered: choose one mode, pay its additional cost | `gx-core::control::cast` 601.2b mode choice + `gx-core::cost` total cost (601.2f) | `decision` | follows; gx unbuilt |
| 702.188 | Web-slinging: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.188a | Web-slinging: alternative cost returning a tapped creature you control | `gx-core::control::cast` 601.2b alternative cost choice with an object leg | `decision` | follows; gx unbuilt |
| 702.190 | Sneak: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.190a | Sneak: cast in your declare blockers step by returning an unblocked attacker | `gx-view::cast_cand` permission check on the `Step` frame and the attacker set | `check` | follows; gx unbuilt |
| 702.190b | Sneak: the permanent enters tapped and attacking the same defender | `gx-core::control::combat` add-attacker without declaring (506.3a) | `frame` | follows; gx unbuilt |
| 702.194 | Teamwork: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.194a-702.194b | Teamwork: optional cost of tapping creatures with total power N; cast using teamwork | `gx-core::control::cast` 601.2b additional cost choice with an object leg; `teamwork` link bit | `decision` | follows; gx unbuilt |
| 702.194c | Teamwork: targets of a teamwork-only part chosen only if used | cost plan `addl` bit read by 601.2c target slots | `frame` | follows; gx unbuilt |
| 702.196 | Beam me up: group title (new at the 2026-11-06 pin) | `gx-compile::keyword` keyword row | `compile` | unknown: not located; gx unbuilt; gx n/a: group title |
| 702.196a | Beam me up: cast an instant or sorcery from the graveyard for an alternative cost plus returning a creature you control to hand; exiled instead of going anywhere else | `gx-view::cast_cand` graveyard permission; `gx-core::cost` alternative cost with an object leg; `gx-core::replace` exile-instead replacement | `decision` | unknown: not located; gx unbuilt; gx not-impl: beam me up not built; no graveyard cast with a return cost |
| 702.196b | Beam me up: a creature that can't be beamed up can't pay the return part | `gx-core::cost` object-leg candidate filter | `check` | unknown: not located; gx unbuilt; gx not-impl: beam me up not built |

</details>

## How the reference engines do it

![Costs group: keywords (of 24) each engine names: gorge all ids follow 22, Forge Keyword 23, XMage class 24, phase.rs Keyword 23.](img/702-b-costs-3.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`altCastModes`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/altcast_modes.go), [`assistAsk`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/assist.go), [`offspringRawParam`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/offspring.go) | follows 73 of 78 ids, partial 5, unknown 3 | Assist offers every other seat in APNAP order instead of the one player the caster chooses (702.132, beyond two seats); offspring reads only the first instance (702.175b). |
| Forge | [`AlternativeCost` enum](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/spellability/AlternativeCost.java#L3), [`SpellAbilityRestriction` gates](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/spellability/SpellAbilityRestriction.java#L388), [`Player.hasSurge`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2112) | surge and spectacle correct | Each alternative cost is a copied spell ability tagged with an enum value; one restriction method gates them, surge on any spell cast this turn by the caster's team, spectacle on opponents' life lost this turn. Not limited to the hand, as 702.117a requires. |
| XMage | [`SurgeAbility.canActivate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SurgeAbility.java#L48) | surge correct | A separate `SpellAbility` per alternative cost; surge scans every player in range who is not an opponent through a spells-cast watcher. Teammates are found by "not an opponent", which matches 810 teams. |
| phase.rs | [surge candidate](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/casting.rs#L9338), [`AlternativeCastKeyword`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L12375) | surge partial | Surge is offered only when the card is in the hand (`obj.zone == Zone::Hand`); 702.117a sets no zone, so a surge card cast from another zone by a permission loses the option. The teammate scan reads a per-player spells-cast list. |

What gaussian takes: Forge's one-enum view of alternative costs (our `alt`
index) and XMage's "not an opponent" teammate test; what it avoids: a gate
tied to one zone, and a copied spell ability per option (the option is a
row, the spell is one object).

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Two-Headed Giant: surge enabled by the teammate's spell | 702.117a |
| Surge card cast from exile under a cast permission keeps the surge option | 702.117a |
| Emerge sacrificing a 5-mana-value creature reduces the cost by 5; the sacrifice happens at 601.2h | 702.119a, 702.119c |
| Undaunted in a four-player game after one opponent left: {2} less, not {3} | 702.125a-b |
| Improvise taps an artifact after a cost reduction is applied | 702.126a-b |
| Bargained spell with a bargain-only target: no target chosen when not bargained | 702.166d |
| Blitz and dash on one card: only one alternative cost may be used | 702.152b, 118.9a |
| Two offspring instances, both paid: two token copies | 702.175b |
| Sneak cast during declare blockers enters attacking the returned creature's defender | 702.190a-b |
| Assist in a four-player game: the caster chooses one payer | 702.132a |

</details>
