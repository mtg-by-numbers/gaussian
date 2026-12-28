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
        "702/a-real-legends-allies-have-menace-and-prowess",
        "602/a-real-equip-ability-is-activated-once-each-turn",
        "305/a-real-instant-makes-lands-every-basic-land-type-for-a-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}
