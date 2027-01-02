# CR 116 Special Actions and CR 117 Timing and Priority

Priority is the `Priority` frame of the control stack; special actions are
legal actions of that frame that run a routine without using the stack and
leave the same seat holding priority. Timing permissions (instant speed,
sorcery speed) are columns of the `cast_cand` view that `gx-core::legal` reads.
Mechanism: [turn, priority and the control stack](../hld/04-control-stack.md);
casting: [05](../hld/05-cast-resolve.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 116 from Priority frame to push frame, reset: 10 boxes, coloured steps, decisions and stores.](img/116-117-special-actions-priority-1.svg)

The legal list holds Pass, special actions, and the casts and activations of
`cast_cand`. A pass adds one to the pass counter and moves priority to the next
live seat; when every live seat has passed in a row, the top of the stack resolves
or, on an empty stack, the step ends (500.2). A special action runs its routine with
no stack, and it or a cast or activation resets the pass counter and keeps the
holder; state-based actions and triggers then run before priority returns (117.5).

| Facet | Read | Written |
|---|---|---|
| `CONTROL` (Priority registers) | yes | `FrameSet` |
| `STACK` | yes, empty test for sorcery timing and 117.4 | by casts and resolution |
| `TURN` (step, active seat) | yes, timing | no |
| `ZONE`, `CHARS_TYPES` of hand cards | through `cast_cand` | no |

