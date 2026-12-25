//! Choosing a card from your hand and putting it onto the battlefield
//! (`gx_front::lower::lanes::m1_t15`, CR 608.2d, 110.2, 614.1d): `ChooseObjects`
//! over the controller's hand plus `Move(Selected)` to the battlefield lowers to
//! `Effect::PutFromHand`; any other `ChooseObjects` keeps refusing. All samples
//! are hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// `TEMPLATE` with each `@name@` placeholder replaced by its value.
fn fill(template: &str, pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .fold(template.to_string(), |s, (k, v)| s.replace(k, v))
}

const CHOOSE: &str = r#"{"kind":"Effect","args":{"result":@result@,"operation":{"kind":"ChooseObjects","args":{"player":@player@,"objects":@objects@,"count":@count@,"constraints":[]}}}}"#;
const MOVE: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Move","args":{"objects":{"kind":"Selected","args":@selected@},"destination":@dest@,"qualifiers":[]}}}}"#;
/// A `Zone` `Card` set over the controller's hand with filter `@filter@`.
const HAND: &str = r#"{"kind":"Zone","args":{"kind":"Card","filter":@filter@,"scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Hand"}}}}"#;
/// A plain `Battlefield` arrival, tapped when `@tapped@` is `true`, under the
/// ability controller's control.
const BATTLEFIELD: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":@tapped@},"controller":{"Player":{"kind":"AbilityController"}}}}"#;

fn choose(player: &str, objects: &str, count: &str, result: u32) -> String {
    let n = result.to_string();
    fill(
        CHOOSE,
        &[
            ("@player@", player),
            ("@objects@", objects),
            ("@count@", count),
            ("@result@", &n),
        ],
    )
}

fn mv(selected: u32, dest: &str) -> String {
    let n = selected.to_string();
    fill(MOVE, &[("@selected@", &n), ("@dest@", dest)])
}

fn hand(filter: &str) -> String {
    fill(HAND, &[("@filter@", filter)])
}

fn battlefield(tapped: bool) -> String {
    let t = if tapped { "true" } else { "false" };
    fill(BATTLEFIELD, &[("@tapped@", t)])
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const ONE: &str = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;
const LAND: &str = r#"{"kind":"CardType","args":"Land"}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

fn body(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(
        r#"{{"instructions":[{}]}}"#,
        instructions.join(",")
    ));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// CR 608.2d, 110.2, 614.1d: "you may put a land card from your hand onto the
/// battlefield" is one `PutFromHand`, untapped, and the same pair with a
/// tapped arrival keeps the flag.
#[test]
fn a_may_put_of_a_hand_card_onto_the_battlefield_lowers() {
    for (json, card_type, tapped) in [
        (LAND, CardType::Land, false),
        (CREATURE, CardType::Creature, true),
    ] {
        let got = body(&[
            choose(YOU, &hand(json), ONE, 0),
            mv(0, &battlefield(tapped)),
        ]);
        let Ok(effects) = got else {
            panic!("the pair lowers ({json}): {got:?}");
        };
        let [
            Effect::PutFromHand {
                filter,
                upto,
                tapped: flag,
            },
        ] = effects.as_slice()
        else {
            panic!("one PutFromHand, got {effects:?}");
        };
        assert_eq!(
            *filter,
            Filter::AllOf(vec![Filter::Card, Filter::Type(card_type)])
        );
        assert_eq!(*upto, 1);
        assert_eq!(*flag, tapped);
    }
}

/// A `Battlefield` arrival in the one state `Attacking`, with `tapped`,
/// `or_planeswalker` and the named `player` (JSON) as given.
fn attacking_arrival(tapped: bool, or_planeswalker: bool, player: &str) -> String {
    format!(
        r#"{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[{{"Attacking":{{"or_planeswalker":{or_planeswalker},"player":{player}}}}}],"tapped":{tapped}}},"controller":{{"Player":{{"kind":"AbilityController"}}}}}}}}"#
    )
}

/// CR 508.4: "put a creature card from your hand onto the battlefield tapped
/// and attacking" is one `PutAttacking` over the hand's filter.
#[test]
fn a_put_tapped_and_attacking_from_hand_lowers() {
    let dest = attacking_arrival(true, false, "null");
    let got = body(&[choose(YOU, &hand(CREATURE), ONE, 0), mv(0, &dest)]);
    let Ok(effects) = got else {
        panic!("the pair lowers: {got:?}");
    };
    let [Effect::PutAttacking { from }] = effects.as_slice() else {
        panic!("one PutAttacking, got {effects:?}");
    };
    assert_eq!(
        *from,
        Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)])
    );
}

