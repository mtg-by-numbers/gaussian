//! Undo and fork where a card name is chosen as something resolves or enters and is read later: by the next
//! instructions, by a delayed trigger, and by a second spell of the same card (CR 201.4, 607.2, 603.7c).

use super::each_action_undone_and_forked;

#[test]
fn a_chosen_card_name_is_undone_and_forked() {
    for name in [
        "201/a-real-spell-discards-every-card-of-the-nonland-name-chosen-as-it-resolves",
        "201/a-real-spell-deals-damage-for-each-revealed-card-of-the-chosen-name-and-exiles-all",
        "201/a-real-ability-puts-every-revealed-card-of-the-chosen-creature-name-into-hand",
        "201/a-real-chapter-searches-for-the-name-chosen-as-it-resolves",
        "603/a-real-delayed-trigger-hears-only-creatures-of-the-name-chosen-as-it-was-made",
        "607/a-real-name-chosen-on-entry-is-read-by-the-cast-trigger",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 107.1, 607.2d: a number, chosen as something resolves and as a permanent enters.
#[test]
fn a_chosen_number_is_undone_and_forked() {
    for name in [
        "107/a-real-spell-destroys-each-creature-of-the-chosen-power-or-more-for-each-number",
        "107/a-real-spell-has-each-player-sacrifice-the-number-of-creatures-chosen",
        "614/a-real-number-chosen-on-entry-is-each-from-the-lowest-to-the-highest",
        "607/a-real-copy-chooses-its-own-number-and-each-hears-its-own",
    ] {
        each_action_undone_and_forked(name);
    }
}
