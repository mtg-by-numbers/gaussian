//! A library search for one card of each of several filters
//! (`gx_front::lower::library::pair`, CR 701.23b). All samples are
//! hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::Filter;
use gx_front::ir::filter::{CardType, Supertype};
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

const BASIC_LAND: &str = r#"{"kind":"AllOf","args":[{"kind":"Supertype","args":"Basic"},{"kind":"CardType","args":"Land"}]}"#;
const SHARED: &str = r#"[{"CommonProperty":"LandTypes"}]"#;

/// One choice of a filter, a count and constraints, as the parser prints it.
fn one(filter: &str, count: &str, constraints: &str) -> Vec<String> {
    vec![format!(
        r#"{{"constraints":{constraints},"count":{count},"filter":{filter}}}"#
    )]
}

/// Up to two basic land cards that share a land type are one pair search
/// (CR 701.23b, 205.3i, 305.6).
#[test]
fn up_to_two_basic_lands_that_share_a_type_are_one_search() {
    let up_to_2 = r#"{"UpTo":{"kind":"Constant","args":2}}"#;
    let Ok(Library::SearchPair {
        pair: Pair::SharedLandType { filter, max: 2 },
        into: 0,
        ..
    }) = lowered(&one(BASIC_LAND, up_to_2, SHARED))
    else {
        panic!("not a shared land type pair");
    };
    assert_eq!(
        filter,
        Filter::AllOf(vec![
            Filter::Supertype(Supertype::Basic),
            Filter::Type(CardType::Land)
        ])
    );
}

/// Any other filter, count or constraint keeps its refusal by name.
#[test]
fn another_filter_count_or_constraint_refuses() {
    let up_to = |n: u8| format!(r#"{{"UpTo":{{"kind":"Constant","args":{n}}}}}"#);
    let forest = r#"{"kind":"Subtype","args":"Forest"}"#;
    for (f, c, k) in [
        (forest, up_to(2), SHARED),
        (BASIC_LAND, up_to(3), SHARED),
        (BASIC_LAND, up_to(1), SHARED),
        (BASIC_LAND, up_to(2), r#"[{"CommonProperty":"CreatureTypes"}]"#),
    ] {
        assert_eq!(
            lowered(&one(f, &c, k)).unwrap_err(),
            "shape:search constraint",
            "{f} {c} {k}"
        );
    }
}

/// Every basic land card of the release prints one of the five basic land types
/// or none (CR 205.3i, 305.6): the shared land type search's rows are those
/// five. A later release with another type or two makes this fail, and says so.
#[test]
fn every_basic_land_prints_one_basic_land_type_or_none() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        eprintln!("skipped: no card data (tools/cards/fetch.sh)");
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("release opens");
    let five = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
    let names = |c: &json::Value, k: &str| -> Vec<String> {
        c.get(k)
            .and_then(json::Value::arr)
            .unwrap_or(&[])
            .iter()
            .filter_map(|v| v.str().map(str::to_string))
            .collect()
    };
    let (mut basics, mut typeless) = (0, 0);
    rel.faces(|r, line| {
        let Ok(v) = json::parse(line) else { return };
        let Some(c) = v.get("context").and_then(|c| c.get("characteristics")) else {
            return;
        };
        if !names(c, "supertypes").contains(&"Basic".to_string())
            || !names(c, "card_types").contains(&"Land".to_string())
        {
            return;
        }
        let sub = names(c, "subtypes");
        let types = sub.iter().filter(|s| five.contains(&s.as_str())).count();
        assert!(
            types <= 1 && sub.len() == types,
            "{}: a basic land with subtypes {sub:?}",
            r.oracle_id
        );
        basics += 1;
        typeless += usize::from(types == 0);
    })
    .expect("faces");
    assert!(basics > 0 && typeless > 0, "{basics} basics, {typeless} without a type");
}