Cost per pass: one dispatch and a `legal` count over `cast_cand`. Special
actions are one routine each, compiled from the keyword that grants them.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 116 | Group title | none | `definition` | none |
| 116.1 | Special actions use no stack; not turn-based or state-based actions | `gx-core::legal` special-action rows of the Priority decision | `decision` | follows; gx follows |
| 116.2 | The list of special actions | `gx-core::legal` | `decision` | follows; gx not-impl (116.2 not-impl) |
| 116.2a | Playing a land; land-play count and timing | `gx-core::legal` land row with `cast_cand` timing and a `TALLY` land count | `decision` | follows; gx follows (3 scn): `scenarios/305/a-face-down-permanent-keeps-an-exiled-land-offered.scn` |
| 116.2b | Turning a face-down creature face up | `gx-core::control::special` `turn_face_up` (manifest, cloak, morph and disguise alike) and the `TurnFaceUp` event | `compile` | partial: manifest and cloak paths never reached |
| 116.2c | Action that ends a continuous effect or stops a delayed trigger | `gx-core::control::special::end_effect` lists the action (`END_EFFECT`) whenever the player whose effect it is has priority and can pay; scenarios `a-real-quick-leech-taken-by-another-player-is-paid-for-by-the-first` (mutant `HolderEndsThePaidEffect`) and `a-real-dread-leech-ends-its-effect-in-response-to-a-spell-at-an-enchantment` (`PaidEffectNeverEnds`) | `frame` | unknown: not reached; gx partial: a payment ends an effect; no special action stops a delayed trigger |
| 116.2d | Action to ignore a static ability for a duration | `gx-compile::routine` ignore-action row, `CeAdd` for the duration | `compile` | unknown: not reached; gx not-impl: no special action ignores a static ability (`gx-core::control::special`) |
| 116.2e | The one card that may be discarded at instant speed | `gx-compile::keyword` card-specific special action | `compile` | unknown: not reached; gx not-impl: no discard-at-instant-speed special action (`gx-core::control::special`) |
| 116.2f | Exiling a suspend card from hand | `gx-core::control::special::suspend` (the special action, listed with the land plays and turn-ups in code order); scenarios `a-real-suspend-card-is-exiled-with-its-time-counters` (mutant `SuspendNoCounters`) and `a-real-suspend-card-waits-for-its-owners-main-phase` (`SuspendAnyTime`) | `compile` | follows; gx follows: a real suspend card is exiled from hand with its time counters, without the stack |
| 116.2g | Putting a chosen companion into hand for {3} | `gx-compile::keyword` companion, `ZoneMove` from outside the game | `compile` | not-impl; gx not-impl: no scenario cites it |
| 116.2h | Foretelling a card from hand | `gx-core::control::special::foretell` (the special action, listed with the land plays, turn-ups and suspends in code order); scenario `a-real-foretell-card-is-exiled-face-down-for-two` (mutant `ForetoldFaceUp`) | `compile` | follows; gx follows: a real foretell card is exiled from hand face down for {2}, without the stack |
| 116.2i | Rolling the planar die | `gx-core::control::priority` special action, `ROLL` op; plan: [15](../hld/15-everything-in.md) | `deferred` | not-impl |
| 116.2j | Turning a conspiracy face up | `gx-core::control::priority` special action, `TurnFaceUp`; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 116.2k | Plotting a card from hand | `gx-core::control::special::plot` (the special action, listed with the land plays, turn-ups, suspends and foretells in code order, in the holder's own main phase with the stack empty); scenarios `a-real-plot-card-is-exiled-face-up-for-its-plot-cost` (mutant `PlotNotExiled`) and `a-real-plot-card-waits-for-its-owners-main-phase-and-an-empty-stack` (`PlotAnyTime`) | `compile` | follows; gx follows: a real plot card is exiled from hand face up for its plot cost, without the stack |
| 116.2m | Unlocking a locked half | `gx-core::control::special::room` lists the unlock (`UNLOCK_LEFT`, `UNLOCK_RIGHT`) in its controller's main phase with an empty stack; scenario `an-unlock-waits-for-its-controllers-main-phase-and-an-empty-stack`, engine point `unlock-any-time`; the `UnlockDoor` effect compiles and is a different thing from this action: it pays nothing (709.5f) | `frame` | follows; gx partial: real Rooms lower and compile; the unlock effect (709.5f) is built |
| 116.3 | After a special action, that player receives priority | `gx-core::control::priority` resume: holder unchanged, passes 0 | `frame` | follows; gx follows |
| 117 | Group title | none | `definition` | none |
| 117.1 | Priority decides who may act unless an effect instructs | `gx-core::control::priority` | `frame` | follows; gx follows (1 scn): `scenarios/117/a-seat-with-priority-may-activate-a-mana-ability-any-time-it-pays.scn` |
| 117.1a | Instant any time with priority; others main phase, empty stack | `gx-view::cast_cand` timing column | `view` | follows; gx follows |
| 117.1b | Activated abilities any time with priority | `gx-view::cast_cand` activation rows | `view` | follows; gx follows |
| 117.1c | Special-action timing | `gx-core::legal` per-action timing flag; the turn-face-up special action is offered with a spell on the stack (`scenarios/708/a-face-down-creature-turns-up-at-any-priority.scn`) | `decision` | follows; gx follows (1 scn): `scenarios/708/a-face-down-creature-turns-up-at-any-priority.scn` |
| 117.1d | Mana abilities with priority, while paying, or when asked | `gx-core::mana` mana-ability rows in Priority and Cast payment decisions | `decision` | follows: no manual mana abilities at priority; gx follows |
| 117.2 | Other abilities and actions happen without priority | `gx-core::control` frame order | `frame` | follows; gx n/a |
| 117.2a | Triggers can trigger at any time; put on the stack at the next priority | `gx-core::trigger` pending records, put on the stack by `gx-core::control::trigger` | `index` | follows; gx follows: every game's trigger path records a trigger as its event happens (a cast, an activation cost, a resolution) and puts it on the stack at the next priority; scenarios `triggered-abilities-trigger-while-casting-activating-and-resolving`, `every-triggered-ability-waits-and-goes-on-the-stack-at-the-next-priority` |
| 117.2b | Static abilities apply continuously | `gx-view::ce` | `view` | follows; gx n/a |
| 117.2c | Turn-based actions happen as steps begin, before priority | `gx-core::control::step` `pc::ACTIONS` (`step.rs:12,418`) | `frame` | follows; gx follows |
| 117.2d | State-based actions happen before priority | `gx-core::control::sba` | `frame` | follows; gx follows |
| 117.2e | Resolving objects may ask for choices or mana abilities | `gx-core::control::choose` above `Resolve` | `frame` | follows; gx n/a |
| 117.3 | Who has priority | `gx-core::control::priority` holder register and pass step (`priority.rs:80,353`) | `frame` | follows; gx follows |
| 117.3a | Active player gets priority as most steps begin | `gx-core::control::step` pushes Priority with holder = active | `frame` | follows; gx follows |
| 117.3b | Active player gets priority after a resolution | `gx-core::control::resolve` pop sets holder = active | `frame` | follows; gx follows |
| 117.3c | Casting, activating or a special action keeps priority | `gx-core::control::priority` resume | `frame` | follows; gx follows |
| 117.3d | Passing moves priority to the next player; announce floating mana | `gx-core::control::priority` resume Pass | `frame` | follows; gx follows |
| 117.4 | All pass in succession: resolve the top object or end the step | `gx-core::control::priority` pass counter | `frame` | follows; gx follows |
| 117.5 | SBAs and triggers repeat before each priority | `gx-core::control::priority` pushes `Sba` then `TriggerOrder` until both are empty | `frame` | follows; gx follows |
| 117.6 | Shared team turns: teams hold priority | `gx-core::control::priority` team pass counter; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 117.7 | A newer spell or ability resolves first | `gx-core::control::priority` `stack_top` | `frame` | follows; gx follows |

## How the reference engines do it

![CR 116 and 117: ids (of 37) each engine's source names or follows: gorge follows 27, phase.rs cites 24, XMage cites 4, Forge cites 1.](img/116-117-special-actions-priority-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`handlePriority`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/legal_priority.go#L29), [`priorityRound`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L840), [`drainTriggers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L920) | follows 27 of 35 rows, partial 1, not-impl 2, unknown 3, n/a 2 | Coverage rows: 116.2b's manifest and cloak paths never reached; companion (116.2g) and the planar die (116.2i) are absent; 117.1d offers no manual mana abilities at priority. |
| Forge | [`mainLoopStep`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1039) | 117.4 correct; others not established | The pass round ends when priority would return to `pFirstPriority` ([1129](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1129)), which is reset to the acting player whenever someone plays a spell or ability. |
| XMage | [`playPriority`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1719) | 117.4 and 117.5 correct; others not established | State-based actions and triggers run (`checkStateAndTriggered`) before each player's priority; `allPassed` with a nonempty stack resolves and then resets every passed flag. |
| phase.rs | [`handle_priority_pass`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/priority.rs#L43) | not established | Cites 24 of the ids; the pass outcome counts consumed stack entries exactly; behaviour not traced for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Play a land in the main phase with an empty stack, then cast a sorcery without passing | 116.2a, 116.3, 117.1a |
| Try to play a land with an ability on the stack: not offered | 116.2a, 117.1a |
| Turn a morph face up in response to removal: no stack object, the removal still resolves | 116.2b, 116.1 |
| Turn a face-down creature up with an empty stack, then again with a spell on the stack: no pass needed | 116.2b, 708.7 |
| Three of four seats pass, the fourth casts an instant; all four must pass again | 117.4, 117.3c |
| A creature dies to an SBA while a trigger waits: SBA, trigger put, then priority | 117.5, 117.2d |
| Plot a card, then later cast it free on a later turn at sorcery timing (not written: no plot special action) | 116.2k |

</details>
