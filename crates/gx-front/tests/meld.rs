//! Lowering for `Operation::Meld` (CR 701.42a) and `ObjectFilter::Name` on
//! invented input: a plain arrival lowers, any other arrival refuses by name.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::{self};
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::card::Layout;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet};

const STAND_IN: &str = "00000000-0000-0000-0000-000000003940";

fn face(op_args: &str) -> FaceRec {
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Meld","args":{op_args}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: STAND_IN.into(),
        name: "Stand In".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: parse(s.as_bytes()).expect("sample JSON parses"),
    }
}

const PAIR: &str = r#"{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"Name","args":"Left Half"}}}"#;

fn args(entry: &str, into: &str) -> String {
    format!(r#"{{"objects":{PAIR},"into":{into},"entry":{entry}}}"#)
}

const PLAIN: &str = r#"{"controller":null,"tapped":false,"counters":[],"states":[]}"#;

#[test]
fn name_filter_lowers_and_an_empty_name_refuses() {
    let v = parse(br#"{"kind":"Name","args":"Left Half"}"#).unwrap();
    assert_eq!(lower::filter::filter(&v), Ok(Filter::Named("Left Half".into())));
    let v = parse(br#"{"kind":"Name","args":""}"#).unwrap();
    assert!(lower::filter::filter(&v).is_err());
}

#[test]
fn plain_meld_lowers() {
    let r = lower::lower(&face(&args(PLAIN, r#""Whole Stand In""#)));
    let Ability::Spell(b) = r.expect("lowers").abilities.remove(0) else {
        panic!("expected spell");
    };
    let [Effect::Meld { objects, into }] = b.effects.as_slice() else {
        panic!("one meld: {:?}", b.effects);
    };
    assert_eq!(into, "Whole Stand In");
    let ObjSet::Zone { filter, .. } = objects else {
        panic!("a zone set: {objects:?}");
    };
    assert_eq!(filter, &Filter::AllOf(vec![Filter::Permanent, Filter::Named("Left Half".into())]));
}

#[test]
fn any_other_arrival_or_no_name_refuses() {
    let tapped = r#"{"controller":null,"tapped":true,"counters":[],"states":[]}"#;
    let state = r#"{"controller":null,"tapped":false,"counters":[],"states":[{"kind":"Attacking"}]}"#;
    let owner = r#"{"controller":{"kind":"Owner"},"tapped":false,"counters":[],"states":[]}"#;
    for entry in [tapped, state, owner] {
        assert!(lower::lower(&face(&args(entry, r#""Whole Stand In""#))).is_err(), "{entry}");
    }
    assert!(lower::lower(&face(&args(PLAIN, r#""""#))).is_err());
}

/// A face line the way the release writes a meld record, on invented names.
fn line(meld: &str) -> FaceRec {
    let s = format!(
        r#"{{"identity":{{"provider_id":"{STAND_IN}","face_index":0,"layout":"meld"}},"name":"Left Half","status":"unique","readings":[],"context":{{"printed_power_toughness":{{"kind":"Absent"}},"meld":{meld}}}}}"#
    );
    FaceRec::of(parse(s.as_bytes()).expect("sample JSON parses"))
}

#[test]
fn a_record_names_its_partner_and_the_card_the_pair_makes() {
    let r = line(r#"{"partner":"Right Half","result":"Whole"}"#);
    assert_eq!(r.layout, "meld");
    assert_eq!(r.meld, Some(("Right Half".into(), "Whole".into())));
    // The melded card has no such field; a half named only in part, or empty, names no pair.
    assert_eq!(line("null").meld, None);
    assert_eq!(line(r#"{"partner":"Right Half"}"#).meld, None);
    assert_eq!(line(r#"{"partner":"","result":"Whole"}"#).meld, None);
}

/// Every meld record of the pinned release that lowers is `Layout::Meld`, and a card keeps its
/// pair names: the halves that name a partner, and the melded cards that name none.
#[test]
fn the_meld_cards_of_the_release_lower_as_meld() {
    let Some(dir) = ogram::default_dir() else {
        println!("meld: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = lower::cached(&rel).expect("the release lowers");
    let melds: Vec<_> = pool.iter().filter(|l| l.layout == Layout::Meld).collect();
    assert!(melds.len() >= 7, "the melded cards lower: {}", melds.len());
    assert!(melds.iter().any(|l| l.meld.is_none()), "a melded card names no partner");
    for l in &melds {
        assert!(l.faces.is_empty(), "a meld record is one face");
        if let Some((p, m)) = &l.meld {
            assert!(!p.is_empty() && !m.is_empty() && p != &l.name);
        }
    }
    assert!(pool.iter().all(|l| l.layout == Layout::Meld || l.meld.is_none()));
}

/// `Lowered::is_meld_result` holds only for cards some half names as the result of its meld
/// (CR 701.42a, 712.1): no half or other card is taken for a melded one.
#[test]
fn the_melded_cards_are_the_names_the_halves_give() {
    let Some(dir) = ogram::default_dir() else {
        println!("meld: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = lower::cached(&rel).expect("the release lowers");
    let named: std::collections::BTreeSet<&str> = pool
        .iter()
        .filter_map(|l| l.meld.as_ref().map(|(_, m)| m.as_str()))
        .collect();
    let results: std::collections::BTreeSet<&str> = pool
        .iter()
        .filter(|l| l.is_meld_result())
        // Both halves of 3989308a are refused (022b42a6 by name), so no half in the pool names it.
        .filter(|l| !l.oracle_id.starts_with("3989308a"))
        .map(|l| l.name.as_str())
        .collect();
    // A melded card whose own record the front end refuses is not in the pool at all.
    assert!(results.is_subset(&named), "a card taken for a melded one: {results:?}");
    assert!(results.len() >= 4, "the melded cards: {}", results.len());
}

/// A meld card's ability as the release writes it, on invented names: the choice of the
/// partner by name, the exile of the source and the pick, and the meld of what the exile made.
fn chain(entry: &str, tail: &str) -> FaceRec {
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Land"],"supertypes":[],"subtypes":[],"mana_cost":null,"power_toughness":null}},"abilities":[{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary","body":{{"instructions":[
{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{"constraints":[],"count":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"Name","args":"Left Half"}}]}}}}}},"player":{{"kind":"AbilityController"}}}}}}}}}},
{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"Move","args":{{"destination":{{"Exile":{{"arrival":{{"counters":[],"states":[]}},"visibility":"FaceUp"}}}},"objects":{{"kind":"Union","args":[{{"kind":"One","args":{{"kind":"Source"}}}},{{"kind":"Selected","args":0}}]}},"qualifiers":[]}}}}}}}},
{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Meld","args":{{"entry":{entry},"into":"Whole Stand In","objects":{{"kind":"Transition","args":{{"phase":"After","result":1}}}}}}}}}}}}{tail}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: STAND_IN.into(),
        name: "Right Half".into(),
        pool: true,
        layout: "meld".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: Some(("Left Half".into(), "Whole Stand In".into())),
        card: parse(s.as_bytes()).expect("sample JSON parses"),
    }
}

#[test]
fn the_choose_exile_meld_chain_lowers_to_one_meld() {
    let l = lower::lower(&chain(PLAIN, "")).expect("the chain lowers");
    let Ability::Activated { body, .. } = &l.abilities[0] else { panic!("activated") };
    let [Effect::Meld { objects, into }] = body.effects.as_slice() else {
        panic!("one meld: {:?}", body.effects);
    };
    assert_eq!(into, "Whole Stand In");
    let ObjSet::Zone { filter, .. } = objects else { panic!("a zone set") };
    assert!(format!("{filter:?}").contains("Named(\"Left Half\")"), "{filter:?}");
}

#[test]
fn a_chain_with_another_arrival_or_a_later_read_keeps_its_refusal() {
    let tapped = r#"{"controller":null,"tapped":true,"counters":[],"states":[]}"#;
    assert!(lower::lower(&chain(tapped, "")).is_err());
    let reads = r#",{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Reveal","args":{"objects":{"kind":"Selected","args":0}}}}}"#;
    assert!(lower::lower(&chain(PLAIN, reads)).is_err());
}

#[test]
fn a_name_that_is_not_the_partners_refuses() {
    let Some(dir) = ogram::default_dir() else {
        println!("meld: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = gx_front::census::Schema::new(&rel.schema).expect("schema");
    let mut f = chain(PLAIN, "");
    assert!(lower::judge_card(&schema, &[&f]).is_ok(), "the partner's own name is the pair's");
    f.meld = Some(("Another Half".into(), "Whole Stand In".into()));
    assert!(lower::judge_card(&schema, &[&f]).is_err(), "the compiler holds no other name");
    f.meld = None;
    assert!(lower::judge_card(&schema, &[&f]).is_err());
}
