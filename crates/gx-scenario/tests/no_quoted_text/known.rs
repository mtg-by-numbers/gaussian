//! Scenario files (under `scenarios/`) whose comments still quote rule or card text, sorted,
//! separated by spaces. The list may only shrink: reword a file's comment in your own words and
//! delete its name here. Never add one (a new file that fails the test is fixed, not listed).

pub const KNOWN: &str = "\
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
702/cycling-this-card-triggers-only-when-it-is-cycled.scn \
702/prowess-pumps-only-on-a-noncreature-spell.scn \
702/read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn.scn \
702/read-ahead-the-choice-offers-1-to-the-final-chapter-number.scn \
702/station-puts-the-tapped-creatures-power-as-charge-counters.scn \
708/a-real-card-triggers-when-it-is-turned-face-up.scn \
709/a-split-card-has-the-types-of-both-halves.scn \
715/a-lore-counter-removed-then-added-again-triggers-that-chapter-again.scn \
715/after-losing-all-abilities-it-gets-no-lore-counter-and-is-not-sacrificed.scn \
715/its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers.scn \
715/two-lore-counters-at-once-trigger-chapters-ii-and-iii.scn \
717/an-unbarred-trigger-still-triggers-after-the-class-gains-a-level.scn \
726/an-aura-stops-untapping-unless-its-hosts-controller-is-the-monarch.scn \
726/an-upkeep-trigger-of-the-monarch-triggers.scn \
726/the-monarch-gets-the-angel-at-its-upkeep.scn \
903/every-commander-deck-is-checked-by-each-rule.scn \
";
