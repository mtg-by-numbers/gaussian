//! A library search for one card of each of several filters
//! (`gx_front::lower::library::pair`, CR 701.23b). All samples are
//! hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::Filter;
use gx_front::ir::library::{Library, Pair};
use gx_front::json;
use gx_front::lower::ability;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const UP_TO_1: &str = r#"{"UpTo":{"kind":"Constant","args":1}}"#;

fn choice(count: &str, subtype: &str, constraints: &str) -> String {
    format!(
        r#"{{"constraints":{constraints},"count":{count},"filter":{{"kind":"Subtype","args":"{subtype}"}}}}"#
    )
}

/// What a spell of a search of these choices lowers to.
fn lowered(choices: &[String]) -> Result<Library, String> {
    let choices = choices.join(",");
    let body = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Search","args":{{"also":[],"choices":[{choices}],"either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}}}}}"#
    );
    let spell = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}}}}}}"#
    );
    let Ability::Spell(b) = ability::ability(&json::parse(spell.as_bytes()).expect("parses"))?
    else {
        panic!("not a spell");
    };
    match b.effects.as_slice() {
        [Effect::Library(l)] => Ok((**l).clone()),
        other => panic!("not one library instruction: {other:?}"),
    }
}

fn each(n: usize) -> Vec<String> {
    ["Forest", "Plains", "Island", "Swamp", "Mountain", "Desert"]
        .iter()
        .take(n)
        .map(|t| choice(UP_TO_1, t, "[]"))
        .collect()
}

/// Two to five "up to one" choices are one search of one card of each; six
/// do not lower.
#[test]
fn up_to_five_filters_are_one_pair_and_six_refuse() {
    for n in 2..=5 {
        let Ok(Library::SearchPair {
            pair: Pair::OfEach(f),
            into: 0,
            ..
        }) = lowered(&each(n))
        else {
            panic!("{n} filters");
        };
        assert_eq!(f.len(), n);
        assert_eq!(f[0], Filter::Subtype("Forest".into()));
    }
    assert_eq!(lowered(&each(6)).unwrap_err(), "shape:search choices");
}

/// A choice that has a constraint keeps its refusal.
#[test]
fn a_constrained_choice_refuses() {
    let c = r#"[{"CommonProperty":"LandTypes"}]"#;
    let two = vec![choice(UP_TO_1, "Forest", c), choice(UP_TO_1, "Plains", "[]")];
    assert_eq!(lowered(&two).unwrap_err(), "shape:search choices");
    let one = vec![choice(UP_TO_1, "Forest", c)];
    assert_eq!(lowered(&one).unwrap_err(), "shape:search constraint");
}
