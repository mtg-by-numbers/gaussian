# CR 613 Interaction of Continuous Effects

The layer system is the `gx-view::derive` layer walk: every effect part names
one layer or sublayer (`1a` to `7d`, `player`, `rules`), each applies CDA entries
first, then timestamp order corrected by the dependency graph, and the walk
runs only over the re-derive set. Timestamps are written by `gx-state::event`.
Mechanism: [continuous effects and layers](../hld/06-layers.md); layer 1
inputs: [copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 613 | Group title | none | `definition` | none |
| 613.1 | Characteristics start from the object and apply effects layer by layer | `gx-view::derive` layer walk from layer-0 values | `view` | follows; gx follows (2 scn) |
| 613.1a | Layer 1: copiable values | `gx-view::chars` sublayers 1a and 1b; a resolving copy effect's values and layer-1a part in `gx-compile::layout::copy` (`COPY_VALUE`, then the effect's `ADD_EFFECT` with the part; `gx-core::exec::copy_value` reads them) | `view`; evidence `a-creature-becomes-a-copy-until-end-of-turn` | partial: copy as face swap; gx unbuilt |
| 613.1b | Layer 2: control | `gx-view::derive` layer 2, output `CHARS_CONTROLLER`; the store follows it to a fixed point through `ControlChange` batches (`gx-core::control::follow::sync`, 06 "Control follow") | `view` | follows; gx follows (2 scn) |
| 613.1c | Layer 3: text | `gx-view::derive` layer 3, output text map | `view` | follows; gx unbuilt |
| 613.1d | Layer 4: types | `gx-view::derive` layer 4; `gx-compile::cda::part` static type and creature-type parts | `view` | follows; gx follows (`an-aura-makes-a-vanilla-three-three`) |
| 613.1e | Layer 5: colours | `gx-view::derive` layer 5; `gx-compile::cda::part` static colour parts | `view` | follows; gx follows (`an-aura-makes-a-vanilla-three-three`) |
| 613.1f | Layer 6: abilities, keyword counters, can't-have | `gx-view::derive` layer 6; `gx-compile::cda::part` static ability-loss parts; keyword counters as entries stamped by 613.7c | `view` | partial: keyword counters lose regardless of stamp; gx follows (`an-aura-makes-a-vanilla-three-three`) |
| 613.1g | Layer 7: P/T | `gx-view::derive` sublayers 7a to 7d | `view` | partial: 7d gaps; gx follows (1 scn) |
| 613.2 | Sublayers of layer 1, each in timestamp order | `gx-view::ce` sublayer order for 1a, 1b (1a entries sort first, CR 613.2a); a resolving copy effect's `COPY_VALUE` and part in `gx-compile::layout::copy` | `view`; evidence `copy-effects-apply-in-timestamp-order-before-face-down` | partial: as-enters copiable P/T unchecked; gx unbuilt |
| 613.2a | 1a: copy effects and copiable-value changes | `gx-view::chars` sublayer 1a over `CopyVal`; a resolving copy effect in `gx-compile::layout::copy` (`COPY_VALUE` packs the object's values as the effect begins, `gx-core::exec::copy_value`; the `ADD_EFFECT` part applies them) | `view`; as-enters P/T copiable effects: not built (owner question, scope-core-1204); evidence `copy-effects-apply-in-timestamp-order-before-face-down`, `a-copy-of-a-copied-creature-takes-the-copied-values` | partial: as-enters copiable P/T unchecked; gx unproven |
| 613.2b | 1b: face-down profile | `gx-view::chars` sublayer 1b (`chars::base` seeds the profile's name, types, size and keywords for a face-down slot, and `chars::copy` reapplies it after 1a) | `view` | follows: gx follows (1 scn): two face-down permanents of different cards are both the nameless profile (`scenarios/613/a-face-down-permanent-has-no-name.scn`) |
| 613.2c | After layer 1, the result is the copiable values | `gx-view::chars` `CHARS_COPY`: a copy effect reads the entry's copy value, never the card under it | `view` | follows: gx follows (1 scn): a creature that copies a face-down permanent is the 2/2 profile (`scenarios/613/a-copy-takes-the-face-down-profile.scn`) |
| 613.3 | Layers 2 to 6: CDAs first, then timestamp order | `gx-view::ce` layer order sort key (cda, ts, order) | `view` | follows; gx follows (1 scn) |
| 613.4 | Sublayers of layer 7, each in timestamp order | `gx-view::ce` sublayer order for 7a to 7d | `view` | partial: 7d gap; gx follows (1 scn) |
| 613.4a | 7a: CDA P/T | `gx-view::derive` sublayer 7a; `Op::SetPtCount` (a counted CDA over the battlefield, the hand, or the battlefield and every graveyard: `COUNT_PLUS_YARD`, 107.1a) | `view` | follows; gx follows (2 scn) |
| 613.4b | 7b: set P/T, base P/T | `gx-view::derive` sublayer 7b; `gx-compile::cda::part` static base-size parts | `view` | follows; gx follows (`an-aura-makes-a-vanilla-three-three`) |
| 613.4c | 7c: modify P/T and P/T counters | `gx-view::derive` sublayer 7c; counters as one entry per kind; `gx-view::chars` `Op::Double` for a static that doubles the size the earlier effects made; `gx-compile::effects` for a one-shot doubling: one `ADD_EFFECT` per object, a `ModPt` of that object's power and toughness read into the X registers as the effect begins (701.10b, 611.2c); `Op::ModPtCount` for a static pump of one count per counted object (`gx-compile::count`, 107.1a), or of the greatest mana value among the controller's commanders in whatever zone they are, the stack included (`COUNT_CMDR_MV`: 202.3, 903.3, 903.3e); the counted set skips its own source or its host (`COUNT_OTHER_SOURCE`, `COUNT_OTHER_ATTACHED`), counts untapped objects only (`COUNT_UNTAPPED`), one keyword (`COUNT_KEYWORD_SHIFT`) and the types a counted object must have none of (`COUNT_TYPES_NOT_SHIFT`), and a hand count of its host's controller reads `COUNT_HAND_HOST`; a count of untapped objects reads a status bit, so `ce` sets `head::special::STATUS_SCOPE` for it and a tap alone re-walks the board instead of patching the slot's status (611.3a, 110.5) | `view` | follows; gx follows (5 scn) |
| 613.4d | 7d: switch | `gx-view::derive` sublayer 7d | `view` | follows; gx follows (1 scn) |
| 613.5 | The system is applied continuously and automatically | `gx-view::derive::pull` refreshes `chars` before any read; scenario `a-static-effect-ends-when-its-source-leaves` (the pump is gone the moment its source is exiled), killed by engine point `layers-not-reapplied` (`R5Misc`) | `view` | follows; producer `gx-front::lower` statics (`gx-front::lower::statics` lowers a static pump to the layer entries `gx-view::chars` applies) |
| 613.6 | An effect with parts in several layers applies each in its own; once started it continues to the same objects | `gx-view::derive` `started` bit and fixed members across layers | `view` | partial: per-layer approximations for multi-layer effects; gx follows (1 scn) |
| 613.7 | Timestamp order within a layer | `gx-view::ce` layer order | `view` | follows; gx follows (1 scn) |
| 613.7a | A static's effect takes the later of its object's and its granting effect's stamps | `gx-view::ce` entry stamp; restamp keeps relative order | `view` | partial: grant's own stamp ignored; gx follows (1 scn) |
| 613.7b | A resolution effect is stamped when created | `gx-state::event` `CeAdd` | `event` | follows; gx follows (1 scn) |
| 613.7c | Counters are stamped; a new counter of a kind already present shares its stamp | `gx-state::event` `AddCounters` keyword-counter restamp (`a-new-keyword-counter-restamps-the-old-ones`, engine point `keyword-counter-keeps-stamp`) | `event` | partial: keyword counters at base; gx unproven |
| 613.7d | Entering a zone stamps the object | `gx-state::event` `ZoneMove` | `event` | follows; gx follows (1 scn) |
| 613.7e | Attaching stamps the Aura, Equipment or Fortification | `gx-state::event` `Attach` (`fold_attach` assigns a fresh timestamp) | `event` | follows; gx follows (1 scn) |
| 613.7f | Turning face up or down stamps the permanent | `gx-state::event` `TurnFaceUp`, `TurnFaceDown` (`fold_turn_face_up`, `fold_turn_face_down` assign a fresh timestamp) | `event` | follows; gx follows (1 scn) |
| 613.7g | Transforming or converting stamps the permanent | `gx-state::event` `SetFace` (`fold_set_face` assigns a fresh timestamp for transform and convert) | `event` | follows; gx follows (1 scn) |
| 613.7h | Plane, phenomenon and scheme cards are stamped when turned face up | `gx-state::event` `TurnFaceUp` in the command zone | `event` | unknown: variant cards; gx unbuilt; gx n/a: plane, phenomenon and scheme cards (Planechase, Archenemy) not modelled |
| 613.7i | Vanguard cards are stamped at game start | `gx-core::control::game` start | `event` | unknown: vanguard start-of-game timestamp untraced; gx unbuilt; gx n/a: Vanguard not modelled |
| 613.7j | Conspiracies are stamped at game start and again when turned face up | `gx-core::control::game` start; `TurnFaceUp` | `event` | unknown: conspiracy start and turn-up timestamps untraced; gx unbuilt; gx n/a: conspiracy cards (draft-matters) not modelled; `scenarios/variant-only.txt` (D-PB2) |
| 613.7k | Stickers are stamped when put on, and again when their object is | `gx-state::event` sticker record stamp | `event` | unknown: sticker timestamp assignment untraced; gx unbuilt; gx n/a: Un-set stickers not modelled; `scenarios/variant-only.txt` (D-PB2) |
| 613.7m | Simultaneous stamps: APNAP, each player choosing their own order | `gx-core::control::choose` stamp order decision, then `gx-state::event` | `decision` | unknown: APNAP ordering for simultaneous timestamps untraced; gx unproven; gx partial: `gx-view::ce::stamp::stamp_order` (APNAP, then chosen order) is tested in `gx-view/tests/ce_durations.rs` but no engine path calls it |
| 613.7n | An object's own statics are stamped before a simultaneous resolution effect on it | `gx-state::event` stamp assignment order | `event` | unknown: static-before-resolution simultaneous timestamp order untraced; gx unproven; gx partial: stamps follow event emit order; no explicit static-before-resolution ordering or test (code read) |
| 613.8 | Dependency can override timestamp order | `gx-view::ce` dependency graph per layer; `gx-view::chars::dep` (layers 2, 4, 5, 6 and 7, layer 5 in `gx-view::chars::dep::colours`) (scenario `an-older-power-threshold-effect-waits-for-the-newer-pump`, scoped mutant `PtDependencyIgnored`) | `view` | follows: layers 2, 4, 6 and 7; evidence `a-later-control-effect-moves-an-earlier-control-aura`, `an-older-type-filter-effect-waits-for-the-newer-type-changer`, `a-type-loop-falls-back-to-timestamp-order`, `a-gated-control-effect-waits-for-the-control-change-its-count-needs`, `a-gated-control-effect-loop-falls-back-to-timestamp-order`, `a-lord-that-loses-its-ability-grants-nothing-whatever-the-timestamps`, `a-newer-lord-ability-removal-does-not-undo-an-older-grant-it-does-not-reach`, `an-older-power-threshold-effect-waits-for-the-newer-pump`, `a-keyword-filtered-grant-waits-for-the-newer-keyword-grant`, `crates/gx-view/tests/layer6_keyword_filter.rs`, `crates/gx-view/tests/layer2_dependency.rs`, `crates/gx-view/tests/layer4_dependency.rs`, `crates/gx-view/tests/layer5_dependency.rs`, `crates/gx-view/tests/layer6_dependency.rs`, `crates/gx-view/tests/layer7_dependency.rs`, `crates/gx-view/tests/controls_at_least_dependency.rs`; gx follows |
| 613.8a | What "depends on" means | `gx-view::ce` candidate mask from program read-sets and write-sets, confirmed by trial; `gx-view::chars::dep` (layers 2, 4, 5, 6 and 7: control-source reach, a layer-2 `CONTROLS_AT_LEAST` count trial, layer-4 type/subtype scope trial, layer-5 colour scope trial, layer-6 ability-removal existence trial and keyword membership trial (`gx-view::chars::dep::keywords`), and layer-7 per-sublayer P/T scope trial, layer 5 in `gx-view::chars::dep::colours`) | `view` | follows: layers 2, 4, 6 and 7; evidence `a-later-control-effect-moves-an-earlier-control-aura`, `an-older-type-filter-effect-waits-for-the-newer-type-changer`, `a-gated-control-effect-waits-for-the-control-change-its-count-needs`, `a-lord-that-loses-its-ability-grants-nothing-whatever-the-timestamps`, `a-newer-lord-ability-removal-does-not-undo-an-older-grant-it-does-not-reach`, `an-older-power-threshold-effect-waits-for-the-newer-pump`, `a-keyword-filtered-grant-waits-for-the-newer-keyword-grant`, `crates/gx-view/tests/layer6_keyword_filter.rs`, `crates/gx-view/tests/chars_layer6_dependency.rs` (a one-slot change keeps the keyword dependency order, incremental equals a rebuild; no scenario because the DSL has no keyword-removal static), `crates/gx-view/tests/layer2_dependency.rs`, `crates/gx-view/tests/layer4_dependency.rs`, `crates/gx-view/tests/layer5_dependency.rs`, `crates/gx-view/tests/layer6_dependency.rs`, `crates/gx-view/tests/layer7_dependency.rs`, `crates/gx-view/tests/controls_at_least_dependency.rs`; the ward replay builds its layer-6 `RemoveAll` strip set whole before it applies any of those entries, so a stripped static never applies (`crates/gx-core/src/trigger/keyword.rs`, `a-stripped-remove-all-does-not-erase-ward`); a layer-6 filter in that replay reads the object's keyword set as the walk holds it at that entry, and the replay itself runs in timestamp order, so a pair of keyword-filtered grants that depend on each other takes CR 613.7 order there (`crates/gx-core/tests/ward_scope_layers.rs`); gx follows |
| 613.8b | Dependents wait for their providers; loops fall back to timestamp | `gx-view::ce` Tarjan SCC over the layer's dependency graph; `gx-view::chars::dep` (layers 2, 4, 5, 6 and 7, layer 5 in `gx-view::chars::dep::colours`: the earliest entry on a loop) | `view` | follows: layers 2, 4, 6 and 7; evidence `a-type-loop-falls-back-to-timestamp-order`, `crates/gx-view/tests/layer2_dependency.rs`, `crates/gx-view/tests/layer4_dependency.rs`, `crates/gx-view/tests/layer5_dependency.rs`, `crates/gx-view/tests/layer6_dependency.rs`, `crates/gx-view/tests/layer7_dependency.rs`; gx unproven |
| 613.8c | Re-evaluate after each application | `gx-view::derive` re-trial of candidate pairs after each pick; `gx-view::chars::dep` (layers 2, 4, 5, 6 and 7, layer 5 in `gx-view::chars::dep::colours`) (scenario `a-dependency-is-reevaluated-after-each-application`, scoped engine point `DependencyWaitsOnce` in `gx-view::chars::dep::layer`) | `view` | follows: layers 2, 4, 6 and 7; evidence `crates/gx-view/tests/layer2_dependency.rs`, `crates/gx-view/tests/layer4_dependency.rs`, `crates/gx-view/tests/layer5_dependency.rs`, `crates/gx-view/tests/layer6_dependency.rs`, `crates/gx-view/tests/layer7_dependency.rs`; gx follows |
| 613.9 | One effect can override another by its result | `gx-view::chars` applies a rules part after the layers, so it reads the types an earlier effect made; scenario `a-rules-effect-reads-what-the-layers-made` (an artifact made a creature in layer 4 is then stopped by a "can't attack" rule), killed by `RulesAppliedEarly` | `view` | follows for result-reads-result between layers and a rules part; later-wins within one layer is 613.7 |
| 613.10 | Effects on players are applied after layers, in timestamp order | `gx-view::derive` `player` pass into seat characteristics | `view` | follows; gx unproven |
| 613.11 | Effects on game rules, in timestamp order | `gx-view::chars` last sweep over rules parts into `ChEntry.flags` bits (combat only); the rules layer runs after layers 1 to 7, so a rules part's scope filter that compares power or toughness is tested on the final values and nothing the part does feeds back into them, and `gx-compile::statics::program_scope` admits such a compare only when every change of the static is a rules-layer part | `view`; evidence `a-rules-part-reads-final-power` | follows; gx follows (3 scn) |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 613: gorge statuses over 41 rows"
  x-axis ["follows", "partial", "unknown", "deviates", "not-impl"]
  y-axis "rows" 0 --> 41
  bar [22, 13, 6, 0, 0]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`abilityDependencyOrder`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/derive.go#L899), [layer-4 order](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/types.go#L231) | partial | Dependency is simulated only in layers 4 and 6 and only against the object being derived; 613.8c is not re-evaluated in layer 6 (coverage note); variant-card stamps unknown. |
| Forge | [`findStaticAbilityToApply`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1273) | 613.8a partial, 613.8b, 613.8c correct | Each pick tries every other static, applies and undoes it, and checks existence, affected set and, in the control layer only, result; simple cycles' edges are removed and the earliest effect with no remaining dependency applies. |
| XMage | [`applyLayer`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L1167), [`isDependentTo`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffectImpl.java#L404) | 613.8a wrong in general | Dependency is a match of tags declared per effect class, not a test of whether applying one changes the other; effects without tags are timestamp-ordered even when they interact. |
| phase.rs | [`dependency_application_order`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10142), [`depends_on`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10695) | 613.8b correct; 613.8a partial | Loops via Tarjan SCC with timestamp order inside and outside providers still waited on. The predicate marks a dependency from the effect kind and what the filter mentions, without checking that applying changes anything. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 18 rows</summary>

| Scenario | Proves |
|---|---|
| A land-animating effect and a later "all lands are Forests"-style type change: dependency orders them | 613.8a, 613.8b |
| A later layer-2 control Aura steals an earlier control Aura from seat 2 for seat 3: dependency orders them so seat 3 controls the enchanted creature (`a-later-control-effect-moves-an-earlier-control-aura`) | 613.8a, 613.1b, 613.7 |
| Three-effect dependency loop in layer 4 | 613.8b |
| An effect that becomes independent after another applies changes the order mid-layer | 613.8c |
| Switch P/T after +1/+1 counters and a pump | 613.4c, 613.4d |
| Base P/T set by an effect, then a pump, then a counter | 613.4b, 613.4c |
| An effect that doubles a creature's power and toughness reads the size the earlier effects made (`a-double-reads-what-earlier-effects-made`) | 613.4c, 613.8b |
| A doubling gives +X/+Y fixed as it begins: counters count, and the bonus stays when an anthem leaves (`doubling-a-creature-with-a-counter-reads-its-full-size`, `a-doubling-bonus-is-fixed-when-it-resolves`) | 701.10b, 611.2c, 613.4c |
| A static pump counts the creature cards in the opponents' graveyards and not its controller's, and a counted size reads the battlefield plus every graveyard (`a-pump-counts-cards-in-opponents-graveyards`) | 613.4c, 613.4a, 611.3a, 107.1a |
| Two Auras attached at once by one player in a chosen order | 613.7e, 613.7m |
| Re-attaching an Equipment to a second host gives it a newer timestamp than a static that entered meanwhile | 613.7e |
| Turning a face-down permanent face up gives it a newer timestamp than a static that entered while it was face down | 613.7f |
| Transforming a double-faced permanent gives it a newer timestamp than a static that entered beforehand | 613.7g |
| A permanent that enters with a characteristic-setting effect and its own static | 613.7n, 611.2e |
| A creature becomes a copy of another until end of turn and is itself again in cleanup (`a-creature-becomes-a-copy-until-end-of-turn`) | 613.1a, 707.2 |
| Two copy effects apply in timestamp order, and 1b applies after 1a to a face-down copy that becomes a copy (`copy-effects-apply-in-timestamp-order-before-face-down`) | 613.2, 613.2a |
| A copy of a creature that is itself a copy takes the copied values (`a-copy-of-a-copied-creature-takes-the-copied-values`) | 613.2a, 707.3 |
| Player hexproof granted by a static, then removed | 613.10 |
| Maximum hand size changed by two effects | 613.11 |
| "Each creature with power 3 or greater doesn't untap" keeps a 2/2 tapped only while an anthem makes it 3/2 (`a-rules-part-reads-final-power`) | 613.11, 502.3 |

</details>
