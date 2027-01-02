//! "As this enters, you may have it enter as a copy of a permanent": the enter family
//! (`gx_front::lower::enter`) lowers the optional `CopyOf` entry change with no exceptions, on the
//! battlefield, with no duration, to `Entry::copy` (CR 614.1c, 614.12, 707.2). The samples are the
//! parser's shape written by hand; no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Counter;
use gx_front::ir::enter::{CopyCounters, CopyTest};
use gx_front::ir::filter::{CardType, Filter, Relation, Zone};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::value::Value as Num;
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

/// "If <filter>" about what result `of` recorded, then the changes `then`; `other`: what "otherwise" does.
fn if_copied(filter: &str, of: u32, then: &[String], other: &[String]) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{filter},"objects":{{"kind":"Recorded","args":{of}}}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":1}}}}}}}}}},"then":{{"instructions":[{}]}},"otherwise":{{"instructions":[{}]}}}}}}"#,
        then.join(","),
        other.join(",")
    )
}

/// The copy step with its result kept as number 0.
fn kept_copy() -> String {
    copy_of("[]", "Battlefield", "null").replace("4294967295", "0")
}

const ONE_MORE: &str = r#"{"AddCounters":{"amount":{"kind":"Constant","args":1},"kind":{"PowerToughness":[1,1]}}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const CHANGELING: &str = r#"{"Entry":{"Changes":[{"kind":"Copiable","args":[{"kind":"GrantAbility","args":{"kind":"Static","args":{"affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"AllCreatureTypes"}],"kind":{"CharacteristicDefining":{"contributes_to_color_identity":true,"keyword":{"kind":"Changeling"}}}}}}]}]}}"#;

/// CR 614.12: a counter of the copy is under no test, one of the object as it enters, or one of the permanent
/// that is copied ("if you control that creature").
#[test]
fn counters_added_to_the_copy_lower_with_their_test() {
    let yours = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    for (rest, test) in [
        (effect(ONE_MORE), CopyTest::Always),
        (
            if_copied(CREATURE, 0, &[effect(ONE_MORE)], &[]),
            CopyTest::Result(Filter::Type(CardType::Creature)),
        ),
        (
            if_copied(yours, 0, &[effect(ONE_MORE)], &[]),
            CopyTest::Copied(Filter::Controller(Relation::You)),
        ),
    ] {
        let e = match lower(&[optional(&[kept_copy(), rest])]) {
            Ok(Ability::Enter(e)) => e,
            other => panic!("not an entry: {other:?}"),
        };
        let want = CopyCounters {
            kind: Counter::PlusOne,
            n: Num::Fixed(1),
            test,
        };
        assert_eq!(e.copy.expect("the copy entry").with, [want]);
        assert!(e.counters.is_empty());
    }
}

/// CR 707.9f: an ability of the copy "if it's a creature" is an exception under that condition; under any other,
/// about another result, or with an "otherwise", the text refuses.
#[test]
fn a_keyword_of_a_copy_that_is_a_creature_lowers() {
    let then = [effect(CHANGELING)];
    let of = |i: String| lower(&[optional(&[kept_copy(), i])]);
    let e = match of(if_copied(CREATURE, 0, &then, &[])) {
        Ok(Ability::Enter(e)) => e,
        other => panic!("not an entry: {other:?}"),
    };
    let c = e.copy.expect("the copy entry").except;
    assert!(c.if_creature);
    assert_eq!(c.add_keywords, [Keyword::Changeling]);
    let land = r#"{"kind":"CardType","args":"Land"}"#;
    let refused = |i| of(i).err().unwrap_or_default();
    assert_eq!(refused(if_copied(land, 0, &then, &[])), "shape:enter copy condition");
    assert_eq!(refused(if_copied(CREATURE, 1, &then, &[])), "shape:enter copy");
    assert_eq!(refused(if_copied(CREATURE, 0, &then, &then)), "shape:enter copy");
}

/// CR 614.1c, 613.2a, 708.11: copiable entry-form choices lower to
/// `Entry::becomes_choice`, on entry alone or on entry and turn face up.
#[test]
fn copiable_entry_becomes_choices_lower() {
    let pt = |p: i32, t: i32| {
        format!(
            r#"{{"kind":"Copiable","args":[{{"kind":"SetBasePowerToughness","args":{{"power":{{"kind":"Constant","args":{p}}},"toughness":{{"kind":"Constant","args":{t}}}}}}}]}}"#
        )
    };
    let flying = r#"{"kind":"Copiable","args":[{"kind":"GrantKeyword","args":{"kind":"Flying"}}]}"#;
    let choose = effect(&format!(
        r#"{{"Entry":{{"ChooseChanges":[[{}],[{},{}]]}}}}"#,
        pt(4, 4),
        pt(2, 3),
        flying
    ));
    let e = match lower(&[choose]) {
        Ok(Ability::Enter(e)) => e,
        other => panic!("not an entry: {other:?}"),
    };
    let bc = e.becomes_choice.expect("becomes choice");
    assert!(e.when == gx_ir::enter::When::Enters && !bc.coin && bc.options.len() == 2);
    assert_eq!(bc.options[0].set_pt, Some((4, 4)));
    assert_eq!(bc.options[1].set_pt, Some((2, 3)));
    assert_eq!(bc.options[1].add_keywords, [Keyword::Flying]);

    let turn_up = json(
        r#"{"kind":"AsEvent","args":{"event":"EntersOrTurnsFaceUp","object":{"kind":"Source"},"actions":{"kind":"List","args":[{"kind":"Term","args":{"family":"EnterOrFaceUpAction","form":"EntersWithPTOfChoice","operands":[{"kind":"Term","args":{"family":"PT","form":"PT","operands":[{"kind":"Integer","args":6},{"kind":"Integer","args":1}]}},{"kind":"Term","args":{"family":"PT","form":"PT","operands":[{"kind":"Integer","args":1},{"kind":"Integer","args":6}]}}]}}]}}}"#,
    );
    let e2 = match ability::ability(&turn_up) {
        Ok(Ability::Enter(e)) => e,
        other => panic!("not a turn-up entry: {other:?}"),
    };
    let bc2 = e2.becomes_choice.expect("turn-up becomes");
    assert!(e2.when == gx_ir::enter::When::EntersOrTurnedUp && !bc2.coin);
    assert_eq!(bc2.options[0].set_pt, Some((6, 1)));
    assert_eq!(bc2.options[1].set_pt, Some((1, 6)));
}
