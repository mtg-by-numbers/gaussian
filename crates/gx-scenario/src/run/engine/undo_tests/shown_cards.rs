//! Undo, fork, save and load while players play with cards revealed (CR 401.5, 402.3): what each seat knows
//! is taken back and saved, and the loaded game shows the same cards.

use super::each_action_undone_and_forked;

#[test]
fn cards_shown_by_a_static_are_undone_saved_and_loaded() {
    for name in [
        "401/a-real-top-card-played-revealed-hides-the-next-one-until-the-cast-is-over",
        "401/a-real-shuffle-under-a-revealed-top-makes-a-new-top-card-and-leaves-the-others",
        "401/a-real-new-top-card-played-revealed-is-seen-before-the-discard",
        "401/a-real-top-card-of-a-library-shuffled-in-a-resolution-is-seen-at-once",
        "402/a-real-hand-of-every-player-is-shown-by-either-of-two-sources",
        "401/a-real-top-card-is-castable-only-while-the-equipment-is-attached",
        "401/a-real-top-card-is-castable-only-after-its-permanent-attacked-this-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A land asks for a card to reveal: the question, the card that is shown or not, and the entry (CR 614.1c).
#[test]
fn the_card_a_land_asks_for_is_undone_saved_and_loaded() {
    for name in [
        "614/a-land-of-another-player-shows-no-card-when-they-decline",
        "614/a-land-of-another-player-enters-untapped-when-they-show-a-card",
        "614/two-lands-of-two-other-players-show-one-card-and-none",
        "614/a-land-that-shows-no-card-beside-a-creature-that-asks-for-a-type",
    ] {
        each_action_undone_and_forked(name);
    }
}
