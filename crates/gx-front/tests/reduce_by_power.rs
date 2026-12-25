//! A spell's own generic `ReduceCost` counted by the sum of power of the
//! caster's permanents of one card type lowers to
//! `Ability::Casting(Casting::ReduceByPower(_))`, other aggregations, properties and
//! controllers to `Casting::ReduceByValue(_)`, while coloured entries and
//! multi-entry lists keep `shape:cost amount` (CR 601.2f, 118.7a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn reduce_by_total_power_of_controlled_creatures_lowers() {
    let v = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert_eq!(
        casting::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::ReduceByPower(
            CardType::Creature
        )))))
    );

    // Filter clauses in the reverse order also lower.
    let reversed = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},{"kind":"CardType","args":"Creature"}]}}}}}}]}"#,
    );
    assert_eq!(
        casting::ability(&reversed),
        Some(Ok(Ability::Casting(Box::new(Casting::ReduceByPower(
            CardType::Creature
        )))))
    );
}

#[test]
fn non_matching_aggregate_shapes_stay_refused() {
    let want = Some(Err("shape:cost amount".to_owned()));

    let coloured = json(
        r#"{"ReduceCost":[{"color":"Green","amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert_eq!(casting::ability(&coloured), want);

    let multi_entry = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Constant","args":1}},{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert_eq!(casting::ability(&multi_entry), want);
}

/// CR 118.7a, 208.1: a greatest power, a total toughness and what other players control are
/// read as a number, not as the total power of the caster's creatures.
#[test]
fn another_measure_lowers_to_a_reduction_by_a_number() {
    let toughness = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Toughness","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    let others_than = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"OthersThan","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    let maximum = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Maximum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    for v in [toughness, others_than, maximum] {
        let got = casting::ability(&v);
        let Some(Ok(Ability::Casting(c))) = got else {
            panic!("{got:?}");
        };
        assert!(matches!(*c, Casting::ReduceByValue(_)), "{c:?}");
    }
}
