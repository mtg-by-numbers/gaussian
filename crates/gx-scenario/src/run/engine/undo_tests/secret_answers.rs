//! Undo, fork, save and load between the secret answers of the players (CR 101.4): each answer is a row that
//! only who chose it reads until all are shown. The games are the scenario files'.

use super::*;

#[test]
fn secret_answers_are_undone_saved_and_loaded() {
    for name in [
        "101/a-real-secret-number-deals-the-highest-to-all-who-chose-it-and-spares-the-lowest-hand",
        "101/a-real-secret-number-of-a-player-who-left-counts-and-another-chooses-for-one-who-leaves-asked",
        "101/a-real-secret-number-chosen-for-a-player-who-left-counts-as-that-players",
        "101/a-real-second-round-of-secret-numbers-reads-only-its-own",
        "101/a-copy-of-a-real-spell-asks-for-secret-numbers-of-its-own",
        "101/a-real-secret-number-is-chosen-for-a-player-who-left-while-another-chose",
        "701/a-real-secret-vote-draws-for-one-word-and-hurts-a-random-opponent-for-the-other",
        "701/a-real-secret-vote-counts-the-second-vote-of-its-player",
        "701/a-real-secret-vote-for-another-player-hurts-each-opponent-by-the-votes-they-got",
        "701/a-real-secret-vote-for-players-draws-for-each-and-lets-the-others-put-a-permanent",
        "800/a-real-secret-vote-of-a-player-who-leaves-asked-is-cast-by-another",
        "101/a-real-dilemma-that-is-mixed-deals-twelve-to-those-who-kept-silent",
        "101/a-real-friend-finds-a-land-and-a-real-foe-loses-an-enchantment",
        "701/a-real-vote-of-a-player-who-left-while-another-voted-is-cast-by-another-opponent",
        "701/a-real-vote-for-a-permanent-of-a-player-who-left-before-their-turn-is-cast-by-another",
        "701/a-real-villainous-choice-of-an-opponent-who-left-before-it-is-faced-by-another",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The copy each seat gets of the game of `e`.
fn copies(e: &mut CoreEngine) -> [Vec<u8>; 4] {
    [0, 1, 2, 3].map(|seat| four(e).seat_blob(seat).expect("a seat's copy"))
}

/// p2's own secret number is `n`, and p4 is next asked for one in the place of p3, who left before (CR 800.4g): the
/// copies then.
fn before_the_substitute(n: u8) -> Option<[Vec<u8>; 4]> {
    let name = "101/a-real-secret-number-is-chosen-for-a-player-who-left-while-another-chose.scn";
    let root = crate::ledger::root().expect("the repository");
    let text = std::fs::read_to_string(root.join("scenarios").join(name)).expect("the scenario");
    let (before, _) = text
        .split_once("p4 choose 0\n")
        .expect("p4's answer for p3");
    let before = before.replace("p2 choose 9\n", &format!("p2 choose {n}\n"));
    let sc = dsl::parse(&before).expect("the scenario parses");
    let (mut e, acts, _) = game(&sc)?;
    for a in &acts {
        e.apply(a).expect("an action");
    }
    Some(copies(&mut e))
}

/// Who chooses for a player who left sees no more than they would have (CR 101.4a): only p2 knows p2's number.
#[test]
fn who_chooses_for_another_sees_no_answer_before() {
    let (Some(a), Some(b)) = (before_the_substitute(9), before_the_substitute(200)) else {
        return;
    };
    let apart = [0, 1, 2, 3].map(|s: usize| a[s] != b[s]);
    assert_eq!(apart, [false, true, false, false]);
}

/// p4 chooses `n` for p3, who left while asked (CR 800.4g): the copies right after the answer, after it was taken back
/// and given again, and after a save and a load; `None` with no card data in this checkout.
fn chosen_for_p3(n: u8) -> Option<[[Vec<u8>; 4]; 3]> {
    let name = "101/a-real-secret-number-chosen-for-a-player-who-left-counts-as-that-players.scn";
    answered(name, "p4 choose 0\n", &format!("p4 choose {n}\n"))
}

/// [`chosen_for_p3`] for the scenario `name`, whose first line `line` is `other` here.
fn answered(name: &str, line: &str, other: &str) -> Option<[[Vec<u8>; 4]; 3]> {
    let root = crate::ledger::root().expect("the repository");
    let text = std::fs::read_to_string(root.join("scenarios").join(name)).expect("the scenario");
    let (before, _) = text.split_once(line).expect("the answer's line");
    let sc = dsl::parse(&format!("{before}{other}")).expect("the scenario parses");
    let (mut e, acts, _) = game(&sc)?;
    let (answer, first) = acts.split_last().expect("the answer");
    for a in first {
        e.apply(a).expect("an action");
    }
    let g = four(&mut e);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    e.apply(answer).expect("the answer");
    let given = copies(&mut e);
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    e.apply(answer).expect("the answer again");
    let again = copies(&mut e);
    let saved = save(&mut e);
    load(&mut e, &saved);
    Some([given, again, copies(&mut e)])
}

/// Who chose the number knows it, and who left and was asked doesn't, also after an undo, and after a save and a load.
#[test]
fn a_number_chosen_for_another_stays_with_who_chose_it() {
    let (Some(a), Some(b)) = (chosen_for_p3(0), chosen_for_p3(200)) else {
        return;
    };
    for (k, (a, b)) in a.iter().zip(&b).enumerate() {
        let apart = [0, 1, 2, 3].map(|s: usize| a[s] != b[s]);
        assert_eq!(apart, [false, false, false, true], "time {k}");
    }
}

/// A secret vote for a word, or for a player, is known to its voter alone until all are shown (CR 101.4): p2's own, and
/// the one p4 casts for p3, who left while the vote went on.
#[test]
fn a_secret_vote_stays_with_who_cast_it() {
    for (name, line, other, knows) in [
        (
            "701/a-real-secret-vote-draws-for-one-word-and-hurts-a-random-opponent-for-the-other.scn",
            "p2 choose 2\n",
            "p2 choose 1\n",
            1,
        ),
        (
            "701/a-real-secret-vote-for-another-player-hurts-each-opponent-by-the-votes-they-got.scn",
            "p2 choose p1\n",
            "p2 choose p4\n",
            1,
        ),
        (
            "800/a-real-secret-vote-of-a-player-who-leaves-asked-is-cast-by-another.scn",
            "p4 choose p2\n",
            "p4 choose p1\n",
            3,
        ),
    ] {
        let (Some(a), Some(b)) = (answered(name, line, line), answered(name, line, other)) else {
            return;
        };
        for (k, (a, b)) in a.iter().zip(&b).enumerate() {
            let apart = [0, 1, 2, 3].map(|s: usize| a[s] != b[s]);
            assert_eq!(
                apart,
                core::array::from_fn(|s| s == knows),
                "{name}, time {k}"
            );
        }
    }
}
