//! "As this enters, you may have it enter as a copy of a permanent": the enter family
//! (`gx_front::lower::enter`) lowers the optional `CopyOf` entry change with no exceptions, on the
//! battlefield, with no duration, to `Entry::copy` (CR 614.1c, 614.12, 707.2). The samples are the
//! parser's shape written by hand; no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::filter::{CardType, Filter, Relation, Zone};
use gx_front::ir::keyword::Keyword;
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

const HASTE: &str = r#"[{"kind":"AddAbilities","args":[{"kind":"Keyword","args":{"kind":"Haste"}}]}]"#;

/// CR 707.9a, 611.2a: "except it has haste" and "until end of turn" are both taken.
#[test]
fn the_haste_exception_and_the_end_of_turn_duration_lower() {
    for (ex, until, haste, eot) in [
        (HASTE, r#""EndOfTurn""#, true, true),
        (HASTE, "null", true, false),
        ("[]", r#""EndOfTurn""#, false, true),
    ] {
        let Ok(Ability::Enter(e)) = lower(&[optional(&[copy_of(ex, "Battlefield", until)])]) else {
            panic!("not an entry");
        };
        let c = e.copy.expect("the copy entry");
        let want: &[Keyword] = if haste { &[Keyword::Haste] } else { &[] };
        assert_eq!((&c.except.add_keywords[..], c.until_end_of_turn), (want, eot));
        assert_eq!(c.except.is_empty(), !haste);
    }
}

/// Anything the engine does not do stays refused, by name.
#[test]
fn another_exception_zone_and_duration_refuse() {
    let named = |b: String| lower(&[optional(&[b])]).err().unwrap_or_default();
    assert_eq!(named(copy_of(r#"[{"x":1}]"#, "Battlefield", "null")), "CopyException::?");
    assert_eq!(named(copy_of("null", "Battlefield", "null")), "shape:enter copy exceptions");
    // A quoted ability is read where a granted one is, and refused by the name of what it lacks.
    let quoted = r#"[{"kind":"AddAbilities","args":[{"kind":"Keyword","args":{"kind":"Haste"}},{"kind":"Triggered","args":{}}]}]"#;
    assert_eq!(named(copy_of(quoted, "Battlefield", "null")), "EventSpec::?");
    assert_eq!(named(copy_of("[]", "Exile", "null")), "shape:enter copy zone");
    assert_eq!(named(copy_of("[]", "Battlefield", r#""UntilLeaves""#)), "shape:enter copy until");
}

/// CR 404.1, 707.2: a creature card in a graveyard, everyone's or its controller's; no opponent's alone.
#[test]
fn a_copy_of_a_card_in_a_graveyard_lowers() {
    let of = |players: &str| {
        lower(&[optional(&[effect(&format!(
            r#"{{"Entry":{{"CopyOf":{{"exceptions":[],"objects":{{"kind":"Zone","args":{{"kind":"Card","scope":{{"Players":{{"players":{players},"zone":"Graveyard"}}}},"filter":{{"kind":"CardType","args":"Creature"}}}}}},"until":null}}}}}}"#
        ))])])
    };
    let yard = Filter::Zone(Zone::Graveyard);
    let creature = Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]);
    let yours = Filter::Owner(Relation::You);
    for (players, want) in [
        (r#"{"kind":"All"}"#, vec![yard.clone(), creature.clone()]),
        (r#"{"kind":"One","args":{"kind":"AbilityController"}}"#, vec![yard, yours, creature]),
    ] {
        let Ok(Ability::Enter(e)) = of(players) else {
            panic!("not an entry");
        };
        assert_eq!(e.copy.expect("the copy entry").filter, Filter::AllOf(want));
    }
    assert_eq!(of(r#"{"kind":"Opponents"}"#).err().as_deref(), Some("PlayerSet::Opponents"));
}
