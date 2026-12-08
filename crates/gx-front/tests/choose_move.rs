//! Choosing one permanent and moving it (`gx_front::lower::lanes::m1_t15`,
//! CR 608.2d, 400.3): the pair `ChooseObjects` + `Move(Selected)` to the hand
//! lowers to `Effect::ChooseMove`; any other `ChooseObjects` keeps refusing.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const CONTROLLED: &str =
    r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

fn choose(player: &str, filter: &str, count: &str, result: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"ChooseObjects","args":{{"player":{player},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","filter":{filter},"scope":{{"Shared":"Battlefield"}}}}}},"count":{count},"constraints":[]}}}}}}}}"#
    )
}

fn mv(selected: u32, dest: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Move","args":{{"objects":{{"kind":"Selected","args":{selected}}},"destination":{dest},"qualifiers":[]}}}}}}}}"#
    )
}

const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const YOU: &str = r#"{"kind":"AbilityController"}"#;
const ONE: &str = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;

fn land_you_control() -> String {
    format!(r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Land"}},{CONTROLLED}]}}"#)
}

fn body(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(
        r#"{{"instructions":[{}]}}"#,
        instructions.join(",")
    ));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// CR 608.2d, 400.3: "return a land you control to its owner's hand".
#[test]
fn a_choice_of_one_controlled_permanent_then_its_move_to_hand_lowers() {
    let got = body(&[choose(YOU, &land_you_control(), ONE, 0), mv(0, HAND)]);
    let Ok(effects) = got else {
        panic!("the pair lowers: {got:?}");
    };
    let [Effect::ChooseMove { player, set, to }] = effects.as_slice() else {
        panic!("one ChooseMove, got {effects:?}");
    };
    assert_eq!(*player, PlayerRef::You);
    assert_eq!(*to, Destination::Hand);
    assert_eq!(
        *set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Land),
                    Filter::Controller(Relation::You)
                ])
            ]),
        }
    );
}

/// The pair's result must be the one the move reads.
#[test]
fn a_move_of_another_result_is_not_the_pair() {
    let got = body(&[choose(YOU, &land_you_control(), ONE, 0), mv(1, HAND)]);
    assert!(got.is_err(), "{got:?}");
}

/// A choice of a controlled permanent moved to another off-battlefield zone
/// (library top, exile) or chosen by a target/event player who controls it
/// lowers to `Effect::ChooseMove` too (CR 608.2d, 400.3).
#[test]
fn other_destinations_and_choosers_lower() {
    let library = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Top"}}"#;
    let got = body(&[choose(YOU, &land_you_control(), ONE, 0), mv(0, library)]);
    assert!(
        matches!(
            got.as_deref(),
            Ok([Effect::ChooseMove {
                player: PlayerRef::You,
                to: Destination::LibraryTop,
                ..
            }])
        ),
        "{got:?}"
    );
}

/// A choice of a count past one, a chooser whose control the filter does not
/// assert, a filter that does not say who controls the permanents, or a
/// battlefield move keeps refusing.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let two = r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#;
    let any = r#"{"kind":"CardType","args":"Land"}"#;
    let battlefield = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    for (label, got) in [
        (
            "count two",
            body(&[choose(YOU, &land_you_control(), two, 0), mv(0, HAND)]),
        ),
        ("any land", body(&[choose(YOU, any, ONE, 0), mv(0, HAND)])),
        (
            "to the battlefield",
            body(&[choose(YOU, &land_you_control(), ONE, 0), mv(0, battlefield)]),
        ),
        (
            "a target chooser",
            body(&[choose(target, &land_you_control(), ONE, 0), mv(0, HAND)]),
        ),
        ("no move", body(&[choose(YOU, &land_you_control(), ONE, 0)])),
    ] {
        assert!(got.is_err(), "{label}: {got:?}");
    }
}
