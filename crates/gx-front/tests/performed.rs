//! "The life lost this way", "a card for each card drawn this way" and devotion
//! through the census (`lower::judge`, the path the probe and the bench take;
//! CR 608.2c, 119.3, 121.1, 700.5).
//!
//! The release writes the amount an earlier instruction did as `Performed(r)`,
//! `r` that instruction's `result` id, and devotion as `CountManaSymbols` over
//! the permanents the controller controls. They lower to `Expr::Performed(i)`
//! (`i` the mover's effect index, a life loss, a life gain or a draw) and
//! `Expr::Devotion(mask)`; a reference to nothing, a mover of another kind and
//! a count over other objects each refuse by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Each opponent loses `amount` life" (result 0).
fn lose(amount: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{amount},"players":{{"args":{{"kind":"AbilityController"}},"kind":"OpponentsOf"}}}},"kind":"LoseLife"}},"result":0}},"kind":"Effect"}}"#
    )
}

/// "Each opponent draws a card" (result 0).
const DRAW: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"Draw"},"result":0},"kind":"Effect"}"#;

/// "Each opponent loses 1 life" (result 0), as a constant amount.
fn one() -> String {
    lose(r#"{"args":1,"kind":"Constant"}"#)
}

/// Devotion to Black: `CountManaSymbols` over the permanents you control.
const DEVOTION: &str = r#"{"args":{"colors":["Black"],"objects":{"args":{"filter":{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"kind":"CountManaSymbols"}"#;

/// `Performed(r)` as an amount.
fn performed(r: u32) -> String {
    format!(r#"{{"args":{r},"kind":"Performed"}}"#)
}

/// "You gain `amount` life".
fn gain(amount: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{amount},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// "You draw `amount` cards".
fn draw_you(amount: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{amount},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"Draw"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// A sorcery whose spell has `instructions`.
fn sorcery(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

/// A creature whose enters trigger (inside a presentation wrapper, as the
/// release writes a reminder) has `instructions`.
fn creature(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"ability":{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"event":{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}},"label":null,"reminder":true}},"kind":"WithPresentation"}}],
"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":[3,3],"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Card".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the card `json`, `None` with no release.
fn judge(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("performed: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities[0])
}

/// CR 608.2c, 119.3, 700.5: "each opponent loses X life, where X is your
/// devotion to black; you gain life equal to the life lost this way".
#[test]
fn a_devotion_drain_lowers() {
    let card = creature(&[&lose(DEVOTION), &gain(&performed(0))]);
    let Some(r) = judge(&card) else {
        return;
    };
    let l = r.expect("the drain lowers through the census");
    let s = shown(&l);
    assert!(s.contains("Devotion(4)"), "black is bit 2: {s}");
    assert!(s.contains("Performed(0)"), "{s}");
}

/// CR 608.2c, 121.1: "each opponent draws a card; then you draw a card for each
/// card drawn this way".
#[test]
fn a_drawn_this_way_count_lowers() {
    let Some(r) = judge(&sorcery(&[DRAW, &draw_you(&performed(0))])) else {
        return;
    };
    let l = r.expect("the draws lower through the census");
    assert!(shown(&l).contains("Performed(0)"), "{}", shown(&l));
}

/// The index is the mover's effect index, not its result id.
#[test]
fn the_index_is_the_effect_index() {
    let filler = gain(r#"{"args":1,"kind":"Constant"}"#);
    let mover = one().replace(r#""result":0"#, r#""result":5"#);
    let Some(r) = judge(&sorcery(&[&filler, &mover, &gain(&performed(5))])) else {
        return;
    };
    let l = r.expect("lowers");
    assert!(shown(&l).contains("Performed(1)"), "{}", shown(&l));
}

/// A reference to a result no earlier instruction made refuses.
#[test]
fn a_reference_to_no_mover_refuses() {
    let Some(r) = judge(&sorcery(&[&one(), &gain(&performed(9))])) else {
        return;
    };
    let why = r.expect_err("result 9 is no instruction");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// A mover that is not a life loss, a life gain or a draw refuses.
#[test]
fn a_mover_of_another_kind_refuses() {
    let mill = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Mill"},"result":0},"kind":"Effect"}"#;
    let Some(r) = judge(&sorcery(&[mill, &gain(&performed(0))])) else {
        return;
    };
    let why = r.expect_err("a mill is not performed as an amount");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// Devotion counts the controller's permanents only; any other set refuses.
#[test]
fn devotion_over_other_objects_refuses() {
    let theirs = DEVOTION.replace(
        r#""args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy""#,
        r#""args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy""#,
    );
    let Some(r) = judge(&sorcery(&[&lose(&theirs)])) else {
        return;
    };
    let why = r.expect_err("an opponent's devotion is not built");
    assert!(why.iter().any(|w| w == "shape:mana symbols"), "{why:?}");
}

/// "This deals 1 damage to each opponent" (result 0).
const DAMAGE: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"preventable":true,"recipients":{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"Players"},"source":{"kind":"Source"}},"kind":"DealDamage"},"result":0},"kind":"Effect"}"#;

/// CR 608.2c, 120.2: "this deals 1 damage to each opponent; you gain life
/// equal to the damage dealt this way" lowers `Performed(0)` over the damage.
#[test]
fn a_damage_dealt_this_way_count_lowers() {
    let Some(r) = judge(&sorcery(&[DAMAGE, &gain(&performed(0))])) else {
        return;
    };
    let l = r.expect("the damage and the gain lower through the census");
    let s = shown(&l);
    assert!(s.contains("Damage"), "{s}");
    assert!(s.contains("Performed(0)"), "{s}");
}
