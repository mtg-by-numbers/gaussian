//! "Add {R} for each ..." (CR 106.4, 605.3b): a repeat whose count is a number
//! of objects lowers to `Effect::AddManaCounted`, the count read when the
//! ability resolves. The two real printed shapes (a count of tapped lands the
//! opponents control; a count of one subtype the controller controls) lower;
//! a counted choice of one of the five colours, made once (`Mana::Any`, one
//! ability per colour after the compile), lowers; a counted restriction goes round
//! the count (`Effect::AddManaOnly`); a choice of other types, a choice for each
//! unit and a counted chosen colour refuse by name.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::{CardType, Filter};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lower(mana: &str, restriction: &str) -> Result<Effect, String> {
    ability::effect(&json(&format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":{restriction},"mana":{mana}}}}}"#
    )))
}

/// The count of the tapped lands the controller's opponents control.
const TAPPED_LANDS: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Land"},
        {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}},
        {"kind":"Tapped"}]},
    "kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

/// The count of the Elves the controller controls.
const ELVES: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[{"kind":"Subtype","args":"Elf"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},
    "kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

fn unit(colour: &str) -> String {
    format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":1}},"color":"{colour}"}}}}"#)
}

fn repeat(choice: &str, n: &str, production: &str) -> String {
    format!(r#"{{"Repeat":{{"amount":{n},"choice":"{choice}","production":{production}}}}}"#)
}

fn counted(effect: Result<Effect, String>) -> (Mana, u8, Num) {
    match effect {
        Ok(Effect::AddManaCounted { mana, per, count }) => (mana, per, count),
        other => panic!("expected a counted production, got {other:?}"),
    }
}

/// CR 106.4: "add {R} for each tapped land your opponents control".
#[test]
fn a_count_of_tapped_opponent_lands_lowers() {
    let (mana, per, count) = counted(lower(&repeat("Once", TAPPED_LANDS, &unit("Red")), "null"));
    assert_eq!((mana, per), (Mana::R, 1));
    assert!(matches!(count, Num::Count(_)), "a number of objects");
    let shown = format!("{count:?}");
    for part in ["Land", "Tapped", "Controller(Opponent)", "Battlefield"] {
        assert!(shown.contains(part), "the count reads {part}: {shown}");
    }
}

/// CR 106.4: "add {G} for each Elf you control".
#[test]
fn a_count_of_elves_lowers() {
    let (mana, per, count) = counted(lower(&repeat("Once", ELVES, &unit("Green")), "null"));
    assert_eq!((mana, per), (Mana::G, 1));
    assert!(matches!(count, Num::Count(_)));
}

/// CR 106.4: a unit made of two mana, counted, adds two for each.
#[test]
fn a_counted_two_unit_production_adds_two_for_each() {
    let two = r#"{"Amount":{"amount":{"kind":"Constant","args":2},"color":"Colorless"}}"#;
    let (mana, per, _) = counted(lower(&repeat("Once", ELVES, two), "null"));
    assert_eq!((mana, per), (Mana::C, 2));
}

/// The production of one mana of each of the five colours, as a choice.
fn five() -> String {
    let all: Vec<String> = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .map(|c| unit(c))
        .collect();
    format!(r#"{{"ChooseOne":[{}]}}"#, all.join(","))
}

/// CR 106.1, 106.4: "add X mana of any one colour, where X is the number of
/// Elves": the colour is chosen once for the whole count, `Mana::Any`.
#[test]
fn a_counted_choice_of_one_colour_made_once_lowers() {
    let (mana, per, count) = counted(lower(&repeat("Once", ELVES, &five()), "null"));
    assert_eq!((mana, per), (Mana::Any, 1));
    assert!(matches!(count, Num::Count(_)));
}

/// The backstop (CR 106.1, 106.4): every pairing of a counted amount with a
/// choice of colour is lowered or refused by name, never silently dropped, so
/// a production that takes only one of the two shows up here.
#[test]
fn counted_amount_and_chosen_colour_pair_is_walked() {
    let two = format!(r#"{{"ChooseOne":[{},{}]}}"#, unit("Red"), unit("Green"));
    let chosen = r#"{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Chosen"}}"#;
    let rows: [(&str, &str, Result<Mana, &str>); 4] = [
        ("Once", &five(), Ok(Mana::Any)),
        ("Once", &two, Err("shape:mana counted choice")),
        ("Once", chosen, Err("shape:mana counted choice")),
        ("Once", &unit("Red"), Ok(Mana::R)),
    ];
    for (choice, production, want) in rows {
        let got = lower(&repeat(choice, ELVES, production), "null");
        match (got, want) {
            (Ok(Effect::AddManaCounted { mana, .. }), Ok(m)) => assert_eq!(mana, m, "{choice}"),
            (Err(e), Err(w)) => assert_eq!(e, w, "{choice}"),
            (got, want) => panic!("{choice} {production}: {got:?} against {want:?}"),
        }
    }
}

/// CR 106.1, 106.4: a pick for each unit of a counted amount is one effect
/// with the colours it may pick among, never the count made once; a colour the
/// source chose beside them is still refused.
#[test]
fn a_pick_for_each_unit_of_a_counted_amount_lowers() {
    use gx_ir::effect::Mana::{B, G, R, U, W};
    let two = format!(r#"{{"ChooseOne":[{},{}]}}"#, unit("Red"), unit("Green"));
    let colours = |p: &str| match lower(&repeat("EachUnit", ELVES, p), "null") {
        Ok(Effect::AddManaCountedEach { colours, .. }) => colours,
        other => panic!("expected a pick for each unit, got {other:?}"),
    };
    assert_eq!(colours(&two), vec![R, G]);
    assert_eq!(colours(&five()), vec![W, U, B, R, G]);
    let chosen = r#"{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Chosen"}}"#;
    let with_chosen = format!(r#"{{"ChooseOne":[{},{chosen}]}}"#, unit("Red"));
    assert_eq!(
        lower(&repeat("EachUnit", ELVES, &with_chosen), "null"),
        Err("shape:mana counted choice".into())
    );
}

/// A count whose choice, restriction or colour the engine cannot carry, and
/// an announced X (not a count of objects here), each refuse by name.
#[test]
fn a_counted_production_the_engine_cannot_carry_refuses() {
    let any = format!(r#"{{"ChooseOne":[{},{}]}}"#, unit("Red"), unit("Green"));
    assert_eq!(
        lower(&repeat("Once", ELVES, &any), "null"),
        Err("shape:mana counted choice".into())
    );
    let restricted = r#"{"CastSpell":{"kind":"CardType","args":"Creature"}}"#;
    assert_eq!(
        lower(&repeat("Once", ELVES, &any), restricted),
        Err("shape:mana counted choice".into())
    );
    let plain = lower(&repeat("Once", ELVES, &unit("Red")), "null").expect("lowers");
    let only = gx_ir::mana::Only {
        spells: Some(Filter::Type(CardType::Creature)),
        ..Default::default()
    };
    assert_eq!(
        lower(&repeat("Once", ELVES, &unit("Red")), restricted),
        Ok(Effect::AddManaOnly(Box::new(plain), Box::new(only)))
    );
    let chosen = r#"{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Chosen"}}"#;
    assert_eq!(
        lower(&repeat("Once", ELVES, chosen), "null"),
        Err("shape:mana counted choice".into())
    );
}
