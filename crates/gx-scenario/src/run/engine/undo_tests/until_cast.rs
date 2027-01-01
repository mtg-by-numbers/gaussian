//! Undo, fork, save and load with a mana ability that lasts until a card is cast from exile (CR 611.2a):
//! the cast ends it, and a cast taken back has not ended it. The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn an_ability_until_a_card_is_cast_is_undone_saved_and_loaded() {
    for name in [
        "611/a-real-land-has-the-mana-ability-of-an-exiled-card-until-that-card-is-cast",
        "611/a-real-ability-of-a-land-lasts-while-the-exiled-card-that-gave-it-is-not-cast",
        "611/a-real-ability-of-a-land-stays-for-good-once-the-exiled-card-has-left-exile-uncast",
    ] {
        each_action_undone_and_forked(name);
    }
}
