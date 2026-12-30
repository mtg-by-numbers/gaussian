//! Undo, fork, save and load over permanents that enter as a copy with more behind it, or with an ability (CR 603.7c,
//! 614.1c, 702.33f, 707.9e). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn permanents_that_enter_with_more_are_undone_saved_and_loaded() {
    for name in [
        "603/a-real-copy-of-a-card-in-a-graveyard-exiles-that-card-by-a-trigger",
        "707/a-real-copy-that-copies-another-card-by-the-copied-text-exiles-neither",
        "611/a-real-wall-taps-what-it-copied-and-keeps-it-tapped-while-it-is-there",
        "614/a-real-copy-of-a-card-put-there-from-the-library-this-turn-has-haste-for-the-turn",
        "702/a-real-creature-kicked-with-the-second-kicker-gives-life-for-its-damage",
        "707/a-real-copy-of-a-copier-that-copies-nothing-has-the-counters-of-the-first",
        "707/a-real-copy-keeps-the-copied-counters-when-the-copied-permanent-leaves-with-its-player",
        "702/a-real-spell-that-gained-bloodthirst-asks-for-the-damage-as-its-creature-enters",
        "702/a-real-creature-gives-bloodthirst-to-the-other-colourless-creatures-of-its-side",
    ] {
        each_action_undone_and_forked(name);
    }
}
