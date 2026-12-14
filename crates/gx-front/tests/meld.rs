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
        .map(|l| l.name.as_str())
        .collect();
    // A melded card whose own record the front end refuses is not in the pool at all.
    assert!(results.is_subset(&named), "a card taken for a melded one: {results:?}");
    assert!(results.len() >= 4, "the melded cards: {}", results.len());
}
