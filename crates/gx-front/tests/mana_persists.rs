//! Mana that does not empty as steps end (CR 106.4, 500.5, 611.2a): an `AddMana` whose only
//! restriction is `Persists(EndOfTurn)` lowers as its unrestricted production wrapped in
//! `Effect::AddManaPersists`; another duration, and `Persists` beside another clause, refuse.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, Mana};

fn lower(mana: &str, restriction: &str) -> Result<Effect, String> {
    ability::effect(
        &parse(
            format!(
                r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
                "restriction":{restriction},"mana":{mana}}}}}"#
            )
            .as_bytes(),
        )
        .expect("sample JSON parses"),
    )
}

fn amount(colour: &str, n: u8) -> String {
    format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":{n}}},"color":"{colour}"}}}}"#)
}

fn persists(e: Effect) -> Effect {
    Effect::AddManaPersists(Box::new(e), Duration::EndOfTurn)
}

const EOT: &str = r#"{"Persists":"EndOfTurn"}"#;

#[test]
fn a_fixed_production_and_a_choice_wrap() {
    let all = format!(r#"{{"All":[{},{}]}}"#, amount("Red", 3), amount("Green", 3));
    assert_eq!(
        lower(&all, EOT),
        Ok(persists(Effect::AddMana(vec![(Mana::R, 3), (Mana::G, 3)])))
    );
    let xs: Vec<String> = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .map(|c| amount(c, 1))
        .collect();
    let one = format!(r#"{{"ChooseOne":[{}]}}"#, xs.join(","));
    let plain = lower(&one, "null").expect("the unrestricted choice lowers");
    assert_eq!(lower(&one, EOT), Ok(persists(plain)));
    // "Until end of combat" wraps too (CR 511.2); another duration is its own refusal.
    let eoc = r#"{"Persists":"EndOfCombat"}"#;
    assert!(matches!(
        lower(&one, eoc),
        Ok(Effect::AddManaPersists(_, Duration::EndOfCombat))
    ));
    let long = r#"{"Persists":"Indefinite"}"#;
    assert_eq!(lower(&one, long), Err("shape:mana persists duration".into()));
}
