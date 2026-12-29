//! A library search that is not the first instruction of its body: the move of
//! its found cards names the search by result id, and lowers to the engine's
//! one found set when that search is the one most recently walked
//! (`gx_front::lower::library`, CR 701.23, 608.2c).
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::ObjSet;
use gx_front::ir::library::{Chosen, Library};
use gx_front::json::{self, Value};
use gx_front::lower::ability;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const BF: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}}"#;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// A search for one basic land type, its cards kept as result `res`.
fn search(res: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{res},"operation":{{"kind":"Search","args":{{"also":[],"choices":[{{"constraints":[],"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"filter":{{"kind":"Subtype","args":"Plains"}}}}],"either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU}, "top":null}}}}}}}}"#
    )
}

/// A move of search result `sel` onto the battlefield tapped.
fn put(res: u32, sel: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{res},"operation":{{"kind":"Move","args":{{"destination":{BF},"objects":{{"kind":"Selected","args":{sel}}},"qualifiers":[]}}}}}}}}"#
    )
}

fn shuffle(res: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{res},"operation":{{"kind":"Shuffle","args":{{"excluding":null,"players":{{"kind":"One","args":{YOU}}}}}}}}}}}"#
    )
}

fn gain(res: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{res},"operation":{{"kind":"GainLife","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{YOU}}}}}}}}}}}"#
    )
}

fn optional(body: &str) -> String {
    format!(r#"{{"kind":"Optional","args":{{"decider":{YOU},"body":{{"instructions":[{body}]}}}}}}"#)
}

fn spell(body: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}}}}}}"#
    ))
}

fn puts(a: &Ability) -> Vec<Chosen> {
    let Ability::Spell(b) = a else {
        panic!("not a spell: {a:?}");
    };
    let mut out = Vec::new();
    collect(&b.effects, &mut out);
    out
}

fn collect(es: &[Effect], out: &mut Vec<Chosen>) {
    for e in es {
        if let Effect::Library(l) = e
            && let Library::Put { from, .. } = &**l
        {
            out.push(from.clone());
        }
    }
}

/// The first search is not the body's first instruction.
#[test]
fn a_search_after_another_instruction_puts_its_found_card() {
    let body = [gain(0), search(1), put(2, 1), shuffle(3)].join(",");
    let a = ability::ability(&spell(&body)).expect("lowers");
    assert_eq!(puts(&a), vec![Chosen::Selected(0)]);
}

/// "You may ..., then search": the search and its put share a nested body.
#[test]
fn a_search_inside_an_optional_body_puts_its_found_card() {
    let body = [gain(0), optional(&[search(1), put(2, 1)].join(","))].join(",");
    assert!(ability::ability(&spell(&body)).is_ok());
}

/// Two searches in turn: each put takes its own search's cards.
#[test]
fn two_searches_in_turn_each_put_their_own() {
    let body = [search(0), put(1, 0), search(2), put(3, 2)].join(",");
    let a = ability::ability(&spell(&body)).expect("lowers");
    assert_eq!(puts(&a), vec![Chosen::Selected(0), Chosen::Selected(0)]);
}

/// A put that names the earlier of two searches refuses.
#[test]
fn a_put_naming_the_earlier_search_refuses() {
    let body = [search(0), search(1), put(2, 0)].join(",");
    assert_eq!(
        ability::ability(&spell(&body)).unwrap_err(),
        "shape:selected"
    );
}

/// A put before any search, or naming a result no search made, refuses.
#[test]
fn a_put_with_no_search_refuses() {
    for body in [put(0, 0), [gain(0), put(1, 5)].join(",")] {
        assert_eq!(
            ability::ability(&spell(&body)).unwrap_err(),
            "shape:selected"
        );
    }
    let body = [search(0), put(1, 3)].join(",");
    assert_eq!(
        ability::ability(&spell(&body)).unwrap_err(),
        "shape:selected"
    );
}

/// A search inside a nested body is not live after that body ends.
#[test]
fn a_nested_search_is_not_live_after_its_body() {
    let body = [optional(&search(0)), put(1, 0)].join(",");
    assert_eq!(
        ability::ability(&spell(&body)).unwrap_err(),
        "shape:selected"
    );
}

