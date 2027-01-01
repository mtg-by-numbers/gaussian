//! What a player may do with a card in their opening hand (CR 103.6): begin the game with it on the
//! battlefield (103.6a), or reveal it (103.6b). Real cards, cited by Oracle id. Skips, saying so, when
//! the release is absent.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::{lower, ogram};

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("opening_hand: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// Two that begin on the battlefield.
const BEGIN: [&str; 2] = [
    "492e0e6c-8c27-4376-938b-f8a8b6205810",
    "b76ce131-e51a-445e-8216-00df5904ab93",
];
/// Two that are revealed: one waits for its player's first upkeep, one for the first of the game.
const REVEAL: [&str; 2] = [
    "d1108bd1-87b2-4795-9690-54ff4504e04f",
    "e766a7ec-2761-453b-bfba-956de7b5e125",
];
/// One that enters with a counter for a player who does not start, and one that acts in the mulligans.
const OTHER: [&str; 2] = [
    "c0adbddc-b070-4c5f-afe0-0474c72a9251",
    "4e734493-9cb8-4409-8a30-cc15d519a27e",
];

#[test]
fn the_two_actions_lower_and_every_other_refuses() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("opening_hand.rs")) else {
        return;
    };
    let mut seen = [0; 3];
    for f in faces.iter().filter(|f| f.pool && f.status == "unique") {
        let id = f.oracle_id.as_str();
        let low = lower::judge(&schema, f);
        let reveal = REVEAL.contains(&id);
        if reveal || BEGIN.contains(&id) {
            seen[usize::from(reveal)] += 1;
            let card = format!("{:?}", low.unwrap_or_else(|e| panic!("{id}: {e:?}")).card);
            let want = format!("OpeningHand {{ reveal: {reveal} }}");
            assert!(card.contains(&want), "{id}: {card}");
            assert_eq!(card.contains("DelayedTrigger"), reveal, "{id}: {card}");
        } else if OTHER.contains(&id) {
            seen[2] += 1;
            assert!(low.is_err(), "{id}: refused");
        }
    }
    assert_eq!(seen, [2; 3], "every card is in the release");
}
