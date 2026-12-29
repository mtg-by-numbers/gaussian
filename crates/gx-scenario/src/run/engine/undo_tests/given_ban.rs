//! Undo, fork, save and load with a ban that an effect gives a player for a time, on casting, on
//! abilities, on attacks or on regeneration (CR 101.2, 601.3, 611.2a): before it stands, while it
//! stands and after it ends, the listing says the same in the game that was loaded. The games are the
//! scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_ban_an_effect_gives_is_undone_saved_and_loaded() {
    for name in [
        "601/a-real-attack-bars-the-defending-player-alone",
        "601/a-real-effect-bars-a-target-player-from-creature-spells-for-the-turn",
        "601/a-real-effect-bars-every-player-its-own-controller-too",
        "601/a-real-effect-bars-the-opponents-of-the-player-who-paid-for-it",
        "601/a-real-tax-of-an-effect-ends-as-its-controllers-turn-begins",
        "101/a-real-spell-keeps-one-player-from-instants-sorceries-and-abilities-for-a-turn",
        "101/a-real-spell-keeps-opponents-from-spells-and-loyalty-abilities-for-a-turn",
        "101/a-real-ability-keeps-a-players-creatures-from-attacking-for-a-turn",
        "101/a-real-guard-keeps-an-opponent-who-does-not-pay-from-attacking-its-controller",
        "101/a-real-enchantment-keeps-an-opponent-who-exiles-no-card-from-attacking",
        "701/a-real-creature-that-cannot-be-regenerated-after-it-blocked-dies",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The record of the ban keeps a name or a mana value (CR 608.2h, 611.2d): two of them for a card with
/// two names, and a value of 0 that is no missing value.
#[test]
fn a_ban_that_keeps_a_name_or_a_number_is_undone_saved_and_loaded() {
    for name in [
        "101/a-real-lesson-bars-a-chosen-name-until-its-controllers-next-turn",
        "101/a-real-aftermath-half-bars-a-name-chosen-as-it-resolves",
        "101/a-real-creature-returns-a-room-and-both-its-names-are-barred",
        "101/a-real-creature-keeps-opponents-from-spells-of-the-mana-value-of-a-spell-cast",
        "101/a-real-creature-bars-mana-value-zero-when-a-spell-of-zero-is-cast",
    ] {
        each_action_undone_and_forked(name);
    }
}
