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
    let root = crate::ledger::root().expect("the repository");
    let text = std::fs::read_to_string(root.join("scenarios").join(name)).expect("the scenario");
    let (before, _) = text
        .split_once("p4 choose 0\n")
        .expect("p4's answer for p3");
    let sc = dsl::parse(&format!("{before}p4 choose {n}\n")).expect("the scenario parses");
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
