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

/// The release's "mana symbols of these colours among the permanents you control".
fn symbols_of(colors: &str, controller: &str) -> String {
    format!(
        r#"{{"kind":"CountManaSymbols","args":{{"colors":{colors},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"{controller}"}}}}}}}}}}}}}}"#
    )
}

/// CR 601.2f, 118.7a, 700.5: "costs {X} less, where X is your devotion to"
/// a colour lowers to a reduction by that devotion, one bit a colour in WUBRG
/// order; devotion to two colours refuses (#6681: a hybrid symbol of both
/// would count twice).
#[test]
fn reduce_by_devotion_lowers_with_its_colours() {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value as V;
    for (colors, mask) in [
        (r#"["White"]"#, 0b00001u8),
        (r#"["Blue"]"#, 0b00010),
        (r#"["Black"]"#, 0b00100),
        (r#"["Green"]"#, 0b10000),
    ] {
        let amount = symbols_of(colors, "AbilityController");
        let v = json(&format!(r#"{{"ReduceCost":[{{"color":null,"amount":{amount}}}]}}"#));
        let Casting::ReduceByValue(V::Expr(e)) = lowered(&v) else {
            panic!("{colors}: not ReduceByValue");
        };
        assert_eq!(*e, Expr::Devotion(mask), "{colors}");
    }
    let two = symbols_of(r#"["Red","Green"]"#, "AbilityController");
    let v = json(&format!(r#"{{"ReduceCost":[{{"color":null,"amount":{two}}}]}}"#));
    assert_eq!(
        casting::ability(&v).expect("a casting ability"),
        Err("shape:cost amount devotion colours".to_owned())
    );
}

/// Symbols counted over another set of permanents, a reduction of coloured
/// mana, and no colour at all are not devotion: each refuses.
#[test]
fn a_symbol_count_that_is_not_devotion_refuses() {
    let refused = |entry: String| {
        let v = json(&format!(r#"{{"ReduceCost":[{entry}]}}"#));
        casting::ability(&v).expect("a casting ability").is_err()
    };
    let yours = symbols_of(r#"["Black"]"#, "AbilityController");
    let theirs = symbols_of(r#"["Black"]"#, "ActivePlayer");
    let none = symbols_of("[]", "AbilityController");
    assert!(refused(format!(r#"{{"color":null,"amount":{theirs}}}"#)));
    assert!(refused(format!(r#"{{"color":null,"amount":{none}}}"#)));
    assert!(refused(format!(r#"{{"color":"Black","amount":{yours}}}"#)));
    assert!(!refused(format!(r#"{{"color":null,"amount":{yours}}}"#)));
}
