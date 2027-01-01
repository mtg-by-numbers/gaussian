//! Undo, fork, save and load while players play with cards revealed (CR 401.5, 402.3): what each seat knows
//! is taken back and saved, and the loaded game shows the same cards.

use super::*;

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
        "708/a-real-activated-ability-lets-you-look-at-others-face-down-creatures-until-end-of-turn",
        "708/a-real-face-down-look-ability-ends-at-cleanup-for-new-creatures",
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
        "614/two-lands-of-two-other-players-show-no-card-and-then-one",
        "614/a-permanent-returned-as-an-enchantment-in-another-players-turn-is-judged-as-one",
        "101/three-players-answer-as-their-permanents-enter-in-turn-order",
        "101/a-land-of-the-active-player-asks-before-the-devour-of-another",
        "614/a-land-that-shows-no-card-beside-a-creature-that-asks-for-a-type",
    ] {
        each_action_undone_and_forked(name);
    }
}

#[test]
fn cards_a_scry_hides_from_who_had_seen_them_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("401/a-real-scry-of-two-hides-the-cards-from-who-had-seen-them");
}

/// CR 400.2, 401.4: a card seen to go into a library stays known there; of two that go together the order is
/// their owner's.
#[test]
fn cards_put_into_a_library_from_a_public_zone_are_undone_saved_and_loaded() {
    for name in [
        "400/a-real-card-put-from-a-graveyard-on-top-of-a-library-is-known-to-all",
        "400/a-real-creature-put-under-its-owners-library-is-known-to-all",
        "400/one-real-exiled-card-put-under-a-library-is-known-to-all",
        "401/a-real-sweep-under-the-libraries-hides-the-order-of-two-and-not-a-card-alone",
        "401/two-real-exiled-cards-put-under-a-library-at-random-are-known-to-nobody",
        "401/a-real-find-that-could-be-three-is-one-card-and-known-to-all",
        "401/a-real-look-at-a-top-card-put-on-the-bottom-stays-known-to-who-looked",
        "401/a-real-top-card-all-know-is-followed-to-the-bottom-until-a-shuffle",
        "401/a-real-card-picked-from-a-revealed-hand-is-known-third-from-the-top",
        "401/real-revealed-top-cards-put-on-the-bottom-are-known-until-a-shuffle",
        "401/one-real-card-left-of-those-revealed-is-known-on-the-bottom-and-of-two-the-order-is-not",
        "401/one-real-card-left-in-a-random-order-is-known-on-the-bottom-and-two-are-not",
        "401/the-one-real-card-left-when-another-was-taken-unseen-is-known-to-its-owner-alone",
        "400/real-cards-revealed-from-the-top-are-known-in-the-hand",
        "401/a-real-token-put-under-a-library-beside-a-card-hides-nothing",
        "401/a-real-card-shown-in-a-hand-is-lost-when-its-owner-puts-one-on-top",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 400.2, 402.3: a card seen to go to a hand is known there, until a card leaves the hand unseen.
#[test]
fn what_is_known_of_a_hand_is_undone_saved_and_loaded() {
    for name in [
        "400/a-real-creature-returned-to-a-hand-is-known-there-to-all",
        "400/a-real-top-card-all-know-is-known-in-the-hand-that-draws-it",
        "402/a-real-hand-that-loses-a-card-unseen-is-known-to-its-owner-alone",
        "402/a-real-shown-hand-put-under-the-library-is-known-to-its-owner-alone",
        "402/a-real-card-exiled-face-down-from-a-shown-hand-hides-which-is-left",
        "402/the-only-real-card-of-a-hand-is-known-on-top-of-the-library",
        "402/the-only-real-card-of-a-shown-hand-is-known-face-down-in-exile",
        "708/a-real-card-cast-face-down-from-a-shown-hand-hides-which-it-is",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 401.2, 701.22a: the copy of the game a seat gets names no card a scry of two has put out of its
/// sight, whichever way they went, and still names the third one it had seen.
#[test]
fn the_copy_a_seat_gets_names_no_card_a_scry_put_out_of_its_sight() {
    use gx_blob::StoreCodec as _;
    for name in [
        "401/a-real-scry-of-two-hides-the-cards-from-who-had-seen-them",
        "401/a-real-scry-that-sends-one-of-two-to-the-bottom-hides-which",
    ] {
        let root = crate::ledger::root().expect("the repository's files");
        let text = std::fs::read_to_string(root.join(format!("scenarios/{name}.scn")));
        let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
        let Some((mut e, ..)) = game(&sc) else {
            return;
        };
        for s in &sc.steps {
            if let dsl::Step::Act(a) = &s.item {
                e.apply(a).expect("an action");
            }
        }
        let whole = save(&mut e);
        let of = |seat: u8| {
            let out = seat_copy::copy_of(&whole, seat);
            let mut g = Box::new(n4::Store::EMPTY);
            g.decode(&out).expect("the copy loads");
            g
        };
        let slots: Vec<usize> = ["a", "b", "c"]
            .iter()
            .map(|h| usize::from(four(&mut e).handle(h).expect("the card").slot))
            .collect();
        let (mut p1, mut p2) = (of(0), of(1));
        let names = |g: &mut n4::Store| -> Vec<bool> {
            let r = g.regions();
            slots.iter().map(|&i| r.slots[i].card != 0).collect()
        };
        assert_eq!(names(&mut p1), [false, false, true], "{name}");
        assert_eq!(names(&mut p2), [true, true, false], "{name}");
    }
}

/// A look at others' face-down creatures as they come, phase in and as the permanent that allows it
/// changes hands (CR 708.5).
#[test]
fn a_look_at_face_down_creatures_is_undone_saved_and_loaded() {
    for name in [
        "708/a-real-artifact-shows-the-top-card-and-the-face-down-creatures-of-others",
        "708/a-real-golem-shows-its-controller-the-face-down-creatures-of-others",
        "708/two-real-permanents-show-face-down-creatures-to-two-players",
    ] {
        super::each_action_undone_and_forked(name);
    }
}

/// The card stays shown for the second of its two abilities (CR 602.2a, 701.20a), and is hidden when the turn ends
/// or only a copy of the ability is left, at each step.
#[test]
fn a_card_shown_for_abilities_is_undone_saved_and_loaded() {
    for name in [
        "402/a-real-card-shown-for-two-abilities-stays-shown-until-the-last-leaves",
        "402/a-real-card-shown-for-an-ability-is-hidden-while-only-its-copy-waits",
        "402/a-real-card-shown-for-an-ability-is-hidden-as-the-turn-ends",
    ] {
        each_action_undone_and_forked(name);
    }
}
