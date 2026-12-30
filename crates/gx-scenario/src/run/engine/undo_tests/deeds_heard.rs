//! Undo, fork, save and load of games in which a trigger hears what a player did with cards that moved meanwhile:
//! a forage (CR 701.61a), a manifested dread (CR 701.62a), a Mount that becomes saddled (CR 702.171b) and an ability
//! of a source with the chosen name (CR 201.2a). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn deeds_that_are_heard_are_undone_saved_and_loaded() {
    for name in [
        "201/a-real-creature-costs-an-opponent-life-for-an-ability-of-the-chosen-name-from-the-graveyard",
        "201/a-real-creature-costs-an-opponent-life-for-an-ability-of-the-chosen-name-from-the-hand",
        "201/a-real-creature-costs-an-opponent-life-for-each-spell-of-the-chosen-name",
        "201/a-real-creature-costs-an-opponent-life-for-mana-of-a-sacrificed-source-of-the-chosen-name",
        "605/a-real-creature-costs-an-opponent-life-for-each-mana-ability-of-the-chosen-name",
        "701/a-real-card-put-away-by-a-manifested-dread-that-left-is-not-given-back",
        "701/a-real-creature-gives-back-the-card-that-a-manifested-dread-put-away",
        "701/a-real-creature-grows-as-its-controller-forages-for-a-mana-ability",
        "701/a-real-creature-grows-as-its-controller-forages-for-a-spell",
        "701/a-real-creature-grows-as-its-controller-forages-for-an-ability",
        "701/a-real-creature-grows-as-its-controller-forages-for-another-that-enters",
        "701/a-real-creature-grows-as-its-controller-forages-with-a-food",
        "701/a-real-creature-grows-as-its-controller-forages-with-a-food-for-a-spell",
        "701/a-real-creature-grows-as-its-controller-forages-with-a-food-for-an-ability",
        "701/a-real-creature-grows-as-its-controller-forages-with-three-cards",
        "701/a-real-creature-stays-as-its-controller-does-not-forage",
        "701/a-real-creature-stays-as-its-controller-pays-black-mana-for-no-forage",
        "701/a-real-dread-manifested-twice-gives-back-both-cards",
        "701/a-real-manifested-dread-of-an-empty-library-gives-back-nothing",
        "701/a-real-manifested-dread-of-the-last-card-gives-back-nothing",
        "701/a-real-manifested-dread-that-could-manifest-neither-card-gives-back-one-of-two",
        "701/a-real-manifested-dread-whose-card-is-exiled-instead-gives-back-nothing",
        "702/a-real-mount-mills-the-first-time-it-becomes-saddled-in-a-turn",
        "702/a-real-mount-that-another-card-saddles-again-does-not-mill-again",
        "702/a-real-mount-that-left-and-came-back-is-saddled-for-the-first-time",
        "702/a-real-mount-that-only-another-card-saddles-mills",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// So are keyword actions that another player does, or that are done several times (CR 701.44a, 701.47a, 701.57a,
/// 701.63a, 701.68a).
#[test]
fn keyword_actions_of_any_player_are_undone_saved_and_loaded() {
    for name in [
        "101/a-real-goblin-has-no-blight-from-a-creature-that-takes-no-counters",
        "115/a-real-goblin-with-no-target-has-nobody-amass",
        "608/a-real-goblin-destroys-an-opponents-creature-and-its-player-draws-nothing",
        "608/a-real-goblin-destroys-your-own-creature-and-you-amass-and-draw",
        "608/a-real-warden-that-has-left-still-counts-its-last-counters",
        "701/a-real-elf-that-enters-has-each-opponent-blight-one-in-turn-order",
        "701/a-real-goblin-destroys-a-creature-whose-controller-amasses-its-power",
        "701/a-real-goblin-has-its-target-blight-two-as-it-blights-for-the-cost",
        "701/a-real-goblin-has-the-player-who-amasses-pick-among-their-armies",
        "701/a-real-instant-has-the-owner-cast-only-the-half-within-the-number",
        "701/a-real-instant-has-the-owner-keep-the-discovered-card",
        "701/a-real-instant-has-the-owner-not-the-controller-discover",
        "701/a-real-instant-has-the-owner-shuffle-and-discover-the-mana-value",
        "701/a-real-scout-cast-for-x-zero-does-not-explore",
        "701/a-real-scout-explores-as-often-as-its-x-says",
        "701/a-real-warden-has-a-creature-that-has-left-endure-as-a-token",
        "701/a-real-warden-has-another-creature-endure-its-own-counters",
        "701/a-real-warden-has-the-player-who-took-the-creature-endure-with-it",
        "701/a-real-warden-without-counters-has-a-creature-endure-nothing",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// So are an ability that triggers only once, a craft that is heard while it is activated, a copy of one of the cards
/// exiled with a Saga and what a permanent enters with when nobody paid for it (CR 603.2h, 702.167a, 607.2a, 614.1c).
#[test]
fn triggers_spent_for_good_and_crafts_are_undone_saved_and_loaded() {
    for name in [
        "113/a-real-student-triggers-on-the-third-card-of-a-turn-that-its-player-adds",
        "113/a-real-student-whose-trigger-was-countered-triggers-again-in-a-later-turn",
        "114/a-real-scholar-draws-half-the-library-and-lifts-the-hand-limit",
        "122/a-real-rogue-token-grows-with-each-spell-but-the-first",
        "122/a-real-rogue-token-of-a-creature-that-was-no-spell-stays-small",
        "306/a-real-student-turns-into-a-planeswalker-with-the-third-card-of-a-turn",
        "603/a-real-ability-that-triggers-only-once-is-spent-when-it-is-countered",
        "603/a-real-creature-that-returns-triggers-once-more-and-so-does-its-copy",
        "603/a-real-creature-triggers-only-once-though-its-counter-is-gone",
        "603/a-real-helper-that-dies-gives-a-life-and-a-card",
        "603/a-real-scholar-weakens-the-creatures-that-attack-until-its-controllers-next-turn",
        "603/a-real-student-has-its-trigger-doubled-by-another-wizard",
        "606/a-real-scholar-gives-back-an-instant-and-mana-for-a-green-one",
        "607/a-real-saga-copies-one-card-of-those-exiled-with-it",
        "614/a-real-commando-enters-with-counters-only-when-nobody-paid-for-it",
        "614/a-real-commando-that-was-plotted-enters-with-counters",
        "701/a-real-brawl-with-the-gift-puts-a-counter-on-its-fighter-first",
        "702/a-real-helper-exiled-as-the-material-of-a-craft-gives-a-life-and-a-card",
        "702/a-real-helper-exiled-for-anything-but-a-craft-gives-nothing",
        "702/a-real-mount-gives-each-other-creature-a-counter-and-a-life-for-each",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// So are a spell's later paragraph, an instruction done a number of times, and what an ability of a card in a graveyard
/// or a hand has happen later (CR 603.7a, 608.2c, 614.10, 701.53a).
#[test]
fn later_paragraphs_repeats_and_later_triggers_are_undone_saved_and_loaded() {
    for name in [
        "113/a-real-knight-that-deals-damage-gains-its-player-that-much-life",
        "113/a-real-officer-leaves-a-card-to-play-and-comes-back-as-a-token-for-a-turn",
        "118/a-real-praetor-taxes-each-source-that-hurts-its-player-or-their-permanents",
        "606/a-real-planeswalker-looks-has-players-discard-and-raises-a-cheap-creature",
        "608/a-real-counterspell-counts-the-soldier-that-its-kicker-made-first",
        "608/a-real-planeswalker-has-an-opponent-skip-a-turn-for-each-heads",
        "700/a-real-elf-incubates-twice-turns-every-token-or-arms-its-phyrexians",
        "700/a-real-snow-charm-changes-one-permanent-and-draws-in-the-next-upkeep",
        "701/a-real-cat-incubates-as-often-as-its-x-and-turns-a-token",
        "701/a-real-praetor-turns-into-a-saga-that-breeds-arms-and-clears-the-board",
        "701/a-real-sorcery-incubates-twice-for-the-number-of-lands",
        "702/a-real-knight-foretells-the-life-of-a-creatures-damage",
        "702/a-real-lesson-finds-a-land-or-with-its-kicker-a-shrine-too-and-gains-life",
        "702/a-real-wolf-hunt-returns-a-wolf-or-cleaved-any-creature-and-draws",
    ] {
        each_action_undone_and_forked(name);
    }
}
