//! "As this enters, you may have it enter as a copy of a permanent": the enter family
//! (`gx_front::lower::enter`) lowers the optional `CopyOf` entry change with no exceptions, on the
//! battlefield, with no duration, to `Entry::copy` (CR 614.1c, 614.12, 707.2). The samples are the
//! parser's shape written by hand; no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const SELF_ENTERS: &str = r#"{"Enter":{"objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;

fn effect(change: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ModifyEvent","args":{{"change":{change}}}}},"result":4294967295}}}}"#
    )
}

fn copy_of(exceptions: &str, zone: &str, until: &str) -> String {
    effect(&format!(
        r#"{{"Entry":{{"CopyOf":{{"exceptions":{exceptions},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"{zone}"}},"filter":{{"kind":"CardType","args":"Creature"}}}}}},"until":{until}}}}}}}"#
    ))
}

fn optional(body: &[String]) -> String {
    format!(
        r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{}]}},"decider":{{"kind":"AbilityController"}}}}}}"#,
        body.join(",")
    )
}

fn lower(body: &[String]) -> Result<Ability, String> {
    ability::ability(&json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"SourceEntering","event":{SELF_ENTERS},"body":{{"instructions":[{}]}}}}}}"#,
        body.join(",")
    )))
}

/// CR 614.1c, 707.2: "you may have it enter as a copy of a creature".
#[test]
fn an_optional_copy_of_a_battlefield_permanent_lowers() {
    let Ok(Ability::Enter(e)) = lower(&[optional(&[copy_of("[]", "Battlefield", "null")])]) else {
        panic!("not an entry");
    };
    let c = e.copy.expect("the copy entry");
    assert_eq!(c.filter, Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]));
    assert!(!c.tapped);
    assert!(!e.tapped && e.counters.is_empty());
}

/// CR 614.1d: the same replacement says it enters tapped as a copy.
#[test]
fn entering_tapped_as_a_copy_is_the_copys() {
    let tap = effect(r#"{"SetTapped":true}"#);
    let Ok(Ability::Enter(e)) = lower(&[optional(&[copy_of("[]", "Battlefield", "null"), tap])])
    else {
        panic!("not an entry");
    };
    assert!(e.copy.is_some_and(|c| c.tapped));
    assert!(!e.tapped);
}

/// Anything the first slice does not do stays refused, by name.
#[test]
fn exceptions_another_zone_and_a_duration_refuse() {
    let named = |b: String| lower(&[optional(&[b])]).err().unwrap_or_default();
    assert_eq!(named(copy_of(r#"[{"x":1}]"#, "Battlefield", "null")), "shape:enter copy exceptions");
    assert_eq!(named(copy_of("[]", "Graveyard", "null")), "shape:enter copy zone");
    assert_eq!(named(copy_of("[]", "Battlefield", r#""EndOfTurn""#)), "shape:enter copy until");
}
