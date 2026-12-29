//! Undo, fork, save and load with keywords and land types that an ability gives (CR 305.7, 613.1f,
//! 702.16n, 702.108a) and with an equip ability used in the turn (CR 602.5b). The games are the
//! scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_keyword_an_ability_gives_is_undone_saved_and_loaded() {
    for name in [
        "702/a-real-auras-protection-from-its-own-colour-removes-the-other-auras",
        "702/a-real-auras-protection-from-each-colour-leaves-every-aura",
        "702/a-real-auras-protection-from-the-chosen-colour-keeps-that-aura",
        "702/a-real-permanent-with-protection-from-your-opponents-keeps-it-under-one-of-them",
        "702/two-real-effects-of-two-players-protect-one-permanent-from-each-other-player",
        "702/a-real-protection-from-a-players-opponents-outlasts-that-player",
        "702/a-real-protection-from-a-player-asks-who-casts-a-spell-and-not-who-owns-it",
        "702/a-real-protection-from-a-player-stops-their-ability-of-another-players-permanent",
        "702/a-real-creature-gives-protection-from-the-colours-a-permanent-has-as-it-resolves",
        "702/a-real-legends-allies-have-menace-and-prowess",
        "702/a-real-hexproof-from-a-colour-stops-the-opponents-of-whoever-controls-the-creature",
        "702/a-real-hexproof-from-a-colour-does-not-bring-a-lost-one-back",
        "702/a-real-lizard-becomes-a-colour-and-keeps-hexproof-from-each-it-was",
        "602/a-real-equip-ability-is-activated-once-each-turn",
        "305/a-real-instant-makes-lands-every-basic-land-type-for-a-turn",
        "702/a-real-sliver-gives-sliver-cards-in-its-controllers-graveyard-unearth",
        "702/a-real-vehicle-gives-the-cards-in-the-graveyard-unearth-as-it-resolves",
        "702/a-real-enchantment-gives-cascade-to-its-controllers-first-spell-of-the-turn",
        "611/a-real-giver-of-unearth-that-loses-its-abilities-to-a-newer-effect-gives-none",
        "611/a-real-giver-of-lifelink-to-spells-that-loses-its-abilities-gives-none",
        "611/a-real-given-flashback-for-your-turn-begins-with-that-turn",
        "611/a-real-giver-of-unearth-gives-none-while-it-is-face-down",
        "113/a-real-ban-on-flying-outlives-itself-for-a-spell-that-resolved-under-it",
        "113/a-real-ban-bars-one-of-two-keywords-a-spell-gives",
        "113/a-real-ban-on-trample-splits-one-effect-on-every-creature",
        "702/a-real-creature-gives-renown-and-a-creature-is-renowned-after-its-first-hit",
        "702/a-real-creature-gives-demonstrate-and-its-caster-declines",
        "702/a-real-creature-that-enters-as-a-copy-has-dethrone-too-and-a-token-copy-of-it-has-both",
        "611/a-real-shapeshifter-has-the-keywords-of-creature-cards-in-every-graveyard",
        "611/a-real-shapeshifter-reads-what-graveyard-cards-print-beside-what-they-are-given",
        "608/a-real-attacker-gains-the-keywords-its-side-has-as-the-ability-resolves",
        "613/a-real-attacker-gains-the-keywords-an-aura-gives-another",
        "702/a-real-enchantment-gives-hexproof-from-a-card-type-out-of-a-graveyard",
        "607/a-real-equipment-gives-its-wearer-the-keywords-of-the-creatures-that-died-with-it",
        "607/a-real-creature-has-the-keywords-of-any-card-it-exiled-and-a-copy-of-it-has-none",
        "702/a-card-given-retrace-is-cast-as-each-of-its-faces",
        "702/a-morph-card-given-retrace-is-cast-face-down-for-three-and-a-land",
        "702/a-copy-of-a-real-creature-that-gives-retrace-gives-it-to-its-own-controllers-cards",
        "702/a-spell-with-given-retrace-discards-for-its-own-cost-too",
        "702/a-spell-with-given-retrace-is-cast-for-its-other-cost-and-a-land",
        "702/a-sorcery-given-jump-start-waits-for-a-main-phase-and-discards-for-both-costs",
        "702/a-spell-with-given-escape-has-no-other-alternative-cost",
        "702/a-spell-with-given-escape-sacrifices-first-and-exiles-that-card",
        "702/a-real-creature-that-prints-escape-has-escaped-with-the-one-it-was-given-too",
        "702/a-real-creature-gives-nonland-cards-mayhem-the-turn-they-are-discarded",
        "702/a-real-creature-gives-one-sorcery-card-harmonize-and-a-creature-tapped-pays-for-it",
        "611/a-real-case-lets-the-creature-cards-in-a-graveyard-be-cast-until-end-of-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}
