//! Undo, fork, save and load with permanents that can't be turned face up, phase in or become
//! suspected (CR 101.2, 614.17, 701.60a, 702.26a, 708.7). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn an_event_that_cant_happen_is_undone_saved_and_loaded() {
    for name in [
        "701/a-real-aura-keeps-its-creature-from-being-suspected-until-it-leaves",
        "702/a-real-token-keeps-every-permanent-phased-out-until-it-dies",
        "708/a-real-aura-keeps-a-face-down-creature-face-down-until-it-leaves",
        "708/a-real-hound-stops-its-opponents-creatures-turning-up-in-its-controllers-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 119.7, 611.2a: a player who can't gain life for a turn or for the rest of the game.
#[test]
fn a_ban_on_life_gain_an_effect_makes_is_undone_saved_and_loaded() {
    for name in [
        "101/a-real-enchantment-stops-its-opponents-life-gains-for-a-turn",
        "101/a-real-creature-stops-the-life-gains-of-a-player-it-damaged-for-good",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 101.2, 614.17, 701.40f, 701.58f (#7966): face-down entries under a zone-card ban are undone,
/// forked, saved and loaded identically.
#[test]
fn a_face_down_zone_ban_is_undone_saved_and_loaded() {
    for name in [
        "614/a-creature-card-in-a-graveyard-cannot-return-face-down-as-a-land",
        "614/a-card-manifested-or-cloaked-from-a-library-cannot-enter-under-a-creature-ban",
        "101/a-noncreature-card-in-a-graveyard-returns-face-down-as-a-land-under-a-creature-ban",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 611.2b, 613.11: the ban that an effect lays on an object, ended for good as its source changes hands or
/// phases out.
#[test]
fn an_effect_lasting_untap_ban_is_undone_saved_and_loaded() {
    for name in [
        "611/a-real-effect-untap-ban-ends-for-good-when-control-returns-same-turn",
        "611/a-real-effect-untap-ban-ends-for-good-when-the-source-phases-in-same-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}
