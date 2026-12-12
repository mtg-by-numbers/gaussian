//! One player chooses `n` permanents they control, then the choice is acted on
//! (`gx_front::lower::lanes::choose_act`, CR 608.2d, 609.3): `ChooseObjects` +
//! `Move`, `Destroy` or `SetTapped` of `Selected` lowers to `Effect::ChooseAct`
//! with the control conjunct taken out; every other shape keeps a refusal.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{ChooseAct, ChooseActKind, Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const EVENT: &str = r#"{"kind":"EventSubject"}"#;

fn controlled_by(p: &str) -> String {
    format!(r#"{{"kind":"ControlledBy","args":{{"kind":"One","args":{p}}}}}"#)
}

fn creature_of(p: &str) -> String {
    format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{}]}}"#,
        controlled_by(p)
    )
}

fn choose(player: &str, filter: &str, count: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{"player":{player},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","filter":{filter},"scope":{{"Shared":"Battlefield"}}}}}},"count":{count},"constraints":[]}}}}}}}}"#
    )
}

fn act(op: &str, a: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"{op}","args":{a}}}}}}}"#
    )
}

const SEL: &str = r#"{"kind":"Selected","args":0}"#;

fn destroy() -> String {
    act(
        "Destroy",
        &format!(r#"{{"objects":{SEL},"regeneration":true}}"#),
    )
}

fn untap() -> String {
    act("SetTapped", &format!(r#"{{"objects":{SEL},"tapped":false}}"#))
}

fn to(dest: &str) -> String {
    act(
        "Move",
        &format!(r#"{{"objects":{SEL},"destination":{dest},"qualifiers":[]}}"#),
    )
}

fn n_of(n: u32) -> String {
    format!(r#"{{"AsManyAsCan":{{"kind":"Constant","args":{n}}}}}"#)
}

fn body(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(r#"{{"instructions":[{}]}}"#, ins.join(",")));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

fn one(ins: &[String]) -> ChooseAct {
    let got = body(ins);
    let Ok(effects) = got else {
        panic!("lowers: {got:?}");
    };
    let [Effect::ChooseAct(x)] = effects.as_slice() else {
        panic!("one ChooseAct, got {effects:?}");
    };
    (**x).clone()
}

fn creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    }
}

/// CR 608.2d: "target opponent chooses a creature they control. Destroy it."
#[test]
fn a_targets_choice_is_destroyed_and_the_control_conjunct_goes() {
    let x = one(&[choose(TARGET, &creature_of(TARGET), &n_of(1)), destroy()]);
    assert_eq!(x.player, PlayerRef::Target(0));
    assert_eq!(x.set, creatures());
    assert_eq!((x.n, x.act), (1, ChooseActKind::Destroy));
}

/// A count of two to the library top; the event's player untaps.
#[test]
fn the_library_and_untap_acts_lower() {
    let top = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Top"}}"#;
    let x = one(&[choose(YOU, &creature_of(YOU), &n_of(2)), to(top)]);
    assert_eq!((x.n, x.act), (2, ChooseActKind::Move(Destination::LibraryTop)));
    let x = one(&[choose(EVENT, &creature_of(EVENT), &n_of(1)), untap()]);
    assert_eq!((x.player, x.act), (PlayerRef::EventSubject, ChooseActKind::Untap));
}

/// A set that does not say the chooser controls it, or says another player does,
/// a later read of the result, and any other count or act keep their refusal.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let any = r#"{"kind":"CardType","args":"Creature"}"#;
    let up_to = r#"{"UpTo":{"kind":"Constant","args":1}}"#;
    for (label, got) in [
        ("no control conjunct", body(&[choose(TARGET, any, &n_of(1)), destroy()])),
        (
            "another player's",
            body(&[choose(TARGET, &creature_of(YOU), &n_of(1)), destroy()]),
        ),
        (
            "up to",
            body(&[choose(TARGET, &creature_of(TARGET), up_to), destroy()]),
        ),
        (
            "a read of the result",
            body(&[choose(TARGET, &creature_of(TARGET), &n_of(1)), destroy(), destroy()]),
        ),
    ] {
        assert!(got.is_err(), "{label}: {got:?}");
    }
}
