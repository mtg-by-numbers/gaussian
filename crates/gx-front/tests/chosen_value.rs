//! Chosen creature type and colour (CR 614.1c, 607.2, 205.3m, 105.1): the entry
//! choice, the readers of the choice (the `Chosen` filter leaf, the source's
//! `ChosenType` static, `Chosen` mana) and the four pool cards that carry them.
//! The shapes are the release's own JSON, built here; the real-release test
//! skips when no release is present.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::cda::CdaChange;
use gx_front::ir::change::Change;
use gx_front::ir::enter::{Choose, Entry};
use gx_front::ir::filter::Filter;
use gx_front::json::{self, Value};
use gx_front::lower::{self, enter};
use gx_front::ogram;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("json parses")
}

/// The release's entry choice of `kind` with `count` and `except` as written.
fn choice_with(kind: &str, options: &str, count: &str, except: &str) -> Value {
    parse(&format!(
        r#"{{"active":"SourceEntering","event":{{"Enter":{{"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue",
        "args":{{"choosers":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"kind":"{kind}","terms":{{"count":{count},
        "options":{options},"except":{except},"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}]}}}}"#
    ))
}

const ONE: &str = r#"{"Exactly":{"kind":"Constant","args":1}}"#;

/// The release's entry choice of one kind (count exactly one, no exceptions).
fn entry_choice(kind: &str, options: &str) -> Value {
    choice_with(kind, options, ONE, "[]")
}

fn lowered_entry(x: &Value) -> Entry {
    match enter::ability(x) {
        Some(Ok(Ability::Enter(e))) => *e,
        other => panic!("expected an entry, got {other:?}"),
    }
}

/// CR 614.1c, 205.3m: "as this enters, choose a creature type".
#[test]
fn entry_choice_of_a_creature_type_lowers() {
    let e = lowered_entry(&entry_choice("CreatureType", "[]"));
    assert_eq!(
        e,
        Entry {
            choose: Some(Choose::CreatureType),
            ..Entry::default()
        }
    );
}

/// CR 614.1c, 105.1: "as this enters, choose a colour" (options: any colour).
#[test]
fn entry_choice_of_a_colour_lowers() {
    let opts =
        r#"[{"kind":"Term","args":{"family":"ChoosableColor","form":"AnyColor","operands":[]}}]"#;
    let e = lowered_entry(&entry_choice("Color", opts));
    assert_eq!(e.choose, Some(Choose::Colour));
}

/// A choice of another count, with exceptions, or of another kind stays refused.
#[test]
fn other_entry_choices_stay_refused() {
    let two = choice_with("CreatureType", "[]", &ONE.replace('1', "2"), "[]");
    let except = choice_with("CreatureType", "[]", ONE, r#"[{"kind":"Any"}]"#);
    let number = entry_choice("Number", "[]");
    for x in [two, except, number] {
        assert_eq!(enter::ability(&x), Some(Err("shape:enter choice".into())));
    }
}

/// CR 607.2: the `Chosen` filter leaf reads the source's choice.
#[test]
fn chosen_filter_leaves_lower() {
    let f =
        |k: &str| lower::filter::filter(&parse(&format!(r#"{{"kind":"Chosen","args":"{k}"}}"#)));
    assert_eq!(f("CreatureType"), Ok(Filter::ChosenType));
    assert_eq!(f("Color"), Ok(Filter::ChosenColour));
    assert!(f("Number").is_err());
}

/// CR 607.2, 613.1d: the source's "is the chosen type in addition" static.
#[test]
fn chosen_type_static_change_lowers() {
    let c = parse(r#"{"kind":"ChosenType","args":{"kind":"CreatureType","mode":"Add"}}"#);
    let got = lower::cda::change(&c)
        .expect("a family arm")
        .expect("lowers");
    let Change::Cda(x) = got else {
        panic!("expected a Cda change");
    };
    assert_eq!(x.change, CdaChange::AddChosenType);
    let set = parse(r#"{"kind":"ChosenType","args":{"kind":"CreatureType","mode":"Set"}}"#);
    assert!(lower::cda::change(&set).is_none_or(|r| r.is_err()));
}

/// The four pool cards of the M1 lists that carry a chosen type or colour
/// lower (by Oracle id, never by name).
#[test]
fn the_four_chosen_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("chosen_value: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 4] = [
        "4fb00dbe-1f82-4ba6-b18c-97e816d10d3a",
        "3525e263-e29a-49bf-a29f-fb3ce43bbd33",
        "8cf38025-5821-45a0-9483-266353b7e82d",
        "1f91297a-ec2b-4ea8-9198-aa1daac20ff8",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 4, "every id is one face");
}