/// "... then untap that land": the found card read after it was put.
fn untap_found(res: u32, of: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{res},"operation":{{"kind":"SetTapped","args":{{"objects":{{"kind":"One","args":{{"kind":"Result","args":{{"index":0,"phase":"After","result":{of}}}}}}},"tapped":false}}}}}}}}"#
    )
}

fn untapped_set(a: &Ability) -> Option<ObjSet> {
    let Ability::Spell(b) = a else {
        panic!("not a spell: {a:?}");
    };
    b.effects.iter().find_map(|e| match e {
        Effect::Untap(s) => Some(s.clone()),
        _ => None,
    })
}

/// The found card read after its put is the objects that put moved (CR 400.7,
/// 608.2c), named by the put's effect index.
#[test]
fn a_found_card_read_after_its_put_is_that_puts_moved_set() {
    let body = [search(0), put(1, 0), shuffle(2), untap_found(3, 1)].join(",");
    let a = ability::ability(&spell(&body)).expect("lowers");
    assert_eq!(untapped_set(&a), Some(ObjSet::Moved(1)));
}

/// The search's own result read after its one put is the card where that put sent it (CR 400.7j, 701.23a).
#[test]
fn a_search_read_after_its_put_is_the_card_that_put_moved() {
    use gx_front::ir::effect::KEPT;
    let body = [search(0), put(1, 0), untap_found(2, 0)].join(",");
    let a = ability::ability(&spell(&body)).expect("lowers");
    assert_eq!(untapped_set(&a), Some(ObjSet::Moved(KEPT + 1)));
    let Ability::Spell(b) = &a else { panic!("not a spell") };
    let kept = |e: &Effect| matches!(e, Effect::Kept(k, _) if *k == KEPT + 1);
    assert_eq!(b.effects.iter().filter(|e| kept(e)).count(), 1);
}

/// A read of a result that no instruction made keeps the refusal.
#[test]
fn a_read_of_a_result_that_moved_nothing_found_refuses() {
    let body = [search(0), put(1, 0), untap_found(2, 5)].join(",");
    assert_eq!(
        ability::ability(&spell(&body)).unwrap_err(),
        "shape:result after"
    );
}

/// "If it's a sorcery card, gain 1 life": a condition on the found card read
/// after its put (CR 400.7, 608.2c), the set of what that put moved that
/// passes the filter, at least one.
fn if_found_is(res: u32, of: u32) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"ObjectMatches","args":{{"filter":{{"kind":"CardType","args":"Sorcery"}},"object":{{"kind":"Result","args":{{"index":0,"phase":"After","result":{of}}}}}}}}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}}}}"#,
        gain(res)
    )
}

#[test]
fn an_if_on_the_found_card_tests_what_the_put_moved() {
    use gx_front::ir::filter::Filter;
    use gx_front::ir::flow::Cond;
    use gx_front::ir::value::{Cmp, Value as Num};
    let body = [search(0), put(1, 0), shuffle(2), if_found_is(3, 1)].join(",");
    let Ability::Spell(b) = ability::ability(&spell(&body)).expect("lowers") else {
        panic!("not a spell");
    };
    let cond = b.effects.iter().find_map(|e| match e {
        Effect::If { cond, .. } => Some(cond.clone()),
        _ => None,
    });
    let moved = ObjSet::MovedWhere(1, Box::new(Filter::Type(gx_front::ir::filter::CardType::Sorcery)));
    assert_eq!(
        cond,
        Some(Cond::Compare(Num::Count(Box::new(moved)), Cmp::Ge, Num::Fixed(1)))
    );
}

/// A condition on a result that is no search's put keeps the refusal.
#[test]
fn an_if_on_a_result_that_moved_nothing_found_refuses() {
    let body = [search(0), put(1, 0), if_found_is(2, 5)].join(",");
    assert_eq!(
        ability::ability(&spell(&body)).unwrap_err(),
        "shape:result after"
    );
}
