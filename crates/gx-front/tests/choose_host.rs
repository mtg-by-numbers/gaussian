//! Choosing a permanent and attaching to it (`gx_front::lower::lanes::sb_host`,
//! CR 608.2d, 701.3a): the pair `ChooseObjects` + `Attach(Result)` lowers to
//! `Effect::AttachToChosen`, one pick list; any other pair keeps refusing.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const ONE: &str = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;
const YOU: &str = r#"{"kind":"AbilityController"}"#;
const SOURCE: &str = r#"{"kind":"One","args":{"kind":"Source"}}"#;
const LAND: &str = r#"{"kind":"CardType","args":"Land"}"#;

fn choose(player: &str, count: &str, result: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"ChooseObjects","args":{{"player":{player},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","filter":{LAND},"scope":{{"Shared":"Battlefield"}}}}}},"count":{count},"constraints":[]}}}}}}}}"#
    )
}

fn attach(what: &str, result: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Attach","args":{{"attachments":{what},"host":{{"kind":"Result","args":{{"result":{result},"index":0}}}}}}}}}}}}"#
    )
}

fn body(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(
        r#"{{"instructions":[{}]}}"#,
        instructions.join(",")
    ));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// CR 608.2d, 701.3a: "attach this Aura to a land of your choice".
#[test]
fn a_choice_then_the_attach_to_its_result_lowers() {
    let got = body(&[choose(YOU, ONE, 0), attach(SOURCE, 0)]);
    let Ok(effects) = got else {
        panic!("the pair lowers: {got:?}");
    };
    let [Effect::AttachToChosen { what, player, set }] = effects.as_slice() else {
        panic!("one AttachToChosen, got {effects:?}");
    };
    assert_eq!((*what, *player), (ObjRef::Source, PlayerRef::You));
    assert!(matches!(
        set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    ));
}

/// "That land's controller": the chooser is the controller of the event's object.
#[test]
fn another_chooser_is_kept() {
    let player = r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
    let got = body(&[choose(player, ONE, 0), attach(SOURCE, 0)]);
    let Ok(effects) = got else {
        panic!("the pair lowers: {got:?}");
    };
    let [Effect::AttachToChosen { player, .. }] = effects.as_slice() else {
        panic!("one AttachToChosen, got {effects:?}");
    };
    assert_eq!(*player, PlayerRef::ControllerOf(ObjRef::Target(0)));
}

/// "You may attach it": the pair inside an `Optional` is one `May`, never a
/// yes or no and then a second pick.
#[test]
fn an_optional_pair_is_one_may() {
    let pair = [choose(YOU, ONE, 0), attach(SOURCE, 0)].join(",");
    let got = body(&[format!(
        r#"{{"kind":"Optional","args":{{"decider":{YOU},"body":{{"instructions":[{pair}]}}}}}}"#
    )]);
    let Ok(effects) = got else {
        panic!("lowers: {got:?}");
    };
    let [Effect::May(steps)] = effects.as_slice() else {
        panic!("one May, got {effects:?}");
    };
    assert!(matches!(steps.as_slice(), [Effect::AttachToChosen { .. }]));
}

/// Another result, a count past one, or a missing attach keep the refusal.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let two = r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#;
    for (label, got) in [
        (
            "another result",
            body(&[choose(YOU, ONE, 0), attach(SOURCE, 1)]),
        ),
        (
            "count two",
            body(&[choose(YOU, two, 0), attach(SOURCE, 0)]),
        ),
        ("no attach", body(&[choose(YOU, ONE, 0)])),
    ] {
        // Refused, or the plain pick of `pick_set.rs`.
        let plain = matches!(got.as_deref(), Ok([Effect::Pick(_), ..]));
        assert!(got.is_err() || plain, "{label}: {got:?}");
    }
}
