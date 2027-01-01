//! "For each card exiled from their hand this way" after a search of a hand (CR 608.2c, 608.2h,
//! 701.23a): the cards in that hand as the found ones leave, less those there after.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::arith::Expr;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::value::Value as Num;
use gx_front::json;
use gx_front::lower;

const THEM: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;

fn step(result: u32, kind: &str, args: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"{kind}","args":{args}}}}}}}"#
    )
}

/// A search of a target player's `also` zones and library for artifacts, their exile, and a draw by that
/// player of the cards that left `zone` in step `counted`.
fn body(also: &str, zone: &str, counted: u32) -> Result<Vec<Effect>, String> {
    let search = format!(
        r#"{{"also":{also},"either":false,"outside":false,"top":null,"searcher":{{"kind":"AbilityController"}},
        "library_owner":{THEM},"choices":[{{"constraints":[],"count":"AnyNumber","filter":{{"kind":"CardType","args":"Artifact"}}}}]}}"#
    );
    let exile = r#"{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},
        "objects":{"kind":"Selected","args":0},"qualifiers":[]}"#;
    let draw = format!(
        r#"{{"players":{{"kind":"One","args":{THEM}}},"amount":{{"kind":"CountObjects","args":{{"kind":"InZone","args":{{
        "zone":"{zone}","objects":{{"kind":"Transition","args":{{"phase":"Before","result":{counted}}}}}}}}}}}}}"#
    );
    let ins = [
        step(0, "Search", &search),
        step(1, "Move", exile),
        step(9, "Draw", &draw),
    ];
    let b = json::parse(format!(r#"{{"instructions":[{}]}}"#, ins.join(",")).as_bytes())
        .expect("sample JSON parses");
    lower::ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// The cards in the target player's hand.
fn hand() -> Num {
    Num::Count(Box::new(ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::Target(0))),
        filter: Filter::Card,
    }))
}

#[test]
fn the_hand_is_counted_before_the_exile_and_as_the_number_is_read() {
    let es = body(r#"["Graveyard","Hand"]"#, "Hand", 1).expect("lowers");
    let [
        Effect::Library(_),
        Effect::BindValue(0, was),
        Effect::Library(_),
        Effect::Draw(_, n),
    ] = &es[..]
    else {
        panic!("search, count, exile, draw: {es:?}");
    };
    assert_eq!(*was, hand());
    assert_eq!(*n, Num::Expr(Box::new(Expr::Sub(Num::Bound(0), hand()))));
}

/// Another zone, another step, or a search that left the hand out: no such count.
#[test]
fn a_count_of_anything_else_keeps_its_refusal() {
    assert!(body(r#"["Graveyard","Hand"]"#, "Graveyard", 1).is_err());
    assert!(body(r#"["Graveyard","Hand"]"#, "Hand", 7).is_err());
    assert!(body(r#"["Graveyard"]"#, "Hand", 1).is_err());
}
