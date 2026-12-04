//! A trigger on "you tap a permanent for `{C}`" (`EventSpec::TappedForManaOf`,
//! CR 106.12a): the event lowers to [`TriggerEvent::TappedForMana`] with the
//! colourless mana term as the mana type produced, and any other mana term
//! refuses as a shape this lane does not lower (605.1b, 605.4a). The samples
//! are hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability::{ability, trigger_event};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Mana;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A mana term operand of family `family` and form `form` (no operands).
fn term(family: &str, form: &str) -> String {
    format!(r#"{{"kind":"Term","args":{{"family":"{family}","form":"{form}","operands":[]}}}}"#)
}

/// The release's event: an ability controller taps any permanent for `{C}`.
fn tapped_for(mana: &str) -> String {
    format!(
        r#"{{"TappedForManaOf":{{"by":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},
            "mana":{mana},"objects":{{"kind":"Any"}}}}}}"#
    )
}

/// The body: "add an additional {C}".
const ADD_C: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"AddMana",
    "args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"restriction":null,
    "mana":{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Colorless"}}}}}}]}"#;

/// A triggered ability with `event` and the add-`{C}` body.
fn triggered(event: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,
        "limits":{{"per_turn":null,"total":null}},
        "announcement":{{"modes":null,"targets":[]}},"body":{ADD_C},"event":{event}}}}}"#
    ))
}

/// CR 106.12a, 605.1b, 605.4a: the release lowers to the tapped-for-mana
/// event, colourless, tapped by the ability's controller.
#[test]
fn the_release_lowers_to_tapped_for_colourless() {
    let Ability::Triggered { event, .. } = ability(&triggered(&tapped_for(&term(
        "ManaProduce",
        "ManaProduceC",
    ))))
    .expect("the release lowers") else {
        panic!("not a triggered ability");
    };
    assert_eq!(
        event,
        TriggerEvent::TappedForMana {
            by: PlayerSet::One(PlayerRef::You),
            objects: Filter::Any,
            produced: Mana::C,
        }
    );
}

/// CR 106.1: a term for mana of any type (a colour) is a different shape: it
/// refuses by name, never as the colourless one.
#[test]
fn another_mana_kind_refuses() {
    for m in [
        term("ManaProduce", "ManaProduceW"),
        term("ManaProduce", "ManaProduceG"),
        term("ManaProduce", "ManaOfTheChosenColor"),
        term("ManaSymbol", "ManaCostC"),
    ] {
        assert_eq!(
            trigger_event(&json(&tapped_for(&m))),
            Err("shape:tapped for mana kind".to_owned()),
            "{m}"
        );
    }
}
