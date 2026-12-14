//! Scenario files (under `scenarios/`) whose comments still quote rule or card text, sorted,
//! separated by spaces. The list may only shrink: reword a file's comment in your own words and
//! delete its name here. Never add one (a new file that fails the test is fixed, not listed).

pub const KNOWN: &str = "\
611/threshold-turns-on-at-seven-cards.scn 613/a-rules-part-reads-final-power.scn \
613/an-aura-counts-its-hosts-hand.scn 613/an-aura-counts-other-creatures-not-its-host.scn \
613/an-older-power-threshold-effect-waits-for-the-newer-pump.scn \
614/a-card-put-from-a-hand-onto-the-battlefield-enters-tapped.scn \
614/a-cost-that-includes-an-event-that-cant-happen-cannot-be-paid.scn \
614/a-discard-cost-cannot-use-a-card-that-cant-be-discarded.scn \
614/a-draw-replacement-applies-with-no-cards-in-the-library.scn \
614/a-milled-card-that-shuffles-itself-back-last-leaves-the-others-milled.scn \
614/a-milled-card-that-shuffles-itself-back-on-top-leaves-the-others-milled.scn \
614/a-real-any-source-doubler-multiplies-every-sources-damage.scn \
614/a-real-land-chooses-a-colour-other-than-its-own.scn \
614/a-real-your-source-doubler-multiplies-damage-to-any-recipient.scn \
614/a-replaced-draw-finishes-its-draws-before-the-sequence-resumes.scn \
614/a-replacement-of-an-event-that-never-happens-does-nothing.scn \
614/a-reveal-land-is-tapped-unless-its-controller-reveals-a-card.scn \
614/a-sacrifice-cost-cannot-use-a-permanent-that-cant-be-sacrificed.scn \
614/a-tap-cost-cannot-use-a-permanent-that-cant-become-tapped.scn \
614/an-exile-cost-cannot-use-a-permanent-that-cant-be-exiled.scn \
614/an-untap-cost-cannot-use-a-permanent-that-cant-become-untapped.scn \
614/counters-are-doubled-by-an-effect.scn 614/if-kicked-a-real-creature-enters-with-counters.scn \
614/two-milled-cards-that-shuffle-themselves-back-are-both-replaced.scn \
615/a-permanent-prevents-combat-damage-to-itself.scn \
615/a-prevention-for-you-spares-the-creatures-you-control.scn \
615/a-real-chosen-source-shield-filters-by-colour-and-consumes-once.scn \
615/a-real-prevention-for-the-equipped-creature-spares-other-creatures.scn \
615/a-real-prevention-from-a-red-source-spares-other-colours.scn \
615/a-real-prevention-from-creatures-or-artifacts-reads-the-source-type.scn \
615/a-real-prevention-from-opponents-sources-spares-your-own.scn \
615/a-real-static-prevention-of-one-applies-to-each-damage-event.scn \
615/a-static-prevention-of-one-applies-to-each-damage-event.scn \
616/a-self-replacement-applies-before-another-replacement.scn 616/two-damage-doublers-apply-in-order.scn \
700/a-mode-chosen-before-is-not-offered-again.scn \
700/an-outlaw-is-an-assassin-mercenary-pirate-rogue-or-warlock.scn \
701/a-real-behold-never-beholds-the-spell-itself.scn 701/a-real-behold-pays-a-spells-additional-cost.scn \
701/a-real-behold-takes-a-permanent-or-a-card-in-hand.scn \
701/a-real-behold-with-nothing-to-behold-is-not-paid.scn \
701/a-real-card-bound-for-a-graveyard-is-exiled-instead.scn \
701/a-real-card-sacrifices-itself-at-the-end-step.scn \
701/a-real-equipment-attaches-itself-to-a-target-as-it-enters.scn \
701/a-real-equipment-attaches-to-the-creature-that-entered.scn \
701/a-real-equipment-attaches-to-the-token-it-creates.scn \
701/a-real-fight-each-deals-damage-equal-to-its-power.scn \
701/a-real-incubate-0-makes-a-token-with-no-counters-that-dies-when-turned.scn \
701/a-real-incubate-3-makes-a-token-that-turns-into-a-3-3.scn \
701/a-real-mill-counts-only-the-creature-cards-it-took.scn \
701/a-real-mill-that-took-no-creature-card-gains-nothing.scn \
701/a-real-milled-card-is-no-permanent-that-would-die.scn \
701/a-real-opponents-creature-that-would-die-is-exiled-instead.scn \
701/a-real-sacrifice-of-any-number-is-one-pick-list.scn 701/a-spell-reads-the-cards-it-discarded-this-way.scn \
701/a-villainous-choice-is-faced-one-seat-at-a-time.scn \
701/a-villainous-choice-may-pick-an-impossible-option.scn \
701/batched-shuffle-puts-cards-in-library-then-shuffles.scn \
701/investigating-once-for-each-opponent-with-more-cards-makes-that-many-clues.scn \
701/tap-any-number-then-gain-by-the-number-tapped.scn \
702/a-creature-with-renown-gets-counters-and-becomes-renowned.scn \
702/a-dying-afterlife-creature-leaves-flying-spirits.scn \
702/a-living-weapon-equipment-attaches-to-its-germ.scn \
702/a-real-battle-cry-creature-pumps-each-other-attacker.scn \
702/a-real-bestowed-aura-on-an-illegal-creature-becomes-an-unattached-creature.scn \
702/a-real-blitz-creature-cast-for-its-mana-cost-dies-without-a-draw.scn \
702/a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card.scn \
702/a-real-bloodthirst-creature-enters-with-counters-after-an-opponent-is-damaged.scn \
702/a-real-bought-back-spell-returns-to-its-owners-hand.scn \
702/a-real-bushido-creature-grows-when-it-becomes-blocked.scn \
702/a-real-bushido-creature-grows-when-it-blocks.scn \
702/a-real-cleave-spell-changes-its-target-filter-when-cleaved.scn \
702/a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step.scn \
702/a-real-echo-creature-is-sacrificed-unless-its-echo-is-paid.scn \
702/a-real-evoke-creature-cast-for-its-mana-cost-stays.scn \
702/a-real-evoked-creature-is-sacrificed-after-its-enters-trigger.scn \
702/a-real-fabricate-creature-takes-counters-or-servos.scn \
702/a-real-for-mirrodin-equipment-makes-a-rebel-and-attaches.scn \
702/a-real-graft-creature-moves-a-counter-to-an-entering-creature.scn \
702/a-real-job-select-equipment-makes-a-hero-and-attaches.scn \
702/a-real-madness-card-is-cast-for-its-madness-cost.scn \
702/a-real-madness-spell-resolves-into-the-graveyard.scn \
702/a-real-mentor-creature-grows-a-lesser-attacker.scn \
702/a-real-modular-creature-may-decline-to-move-its-counters.scn \
702/a-real-overload-spell-pumps-one-target-or-each-creature-without-targeting.scn \
702/a-real-rebound-spell-not-cast-stays-in-exile.scn \
702/a-real-retrace-spell-casts-from-the-graveyard-by-discarding-a-land.scn \
702/a-real-riot-creature-enters-with-a-counter-or-haste.scn \
702/a-real-spectacle-creature-triggers-only-when-cast-for-its-spectacle-cost.scn \
702/a-real-spectacle-spell-is-offered-only-after-an-opponent-loses-life.scn \
702/a-real-squad-creature-paid-twice-makes-two-token-copies.scn \
702/a-real-two-cascade-instances-trigger-separately.scn \
702/a-real-two-prowess-instances-each-pump-the-creature.scn \
702/a-real-unleash-creature-enters-with-a-counter-or-not.scn \
702/a-real-vehicle-crewed-is-a-noncreature-next-turn.scn \
702/an-absorb-prevents-a-fixed-amount-of-each-damage-event.scn \
702/an-evoked-creature-another-player-controls-is-sacrificed-by-that-player.scn \
702/an-unleashed-creature-that-loses-its-counter-can-block.scn \
702/cycling-this-card-triggers-only-when-it-is-cycled.scn 702/prowess-pumps-only-on-a-noncreature-spell.scn \
702/read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn.scn \
702/read-ahead-the-choice-offers-1-to-the-final-chapter-number.scn \
702/station-puts-the-tapped-creatures-power-as-charge-counters.scn \
708/a-real-card-triggers-when-it-is-turned-face-up.scn 709/a-split-card-has-the-types-of-both-halves.scn \
715/a-lore-counter-removed-then-added-again-triggers-that-chapter-again.scn \
715/after-losing-all-abilities-it-gets-no-lore-counter-and-is-not-sacrificed.scn \
715/its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers.scn \
715/two-lore-counters-at-once-trigger-chapters-ii-and-iii.scn \
717/an-unbarred-trigger-still-triggers-after-the-class-gains-a-level.scn \
726/an-aura-stops-untapping-unless-its-hosts-controller-is-the-monarch.scn \
726/an-upkeep-trigger-of-the-monarch-triggers.scn 726/the-monarch-gets-the-angel-at-its-upkeep.scn \
903/every-commander-deck-is-checked-by-each-rule.scn";
