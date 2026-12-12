//! Scenario files (under `scenarios/`) whose comments still quote rule or card text, sorted,
//! separated by spaces. The list may only shrink: reword a file's comment in your own words and
//! delete its name here. Never add one (a new file that fails the test is fixed, not listed).

pub const KNOWN: &str = "\
102/a-spell-cast-in-an-opponents-turn-triggers-the-watcher.scn 102/the-first-life-gain-during-your-turn-only.scn \
105/a-real-cast-trigger-counts-the-spells-colours.scn 106/a-real-dragon-creature-mana-pays-no-kindred-spell.scn \
106/a-real-land-adds-a-colour-an-opponents-land-could-make.scn 106/a-real-pool-adds-a-type-a-land-you-control-could-make.scn \
106/a-real-red-mana-pays-only-a-creature-spell.scn 106/mana-spent-on-a-subtype-spell-or-its-sources-ability.scn \
106/mana-spent-only-on-a-subtype-spell.scn 107/a-real-payment-of-any-amount-feeds-its-reflexive-trigger.scn \
107/any-number-may-be-a-positive-number-or-zero.scn 107/x-in-resolving-text-is-chosen-as-it-resolves.scn \
109/a-mana-abilitys-controller-is-its-sources-controller.scn 110/a-land-played-this-turn-counts-as-a-land-entering-under-your-control.scn \
110/a-nontoken-permanents-characteristics-are-printed-then-modified.scn 111/a-blood-token-loots-for-a-card.scn 111/a-food-token-gains-three-life.scn \
111/a-gold-token-sacrifices-for-mana.scn 111/a-junk-token-exiles-the-top-card-to-play.scn 111/a-lander-token-fetches-a-basic-land-tapped.scn \
111/a-map-token-makes-a-creature-explore.scn 111/a-mutagen-token-puts-a-counter-on-a-creature.scn \
111/a-powerstone-token-cannot-pay-for-a-nonartifact-spell.scn 111/a-shard-token-scries-then-draws.scn 111/a-treasure-token-sacrifices-for-mana.scn \
111/a-vibranium-token-is-indestructible-and-makes-restricted-mana.scn 111/a-virtuous-role-counts-your-enchantments.scn \
111/a-wicked-role-pumps-and-drains-when-it-dies.scn 112/a-copy-of-a-spell-is-controlled-by-the-player-who-put-it-on-the-stack.scn \
113/a-cards-own-deck-rule-works-before-the-game.scn 113/a-characteristic-set-survives-losing-all-abilities.scn \
113/a-real-aura-grants-an-ability-its-creatures-controller-activates.scn 113/a-real-aura-makes-a-land-with-only-its-granted-mana-ability.scn \
113/a-real-command-zone-trigger-works-from-the-command-zone-and-the-battlefield.scn 113/a-real-granted-ability-and-a-later-loss-of-all-abilities.scn \
113/a-real-granted-mana-ability-on-a-creature-waits-out-sickness.scn 113/a-real-graveyard-ability-works-only-from-its-owners-graveyard.scn \
113/a-real-graveyard-static-works-only-from-its-owners-graveyard.scn 113/a-real-graveyard-trigger-works-only-from-its-owners-graveyard.scn \
113/a-real-spell-grants-an-ability-until-end-of-turn.scn 113/a-real-spell-grants-lands-a-mana-ability-until-end-of-turn.scn \
113/a-real-static-grants-lands-a-mana-ability-that-pays.scn 113/a-real-when-you-cast-this-spell-trigger-resolves-before-the-spell.scn \
113/an-ability-that-allows-a-cast-from-another-zone-works-in-that-zone.scn 113/an-ability-that-changes-how-it-enters-works-as-it-enters.scn \
113/an-activated-ability-is-controlled-by-the-player-who-activated-it.scn 113/sacrificed-source-damage-triggers-filtered-watcher.scn \
113/the-source-of-a-triggered-ability-is-the-object-whose-ability-triggered.scn \
113/the-source-of-an-activated-ability-is-the-object-that-was-activated.scn 115/a-first-target-is-not-offered-if-it-strands-the-second.scn \
118/a-real-cast-trigger-asks-the-caster-to-pay.scn 118/a-sacrifice-replaced-by-exile-still-pays-the-cost.scn \
118/cast-spells-from-your-hand-without-paying-their-mana-costs.scn 119/a-real-ability-counts-the-life-its-controller-lost-this-turn.scn \
119/a-real-enchantment-doubles-only-its-controllers-life-gain.scn 119/a-real-end-step-if-reads-only-its-controllers-life-gain.scn \
119/a-static-needs-seven-more-life-than-its-start.scn 119/an-opponent-who-lost-life-this-turn-satisfies-the-end-step-if.scn \
120/a-real-per-source-damage-aura-sums-trample-damage.scn 120/an-enters-trigger-damage-comes-from-the-entering-creature.scn \
120/an-enters-trigger-damage-uses-the-departed-creatures-last-known-power.scn 120/excess-damage-is-read-over-the-whole-batch.scn \
121/a-draw-replaced-by-a-non-draw-skips-the-action-on-the-top-card.scn 121/a-real-card-reveals-its-drawn-card-and-discards-a-nonland.scn \
121/a-real-card-with-a-replaced-draw-skips-its-reveal-and-discard.scn 121/a-real-end-step-if-reads-only-its-controllers-draws.scn \
121/a-real-spell-counts-the-cards-its-target-player-drew-this-turn.scn 121/a-replaced-draw-from-an-empty-library-skips-the-action.scn \
121/a-replaced-draw-skips-the-action-on-the-cards-drawn-instead.scn 122/a-real-plain-counter-is-removed-as-a-cost.scn \
122/an-add-counters-op-names-the-player-who-puts-them.scn 122/an-entry-s-counters-are-put-by-its-controller.scn \
303/an-aura-keeps-its-controller-when-its-host-is-stolen.scn 305/an-additional-land-each-turn.scn \
400/a-spell-cast-from-the-top-gains-haste-until-end-of-turn.scn 400/an-enchanted-creature-that-died-returns-under-the-auras-controller.scn \
400/x-is-the-paid-cards-or-tapped-creatures-number.scn 400/x-is-the-sacrificed-objects-toughness-or-mana-value.scn \
401/a-card-that-died-goes-third-from-the-top.scn 401/a-decks-become-the-libraries-at-the-deal.scn 401/look-at-the-top-card-of-your-library.scn \
405/a-conceding-seat-leaves-the-game-immediately.scn 405/a-seat-concedes-while-another-seat-holds-priority.scn \
406/a-real-exile-and-return-returns-tapped-and-drops-tokens.scn 500/a-real-attack-trigger-adds-a-combat-phase-after-this-one.scn \
503/an-aura-upkeep-trigger-puts-a-counter-on-the-creature-it-enchants.scn 503/an-auras-upkeep-trigger-follows-the-enchanted-permanents-controller.scn \
506/an-attack-trigger-reaches-only-what-the-defending-player-controls.scn 508/a-creature-attacking-you-triggers-once-each.scn \
508/a-flash-artifact-reselects-only-in-the-declare-attackers-step.scn 508/a-lone-attacker-takes-damage-for-a-group-of-one.scn \
508/a-real-attack-trigger-puts-a-creature-from-hand-onto-the-attack.scn 508/an-attack-trigger-keeps-its-defending-player-when-the-attacker-dies.scn \
508/another-player-attacking-with-two-creatures-draws-a-card.scn 508/another-player-attacking-you-with-one-of-two-draws-nothing.scn \
508/attacking-with-three-creatures-triggers-two-or-more-once.scn 508/each-attacker-takes-damage-equal-to-the-number-attacking.scn \
508/one-or-more-attacking-a-player-triggers-once-for-each-player.scn 508/one-or-more-creatures-you-control-attack-triggers-once.scn \
508/one-treasure-for-each-attacking-dinosaur-and-none-for-others.scn 508/whenever-you-attack-on-a-real-card-triggers-once.scn \
509/a-creature-that-becomes-blocked-gets-plus-one-plus-one.scn 509/a-real-aura-lets-the-enchanted-creature-block-only-flyers.scn \
509/a-real-becomes-blocked-creature-triggers-once-per-combat.scn 509/an-aura-forbids-blockers-of-the-creature-it-enchants.scn \
509/an-effect-adding-a-blocker-refires-a-blocker-count-trigger.scn 509/an-effect-removing-a-blocker-refires-a-blocker-count-trigger.scn \
509/blocked-by-two-or-more-counts-at-the-declaration.scn 509/cant-be-blocked-by-more-than-one.scn \
510/a-combat-damage-trigger-waits-after-the-damage.scn 510/a-damage-trigger-reads-the-creature-that-dealt-it.scn \
510/a-real-combat-damage-trigger-hits-only-what-the-damaged-player-controls.scn \
510/a-real-combat-damage-trigger-targets-what-the-damaged-player-controls.scn 601/a-conditional-alternative-cost-counts-the-battlefield.scn \
601/a-flash-permission-for-more-is-paid-only-when-used.scn 601/a-flash-permission-reaches-a-flashback-cast.scn \
601/a-land-tapped-for-mana-is-then-sacrificed-as-a-cost.scn 601/a-real-ability-removes-a-counter-from-its-target.scn \
601/a-real-heroic-creature-hears-only-spells-that-target-it.scn 601/a-real-may-exile-of-the-target-gains-life-only-if-done.scn \
601/a-real-reflexive-trigger-follows-only-a-done-discard.scn 601/a-real-reflexive-trigger-follows-only-a-done-exile.scn \
601/a-real-reflexive-trigger-follows-only-a-done-mill.scn 601/a-real-reflexive-trigger-follows-only-a-done-payment.scn \
601/a-real-reflexive-trigger-follows-only-a-done-sacrifice-of-this.scn 601/a-real-reflexive-trigger-follows-only-a-done-sacrifice.scn \
601/a-real-spell-grants-protection-from-the-colour-chosen-as-it-resolves.scn 601/a-real-spell-puts-a-flying-counter-on-its-target.scn \
601/a-real-spells-delayed-trigger-ends-with-the-turn.scn 601/a-real-spells-delayed-trigger-follows-an-attacker.scn \
601/a-real-spells-delayed-trigger-follows-only-its-target.scn 601/a-real-target-opponent-exiles-two-cards-of-their-hand.scn \
601/a-real-target-player-exiles-a-card-of-their-own-graveyard.scn 601/a-real-up-to-two-other-targets-word-may-choose-none.scn \
601/a-real-up-to-two-other-targets-word-never-repeats-the-first.scn 601/a-real-up-to-two-targets-word-chooses-each-object-once.scn \
601/an-additional-cost-choice-is-paid-at-casting.scn 601/an-optional-second-target-with-no-candidate-leaves-the-first.scn \
601/cast-creature-spells-as-though-they-had-flash.scn 601/cast-creatures-from-the-top-of-your-library.scn \
603/a-becomes-target-trigger-reads-the-creature-that-was-targeted.scn 603/a-card-put-into-a-graveyard-from-anywhere-hears-its-own-move.scn \
603/a-count-versus-condition-compares-the-event-players-count-with-yours.scn \
603/a-count-versus-counters-condition-counts-attackers-against-the-sources-counters.scn 603/a-counters-put-trigger-fires-once-each-turn.scn \
603/a-creature-dealt-lethal-damage-by-two-blockers-triggers-once.scn 603/a-dealt-damage-trigger-reads-the-creature-that-was-hit.scn \
603/a-delayed-draw-fires-once-at-the-next-end-step.scn 603/a-delayed-trigger-belongs-to-the-spells-controller.scn \
603/a-delayed-trigger-of-another-seats-ability-pays-that-seat.scn 603/a-dies-trigger-finds-its-card-only-in-the-graveyard.scn \
603/a-dies-trigger-finds-the-card-in-the-graveyard.scn 603/a-dies-trigger-fires-only-once-each-turn.scn \
603/a-dies-trigger-names-the-dying-creatures-controller.scn 603/a-dies-trigger-reads-the-power-the-creature-had-as-it-died.scn \
603/a-first-attack-each-turn-counts-every-combat.scn 603/a-graveyard-leaving-watcher-counts-one-batch-and-its-own-owners-cards.scn \
603/a-landfall-trigger-asks-whether-the-land-was-a-plains.scn 603/a-milled-card-triggers-a-library-to-graveyard-watcher.scn \
603/a-not-kicked-condition-spares-a-kicked-permanent.scn 603/a-permanent-that-becomes-a-target-triggers-its-watcher.scn \
603/a-real-dies-trigger-returns-its-card-at-the-next-end-step.scn \
603/a-real-enters-trigger-asking-if-you-cast-it-from-your-hand-fires-for-a-cast-creature.scn \
603/a-real-immediate-delayed-trigger-fires-at-your-next-upkeep.scn 603/a-real-per-source-combat-damage-trigger-fires-once-per-source.scn \
603/a-real-random-look-draws-at-the-next-upkeep.scn 603/a-single-dies-trigger-reads-its-held-image.scn \
603/a-single-enters-trigger-acts-on-that-creature.scn 603/a-state-trigger-on-counters-pends-once-and-exiles-its-source.scn \
603/a-trigger-on-either-of-two-events-keeps-its-up-to-target.scn 603/a-trigger-on-either-of-two-events-shares-one-body.scn \
603/a-trigger-on-entering-fires-only-in-the-declare-attackers-step.scn 603/an-ability-creates-a-delayed-trigger-for-its-controller.scn \
603/an-and-condition-needs-both-members.scn 603/an-end-step-trigger-reads-a-creature-that-entered-under-your-control.scn \
603/an-end-step-trigger-reads-only-a-creature-that-died-under-your-control.scn 603/an-enters-trigger-names-the-entering-creatures-controller.scn \
603/an-intervening-if-counts-the-cards-in-that-players-hand.scn 603/an-intervening-if-false-at-the-event-does-not-trigger.scn \
603/an-intervening-if-reads-a-life-total-or-a-total-power.scn 603/an-off-turn-cast-trigger-checks-the-casters-turn.scn \
603/an-optional-trigger-is-chosen-on-resolution.scn 603/an-or-condition-holds-when-either-member-does.scn \
603/dealt-damage-by-two-sources-triggers-once.scn 603/first-life-gain-each-turn.scn 603/if-an-opponent-has-more-life.scn \
603/if-the-creature-that-left-had-counters.scn 603/if-you-control-the-highest-mana-value-artifact.scn 603/morbid-reads-a-death-earlier-this-turn.scn \
603/pack-tactics-holds-after-an-attacker-leaves.scn 603/two-creatures-that-die-together-each-return-their-own-card.scn \
603/two-lifelink-sources-dealing-damage-together-are-one-first-gain.scn 605/a-land-taps-once-for-one-of-its-two-mana-abilities.scn \
605/a-once-each-turn-paid-filter-pays-the-colour-a-cast-lacks.scn 605/a-paid-filter-that-costs-life-pays-a-cast.scn \
605/a-tapped-land-alone-pays-a-two-cost-spell.scn 605/a-two-mana-of-one-chosen-colour-behind-a-cost-pays-a-cast.scn \
605/sources-with-two-tap-mana-abilities-each-make-one-mana.scn 605/tapping-for-colourless-adds-one-more.scn 607/a-lord-pumps-only-the-chosen-type.scn \
607/a-reader-of-the-exiled-card-acts-on-each-card-exiled.scn 607/a-real-ability-reads-the-creature-type-chosen-after-its-source-left.scn \
607/an-all-types-creature-gets-the-chosen-type-lords-bonus.scn 607/one-choice-is-read-by-two-linked-abilities.scn \
608/a-cast-trigger-reads-the-power-of-the-spell.scn 608/a-copy-of-a-creature-that-left-is-made-from-its-last-state.scn \
608/a-dies-trigger-names-the-dying-creatures-controller-by-card.scn 608/a-may-play-with-no-exiled-card-is-not-asked.scn \
608/a-real-may-put-from-hand-is-one-pick-list.scn 608/a-real-may-put-from-hand-with-no-candidate-asks-nothing.scn \
608/a-target-creature-deals-damage-to-each-other-creature-and-opponent.scn 608/a-target-filter-reads-the-departed-source.scn \
608/a-trigger-object-is-still-acted-on-after-it-stops-being-a-creature.scn 608/a-trigger-reads-the-entering-creatures-toughness.scn \
608/an-attack-trigger-reads-the-attacking-creatures-controller-on-resolution.scn \
608/an-aura-dies-trigger-deals-lki-toughness-to-dying-creatures-controller.scn \
608/an-aura-sacrificed-to-its-own-ability-pumps-the-creature-it-was-on.scn 608/an-if-on-a-count-takes-its-branch.scn \
608/an-intervening-if-false-on-resolution-does-nothing.scn 608/an-intervening-if-on-the-entering-creature-is-tested-twice.scn \
608/an-or-condition-is-checked-again-on-resolution.scn 608/each-opponent-draws-then-each-discards.scn 608/each-player-draws-then-each-discards.scn \
608/that-creature-fights-nothing-after-it-left.scn 608/two-creatures-entering-each-get-a-copy-of-their-own.scn \
609/an-as-though-flash-effect-applies-only-to-casting.scn 609/an-effect-counts-only-permanents-on-the-battlefield.scn \
610/a-real-exile-until-this-leaves-exiles-nothing-once-it-left.scn 610/a-real-exile-until-this-leaves-returns-the-card.scn \
610/an-exile-until-returns-when-its-source-leaves.scn 611/a-celebration-static-counts-nonland-entries-under-your-control.scn \
611/a-count-condition-reads-types-the-layers-made.scn 611/a-graveyard-count-counts-only-its-card-types.scn 611/a-locked-set-skips-a-later-creature.scn \
611/a-pump-from-a-resolved-spell-misses-later-creatures.scn 611/a-real-static-needs-more-life-than-the-start.scn \
611/a-static-applies-only-while-you-control-enough-artifacts.scn 611/a-static-applies-while-your-life-is-high.scn \
611/a-static-gated-on-its-hosts-colour.scn 611/a-static-gated-on-its-own-counters.scn 611/threshold-turns-on-at-seven-cards.scn \
613/a-rules-part-reads-final-power.scn 613/an-aura-counts-its-hosts-hand.scn 613/an-aura-counts-other-creatures-not-its-host.scn \
613/an-older-power-threshold-effect-waits-for-the-newer-pump.scn 614/a-card-put-from-a-hand-onto-the-battlefield-enters-tapped.scn \
614/a-cost-that-includes-an-event-that-cant-happen-cannot-be-paid.scn 614/a-discard-cost-cannot-use-a-card-that-cant-be-discarded.scn \
614/a-draw-replacement-applies-with-no-cards-in-the-library.scn 614/a-milled-card-that-shuffles-itself-back-last-leaves-the-others-milled.scn \
614/a-milled-card-that-shuffles-itself-back-on-top-leaves-the-others-milled.scn 614/a-real-any-source-doubler-multiplies-every-sources-damage.scn \
614/a-real-land-chooses-a-colour-other-than-its-own.scn 614/a-real-your-source-doubler-multiplies-damage-to-any-recipient.scn \
614/a-replaced-draw-finishes-its-draws-before-the-sequence-resumes.scn 614/a-replacement-of-an-event-that-never-happens-does-nothing.scn \
614/a-reveal-land-is-tapped-unless-its-controller-reveals-a-card.scn 614/a-sacrifice-cost-cannot-use-a-permanent-that-cant-be-sacrificed.scn \
614/a-tap-cost-cannot-use-a-permanent-that-cant-become-tapped.scn 614/an-exile-cost-cannot-use-a-permanent-that-cant-be-exiled.scn \
614/an-untap-cost-cannot-use-a-permanent-that-cant-become-untapped.scn 614/counters-are-doubled-by-an-effect.scn \
614/if-kicked-a-real-creature-enters-with-counters.scn 614/two-milled-cards-that-shuffle-themselves-back-are-both-replaced.scn \
615/a-permanent-prevents-combat-damage-to-itself.scn 615/a-prevention-for-you-spares-the-creatures-you-control.scn \
615/a-real-chosen-source-shield-filters-by-colour-and-consumes-once.scn 615/a-real-prevention-for-the-equipped-creature-spares-other-creatures.scn \
615/a-real-prevention-from-a-red-source-spares-other-colours.scn 615/a-real-prevention-from-creatures-or-artifacts-reads-the-source-type.scn \
615/a-real-prevention-from-opponents-sources-spares-your-own.scn 615/a-real-static-prevention-of-one-applies-to-each-damage-event.scn \
615/a-static-prevention-of-one-applies-to-each-damage-event.scn 616/a-self-replacement-applies-before-another-replacement.scn \
616/two-damage-doublers-apply-in-order.scn 700/a-mode-chosen-before-is-not-offered-again.scn \
700/an-outlaw-is-an-assassin-mercenary-pirate-rogue-or-warlock.scn 701/a-real-behold-never-beholds-the-spell-itself.scn \
701/a-real-behold-pays-a-spells-additional-cost.scn 701/a-real-behold-takes-a-permanent-or-a-card-in-hand.scn \
701/a-real-behold-with-nothing-to-behold-is-not-paid.scn 701/a-real-card-bound-for-a-graveyard-is-exiled-instead.scn \
701/a-real-card-sacrifices-itself-at-the-end-step.scn 701/a-real-equipment-attaches-itself-to-a-target-as-it-enters.scn \
701/a-real-equipment-attaches-to-the-creature-that-entered.scn 701/a-real-equipment-attaches-to-the-token-it-creates.scn \
701/a-real-fight-each-deals-damage-equal-to-its-power.scn 701/a-real-incubate-0-makes-a-token-with-no-counters-that-dies-when-turned.scn \
701/a-real-incubate-3-makes-a-token-that-turns-into-a-3-3.scn 701/a-real-mill-counts-only-the-creature-cards-it-took.scn \
701/a-real-mill-that-took-no-creature-card-gains-nothing.scn 701/a-real-milled-card-is-no-permanent-that-would-die.scn \
701/a-real-opponents-creature-that-would-die-is-exiled-instead.scn 701/a-real-sacrifice-of-any-number-is-one-pick-list.scn \
701/a-spell-reads-the-cards-it-discarded-this-way.scn 701/a-villainous-choice-is-faced-one-seat-at-a-time.scn \
701/a-villainous-choice-may-pick-an-impossible-option.scn 701/batched-shuffle-puts-cards-in-library-then-shuffles.scn \
701/investigating-once-for-each-opponent-with-more-cards-makes-that-many-clues.scn 701/tap-any-number-then-gain-by-the-number-tapped.scn \
702/a-creature-with-renown-gets-counters-and-becomes-renowned.scn 702/a-dying-afterlife-creature-leaves-flying-spirits.scn \
702/a-living-weapon-equipment-attaches-to-its-germ.scn 702/a-real-battle-cry-creature-pumps-each-other-attacker.scn \
702/a-real-bestowed-aura-on-an-illegal-creature-becomes-an-unattached-creature.scn \
702/a-real-blitz-creature-cast-for-its-mana-cost-dies-without-a-draw.scn \
702/a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card.scn \
702/a-real-bloodthirst-creature-enters-with-counters-after-an-opponent-is-damaged.scn 702/a-real-bought-back-spell-returns-to-its-owners-hand.scn \
702/a-real-bushido-creature-grows-when-it-becomes-blocked.scn 702/a-real-bushido-creature-grows-when-it-blocks.scn \
702/a-real-cleave-spell-changes-its-target-filter-when-cleaved.scn 702/a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step.scn \
702/a-real-echo-creature-is-sacrificed-unless-its-echo-is-paid.scn 702/a-real-evoke-creature-cast-for-its-mana-cost-stays.scn \
702/a-real-evoked-creature-is-sacrificed-after-its-enters-trigger.scn 702/a-real-fabricate-creature-takes-counters-or-servos.scn \
702/a-real-for-mirrodin-equipment-makes-a-rebel-and-attaches.scn 702/a-real-graft-creature-moves-a-counter-to-an-entering-creature.scn \
702/a-real-job-select-equipment-makes-a-hero-and-attaches.scn 702/a-real-madness-card-is-cast-for-its-madness-cost.scn \
702/a-real-madness-spell-resolves-into-the-graveyard.scn 702/a-real-mentor-creature-grows-a-lesser-attacker.scn \
702/a-real-modular-creature-may-decline-to-move-its-counters.scn 702/a-real-overload-spell-pumps-one-target-or-each-creature-without-targeting.scn \
702/a-real-rebound-spell-not-cast-stays-in-exile.scn 702/a-real-retrace-spell-casts-from-the-graveyard-by-discarding-a-land.scn \
702/a-real-riot-creature-enters-with-a-counter-or-haste.scn 702/a-real-spectacle-creature-triggers-only-when-cast-for-its-spectacle-cost.scn \
702/a-real-spectacle-spell-is-offered-only-after-an-opponent-loses-life.scn 702/a-real-squad-creature-paid-twice-makes-two-token-copies.scn \
702/a-real-two-cascade-instances-trigger-separately.scn 702/a-real-two-prowess-instances-each-pump-the-creature.scn \
702/a-real-unleash-creature-enters-with-a-counter-or-not.scn 702/a-real-vehicle-crewed-is-a-noncreature-next-turn.scn \
702/an-absorb-prevents-a-fixed-amount-of-each-damage-event.scn 702/an-evoked-creature-another-player-controls-is-sacrificed-by-that-player.scn \
702/an-unleashed-creature-that-loses-its-counter-can-block.scn 702/cycling-this-card-triggers-only-when-it-is-cycled.scn \
702/prowess-pumps-only-on-a-noncreature-spell.scn 702/read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn.scn \
702/read-ahead-the-choice-offers-1-to-the-final-chapter-number.scn 702/station-puts-the-tapped-creatures-power-as-charge-counters.scn \
708/a-real-card-triggers-when-it-is-turned-face-up.scn 709/a-split-card-has-the-types-of-both-halves.scn \
715/a-lore-counter-removed-then-added-again-triggers-that-chapter-again.scn \
715/after-losing-all-abilities-it-gets-no-lore-counter-and-is-not-sacrificed.scn \
715/its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers.scn 715/two-lore-counters-at-once-trigger-chapters-ii-and-iii.scn \
717/an-unbarred-trigger-still-triggers-after-the-class-gains-a-level.scn 726/an-aura-stops-untapping-unless-its-hosts-controller-is-the-monarch.scn \
726/an-upkeep-trigger-of-the-monarch-triggers.scn 726/the-monarch-gets-the-angel-at-its-upkeep.scn \
903/every-commander-deck-is-checked-by-each-rule.scn";
