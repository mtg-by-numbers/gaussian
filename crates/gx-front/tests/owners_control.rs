//! "Each player gains control of all [permanents] they own"
//! (`gx_front::lower::owners`, CR 613.1b, 108.3). All samples are
//! hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::json;
use gx_front::lower::ability;

const BOUND: &str = r#"{"kind":"Bound","args":0}"#;
const OWNED: &str =
    r#"{"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"Bound","args":0}}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

/// The effects of a spell whose one instruction is a loop over all players
/// with this `change`, `filter` members and `duration`.
fn lowered(change: &str, parts: &str, duration: &str) -> Result<Vec<Effect>, String> {
    let op = format!(
        r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{parts}]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}},"changes":[{change}],"duration":"{duration}","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}"#
    );
    let inner = format!(
        r#"{{"kind":"Effect","args":{{"operation":{op},"result":4294967295}}}}"#
    );
    let each = format!(
        r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"body":{{"instructions":[{inner}]}},"in_chosen_direction":false,"players":{{"kind":"All"}},"starting_with":null}}}}"#
    );
    let spell = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{each}]}}}}}}"#
    );
    let Ability::Spell(b) = ability::ability(&json::parse(spell.as_bytes()).expect("parses"))?
    else {
        panic!("not a spell");
    };
    Ok(b.effects)
}

fn control() -> String {
    format!(r#"{{"kind":"SetController","args":{BOUND}}}"#)
}

/// The loop is one effect holding the permanents' filter without the owner.
#[test]
fn owners_regain_control_of_creatures() {
    let parts = format!("{CREATURE},{OWNED}");
    let got = lowered(&control(), &parts, "Indefinite").expect("lowers");
    assert_eq!(
        got,
        vec![Effect::OwnersGainControl(Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature)
        ]))]
    );
}

/// A change that is not control, a limited duration, or a set that does not
/// name its owner by the loop's player is not this shape. The first lowers as the
/// loop it is (CR 108.3), the others keep a refusal.
#[test]
fn any_other_shape_keeps_its_refusal() {
    let parts = format!("{CREATURE},{OWNED}");
    let other = r#"{"kind":"SetController","args":{"kind":"AbilityController"}}"#;
    let own_loop = lowered(other, &parts, "Indefinite").expect("lowers as a loop");
    assert!(!own_loop.iter().any(|e| matches!(e, Effect::OwnersGainControl(_))));
    assert!(lowered(&control(), &parts, "UntilEndOfTurn").is_err());
    // No owner conjunct: the set is not the owners' own.
    assert!(lowered(&control(), CREATURE, "Indefinite").is_err());
}