/// Every other attacking arrival keeps its refusal, by name of the pair
/// (CR 508.4): untapped, a planeswalker as a choice, a named player, and the
/// same put from a graveyard or a library.
#[test]
fn every_other_attacking_arrival_keeps_its_refusal() {
    let named = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    for (label, dest) in [
        ("untapped", attacking_arrival(false, false, "null")),
        ("or a planeswalker", attacking_arrival(true, true, "null")),
        ("a named player", attacking_arrival(true, false, named)),
    ] {
        let got = body(&[choose(YOU, &hand(CREATURE), ONE, 0), mv(0, &dest)]);
        // Refused, or the plain pick of `pick_set.rs`.
        let plain = matches!(got.as_deref(), Ok([Effect::Pick(_), ..]));
        assert!(got.is_err() || plain, "{label}: {got:?}");
    }
    let yard = r#"{"kind":"Zone","args":{"kind":"Card","filter":{"kind":"CardType","args":"Creature"},"scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}}"#;
    let dest = attacking_arrival(true, false, "null");
    let got = body(&[choose(YOU, yard, ONE, 0), mv(0, &dest)]);
    let plain = matches!(got.as_deref(), Ok([Effect::Pick(_), ..]));
    assert!(plain, "from a graveyard: {got:?}");
}

/// Every shape the pair does not take keeps its refusal: a chooser who is
/// not you, another player's hand, another controller as it enters, a state
/// as it arrives, no move, and a move of another result. (A count past one
/// or an exact one is `ChooseCards`, `choose_cards.rs`.)
#[test]
fn every_other_shape_keeps_its_refusal() {
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let opponents_hand = r#"{"kind":"Zone","args":{"kind":"Card","filter":{"kind":"CardType","args":"Land"},"scope":{"Players":{"players":{"kind":"Players","args":{"kind":"Opponent","args":{"kind":"AbilityController"}}},"zone":"Hand"}}}}"#;
    let owner_controls = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"OwnerOf","args":{"kind":"AbilityController"}}}}}"#;
    let attacking = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[{"Attacking":{"or_planeswalker":true,"player":null}}],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
    let plain = battlefield(false);
    let land_hand = hand(LAND);
    let pair = |player: &str, objects: &str, count: &str, dest: &str| {
        body(&[choose(player, objects, count, 0), mv(0, dest)])
    };
    for (label, got) in [
        ("a target chooser", pair(target, &land_hand, ONE, &plain)),
        (
            "another player's hand",
            pair(YOU, opponents_hand, ONE, &plain),
        ),
        (
            "another controller",
            pair(YOU, &land_hand, ONE, owner_controls),
        ),
        (
            "a state as it arrives",
            pair(YOU, &land_hand, ONE, attacking),
        ),
        ("no move", body(&[choose(YOU, &land_hand, ONE, 0)])),
        (
            "a move of another result",
            body(&[choose(YOU, &land_hand, ONE, 0), mv(1, &plain)]),
        ),
    ] {
        // Refused, or the plain pick of `pick_set.rs`.
        let plain = matches!(got.as_deref(), Ok([Effect::Pick(_), ..]));
        assert!(got.is_err() || plain, "{label}: {got:?}");
    }
}
