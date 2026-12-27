//! A spell's own generic `ReduceCost` counted by the sum of power of the
//! caster's permanents of one card type lowers to
//! `Ability::Casting(Casting::ReduceByPower(_))`, other aggregations,
//! properties and zones to `ReduceByValue` of the number, while coloured
//! entries and multi-entry lists refuse by shape (CR 601.2f, 118.7a).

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
fn other_aggregates_are_read_as_the_number_they_are() {
    let value = |v: &Value| {
        matches!(casting::ability(v), Some(Ok(Ability::Casting(c)))
            if matches!(*c, Casting::ReduceByValue(_)))
    };

    let maximum = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Maximum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert!(value(&maximum));

    let toughness = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Toughness","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert!(value(&toughness));

    // Filtered power sums (e.g., flying creatures you control) lower to ReduceByValue.
    let flying = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},{"kind":"HasKeyword","args":{"kind":"Flying"}}]}}}}}}]}"#,
    );
    assert!(matches!(
        casting::ability(&flying),
        Some(Ok(Ability::Casting(c))) if matches!(*c, Casting::ReduceByValue(_))
    ));

    // Another zone is the same number over other objects.
    let yard_power = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}},"filter":{"kind":"CardType","args":"Creature"}}}}}}]}"#,
    );
    assert!(value(&yard_power));

    let coloured = json(
        r#"{"ReduceCost":[{"color":"Green","amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert_eq!(
        casting::ability(&coloured),
        Some(Err("shape:counted cost colour".to_owned()))
    );

    let multi_entry = json(
        r#"{"ReduceCost":[{"color":null,"amount":{"kind":"Constant","args":1}},{"color":null,"amount":{"kind":"Aggregate","args":{"aggregation":"Sum","property":"Power","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}}}]}"#,
    );
    assert_eq!(casting::ability(&multi_entry),
        Some(Err("shape:cost amounts".to_owned())));
}
