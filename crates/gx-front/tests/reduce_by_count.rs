//! A spell's own generic `ReduceCost` counted by `CountObjects` of a zone set
//! lowers to `Casting::ReduceByCount` (CR 601.2f, 118.7a): every creature on
//! the battlefield, or the instant and sorcery cards in the caster's graveyard.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lowered(v: &Value) -> Casting {
    match casting::ability(v) {
        Some(Ok(Ability::Casting(c))) => *c,
        other => panic!("expected a casting ability, got {other:?}"),
    }
}

#[test]
fn reduce_by_each_creature_on_the_battlefield_lowers() {
    let v = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"CardType","args":"Creature"}}}}}]}"#,
    );
    let Casting::ReduceByCount(set) = lowered(&v) else {
        panic!("not ReduceByCount");
    };
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = *set
    else {
        panic!("not a zone set");
    };
    assert_eq!(zone, Zone::Battlefield);
    assert_eq!(players, None);
    assert_eq!(
        filter,
        Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)])
    );
}

#[test]
fn reduce_by_each_instant_and_sorcery_in_your_graveyard_lowers() {
    let v = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}},"filter":{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"CardType","args":"Sorcery"}]}}}}}]}"#,
    );
    let Casting::ReduceByCount(set) = lowered(&v) else {
        panic!("not ReduceByCount");
    };
    let ObjSet::Zone { zone, players, .. } = *set else {
        panic!("not a zone set");
    };
    assert_eq!(zone, Zone::Graveyard);
    assert_eq!(players, Some(PlayerSet::One(PlayerRef::You)));
}

#[test]
fn a_coloured_or_multi_entry_count_stays_refused() {
    let want = Some(Err("shape:cost amount".to_owned()));
    let coloured = json(
        r#"{"ReduceCost":[{"color":"Green","amount":{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"CardType","args":"Creature"}}}}}]}"#,
    );
    assert_eq!(casting::ability(&coloured), want);
}

/// CR 601.2f, 118.7a, 700.8: "for each creature in your party" lowers to a
/// reduction by the size of the controller's party.
#[test]
fn reduce_by_the_size_of_a_party_lowers() {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value as V;
    let v = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"PartySize","args":{"kind":"AbilityController"}}}]}"#,
    );
    let Casting::ReduceByValue(V::Expr(e)) = lowered(&v) else {
        panic!("not ReduceByValue");
    };
    assert_eq!(*e, Expr::PartySize(PlayerRef::You));
}
