//! How many spells were cast last turn (CR 603.4, 601.2i, 500.1): the two
//! intervening ifs that read the turn before lower to a test of
//! `Expr::SpellsLastTurnMax`, and every other bound, comparison, player, spell
//! filter or measure refuses by shape.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::arith::Expr;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The release's face for the Oracle id prefix `id`, judged; `None` with no release.
fn real(id: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut faces: Vec<FaceRec> = Vec::new();
    rel.faces(|f, _| {
        if f.oracle_id.starts_with(id) {
            faces.push(f.clone());
        }
    })
    .expect("faces");
    match faces.as_slice() {
        [] => None,
        [one] => Some(lower::judge(&schema, one)),
        many => {
            let refs: Vec<&FaceRec> = many.iter().collect();
            Some(lower::judge_card(&schema, &refs))
        }
    }
}

/// The count of spells cast by `players` (spell filter `spells`) in `window`.
fn casts(players: &str, spells: &str, measure: &str, window: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Spell":{{"event":"Cast","players":{players},"spells":{spells}}}}},"measure":"{measure}","window":"{window}"}},"kind":"EventHistory"}}"#
    )
}

/// A `Compare` of `left` with `comparison` and `n`.
fn compare(left: &str, comparison: &str, n: i32) -> String {
    format!(
        r#"{{"args":{{"left":{left},"test":{{"args":{{"comparison":"{comparison}","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

const ALL: &str = r#"{"kind":"All"}"#;
const BOUND: &str = r#"{"args":{"args":0,"kind":"Bound"},"kind":"One"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// An `ExistsPlayer` over `players` whose condition is `cond`.
fn exists(players: &str, cond: &str) -> String {
    format!(
        r#"{{"args":{{"binding":0,"condition":{cond},"players":{players}}},"kind":"ExistsPlayer"}}"#
    )
}

fn lower_cond(s: &str) -> Result<Cond, String> {
    let v = json::parse(s.as_bytes()).expect("parses");
    lower::flow::condition(&v)
}

fn max_test(op: Cmp, n: i32) -> Cond {
    Cond::Compare(Num::Expr(Box::new(Expr::SpellsLastTurnMax)), op, Num::Fixed(n))
}

/// CR 603.4, 601.2i: "no spells were cast last turn" and "a player cast two or
/// more spells last turn" lower to the most spells one player cast.
#[test]
fn the_two_ifs_lower_to_the_most_cast_last_turn() {
    let none = compare(&casts(ALL, ANY, "Occurrences", "LastTurn"), "Equal", 0);
    assert_eq!(lower_cond(&none), Ok(max_test(Cmp::Eq, 0)), "{none}");
    let two = exists(
        ALL,
        &compare(&casts(BOUND, ANY, "Occurrences", "LastTurn"), "GreaterOrEqual", 2),
    );
    assert_eq!(lower_cond(&two), Ok(max_test(Cmp::Ge, 2)), "{two}");
}

/// Any other bound, comparison, player, spell filter, measure or window refuses.
#[test]
fn every_other_shape_refuses() {
    let noncreature = r#"{"args":{"args":"Creature","kind":"CardType"},"kind":"Not"}"#;
    let one = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let mut bad = Vec::new();
    for (cmp, n) in [("GreaterOrEqual", 0), ("Equal", 1), ("LessOrEqual", 0), ("GreaterOrEqual", 1)] {
        bad.push(compare(&casts(ALL, ANY, "Occurrences", "LastTurn"), cmp, n));
    }
    bad.push(compare(&casts(ALL, noncreature, "Occurrences", "LastTurn"), "Equal", 0));
    bad.push(compare(&casts(one, ANY, "Occurrences", "LastTurn"), "Equal", 0));
    bad.push(compare(&casts(ALL, ANY, "TotalAmount", "LastTurn"), "Equal", 0));
    for (cmp, n) in [("GreaterOrEqual", 1), ("GreaterOrEqual", 3), ("Equal", 2), ("LessOrEqual", 2)] {
        bad.push(exists(ALL, &compare(&casts(BOUND, ANY, "Occurrences", "LastTurn"), cmp, n)));
    }
    let two = |p: &str, s: &str, m: &str| {
        exists(ALL, &compare(&casts(p, s, m, "LastTurn"), "GreaterOrEqual", 2))
    };
    bad.push(two(BOUND, noncreature, "Occurrences"));
    bad.push(two(BOUND, ANY, "TotalAmount"));
    bad.push(two(ALL, ANY, "Occurrences"));
    // Opponents and the controller alone never read the turn before.
    let opp = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    bad.push(exists(opp, &compare(&casts(BOUND, ANY, "Occurrences", "LastTurn"), "GreaterOrEqual", 2)));
    bad.push(exists(one, &compare(&casts(BOUND, ANY, "Occurrences", "LastTurn"), "GreaterOrEqual", 2)));
    for raw in bad {
        assert!(lower_cond(&raw).is_err(), "{raw}");
    }
}

/// The real faces that turn over at upkeep by these two ifs lower with the test.
#[test]
fn the_real_faces_read_the_turn_before() {
    for id in ["0d397c05", "12330f42", "27c2bb87", "280624aa", "29b22d41", "3e34a3de"] {
        let Some(r) = real(id) else { return };
        match r {
            Ok(l) => {
                let dbg = format!("{:?}", l.card.abilities);
                assert!(dbg.contains("SpellsLastTurnMax"), "{id}: {dbg}");
            }
            Err(why) => panic!("{id}: {why:?}"),
        }
    }
}
