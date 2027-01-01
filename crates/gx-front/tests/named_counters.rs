//! Named counters lower (CR 122.1): `{"Named":"StunCounter"}` is
//! `Counter::Stun` (CR 122.1d) and `{"Named":"PageCounter"}` is
//! `Counter::Page`; any other name refuses by `CounterName::<name>`. The two
//! cost parts that put or remove counters on the source lower to
//! `CostPart::PutCountersOnSource` and `CostPart::RemoveCounters` (CR 118.3,
//! 602.2b, 122.6).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

/// The source as a `Recipients`: the objects of `One(Source)`.
const SOURCE: &str = r#"{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}"#;

/// The smallest body an activated ability can carry: gain 1 life.
const BODY: &str = r#"{"instructions":[{"args":{"operation":{"args":{
    "amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},
    "kind":"GainLife"},"result":4294967295},"kind":"Effect"}]}"#;

/// One placement that puts `n` counters of `kind` on the source.
fn placement(kind: &str, n: u32) -> String {
    format!(
        r#"{{"amount":{{"args":{n},"kind":"Constant"}},"kind":{kind},"recipients":{SOURCE},"selection":null}}"#
    )
}

/// One removal from the source of an exact `n` counters of `kind`.
fn removal(kind: &str, n: u32) -> String {
    format!(
        r#"{{"amount":{{"Count":{{"args":{n},"kind":"Constant"}}}},"kind":{kind},"player":null,"recipients":{SOURCE},"selection":null}}"#
    )
}

/// An activated ability with `parts` as its cost parts and `body` as its body.
fn activation(parts: &[String], body: &str) -> String {
    let parts = parts.join(",");
    format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{body},
        "cost":{{"parts":[{parts}]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
        "origin":"Ordinary"}}}}"#
    )
}

fn activated(sample: &str) -> Ability {
    ability::ability(&json(sample)).expect("the sample lowers")
}

fn refused(sample: &str) -> String {
    ability::ability(&json(sample)).expect_err("refused")
}

fn cost_of(a: &Ability) -> &gx_ir::cost::Cost {
    match a {
        Ability::Activated { cost, .. } => cost,
        other => panic!("not an activated ability: {other:?}"),
    }
}

/// A `PutCounters` operation on the source of `n` counters of `kind`.
fn put_effect(kind: &str, n: u32) -> String {
    format!(
        r#"{{"instructions":[{{"args":{{"operation":{{"args":{{"placements":[{}]}},"kind":"PutCounters"}},"result":4294967295}},"kind":"Effect"}}]}}"#,
        placement(kind, n)
    )
}

/// CR 122.1d: a stun counter lowers to its own kind, not `CounterKind::Named`.
#[test]
fn a_stun_counter_on_the_source_lowers() {
    let a = activated(&activation(
        &[],
        &put_effect(r#"{"Named":"StunCounter"}"#, 1),
    ));
    let Ability::Activated { body, .. } = a else {
        unreachable!()
    };
    let [Effect::AddCounters { counter, .. }] = body.effects.as_slice() else {
        panic!("one add counters: {:?}", body.effects);
    };
    assert_eq!(*counter, Counter::Stun);
}

/// CR 122.1c, 122.1h: two kinds the rules give a meaning lower to their own
/// kinds, none to a plain one.
#[test]
fn shield_and_finality_counters_lower_to_their_own_kinds() {
    for (name, want) in [
        ("ShieldCounter", Counter::Shield),
        ("FinalityCounter", Counter::Finality),
    ] {
        let a = activated(&activation(
            &[],
            &put_effect(&format!(r#"{{"Named":"{name}"}}"#), 2),
        ));
        let Ability::Activated { body, .. } = a else {
            unreachable!()
        };
        let [Effect::AddCounters { counter, count, .. }] = body.effects.as_slice() else {
            panic!("one add counters: {:?}", body.effects);
        };
        assert_eq!((*counter, count), (want, &Num::Fixed(2)), "{name}");
    }
}

/// CR 122.1: a page counter lowers too.
#[test]
fn a_page_counter_on_the_source_lowers() {
    let a = activated(&activation(
        &[format!(
            r#"{{"PutCounters":[{}]}}"#,
            placement(r#"{"Named":"PageCounter"}"#, 2)
        )],
        BODY,
    ));
    assert_eq!(
        cost_of(&a).parts,
        vec![CostPart::PutCountersOnSource {
            kind: Counter::Page,
            count: 2,
        }]
    );
}

/// CR 118.3, 602.2b, 122.6: removing a named counter from the source as a
/// cost keeps the kind and the exact count.
#[test]
fn removing_a_named_counter_from_the_source_lowers() {
    let a = activated(&activation(
        &[format!(
            r#"{{"RemoveCounters":{{"removals":[{}]}}}}"#,
            removal(r#"{"Named":"PageCounter"}"#, 1)
        )],
        BODY,
    ));
    assert_eq!(
        cost_of(&a).parts,
        vec![CostPart::RemoveCounters {
            from: ObjSet::One(ObjRef::Source),
            counter: Some(Counter::Page),
            count: Num::Fixed(1),
        }]
    );
}

/// CR 122.1: a named counter this engine has no id for refuses by its name.
#[test]
fn an_unknown_named_counter_refuses_by_name() {
    assert_eq!(
        refused(&activation(
            &[],
            &put_effect(r#"{"Named":"NoSuchCounter"}"#, 1)
        )),
        "CounterName::NoSuchCounter"
    );
}

/// CR 122.1: each named counter with no rules meaning of its own lowers to its
/// own kind, as an effect on the source and as a cost removal.
#[test]
fn the_m1p_named_counters_lower_to_their_kinds() {
    for (name, want) in [
        ("GoldCounter", Counter::Gold),
        ("SoulCounter", Counter::Soul),
        ("IncubationCounter", Counter::Incubation),
        ("FellowshipCounter", Counter::Fellowship),
        ("DivinityCounter", Counter::Divinity),
        ("RevivalCounter", Counter::Revival),
        ("WishCounter", Counter::Wish),
        ("BaitCounter", Counter::Bait),
        ("StashCounter", Counter::Stash),
    ] {
        let kind = format!(r#"{{"Named":"{name}"}}"#);
        let Ability::Activated { body, .. } = activated(&activation(&[], &put_effect(&kind, 1)))
        else {
            unreachable!()
        };
        let [Effect::AddCounters { counter, .. }] = body.effects.as_slice() else {
            panic!("{name}: one add counters: {:?}", body.effects);
        };
        assert_eq!(*counter, want, "{name} put");
        let a = activated(&activation(
            &[format!(
                r#"{{"RemoveCounters":{{"removals":[{}]}}}}"#,
                removal(&kind, 1)
            )],
            BODY,
        ));
        assert_eq!(
            cost_of(&a).parts,
            vec![CostPart::RemoveCounters {
                from: ObjSet::One(ObjRef::Source),
                counter: Some(want),
                count: Num::Fixed(1),
            }],
            "{name} remove"
        );
    }
}

/// CR 122.1: a name in the list of counters with no rules meaning of their own
/// lowers to its `Plain` index, as an effect and as a cost removal; a counter
/// with a rule of its own keeps its refusal by name.
#[test]
fn the_plain_counters_lower_to_their_index() {
    for (name, want) in [
        ("OilCounter", Counter::Plain(0)),
        ("SporeCounter", Counter::Plain(2)),
    ] {
        let kind = format!(r#"{{"Named":"{name}"}}"#);
        let Ability::Activated { body, .. } = activated(&activation(&[], &put_effect(&kind, 1)))
        else {
            unreachable!()
        };
        let [Effect::AddCounters { counter, .. }] = body.effects.as_slice() else {
            panic!("{name}: one add counters: {:?}", body.effects);
        };
        assert_eq!(*counter, want, "{name} put");
        let a = activated(&activation(
            &[format!(
                r#"{{"RemoveCounters":{{"removals":[{}]}}}}"#,
                removal(&kind, 3)
            )],
            BODY,
        ));
        assert_eq!(
            cost_of(&a).parts,
            vec![CostPart::RemoveCounters {
                from: ObjSet::One(ObjRef::Source),
                counter: Some(want),
                count: Num::Fixed(3),
            }],
            "{name} remove"
        );
    }
    for name in ["Shield", "Finality", "Time", "Flying", "Poison", "Rad"] {
        assert!(
            !gx_ir::effect::PLAIN_COUNTERS.contains(&name),
            "{name} has a rule of its own"
        );
    }
}

/// CR 122.1: a gold counter removed as a cost by the ability's controller (the
/// real card's `player`, `Exactly` count) keeps the kind and the count.
#[test]
fn a_gold_cost_removal_by_the_controller_lowers() {
    let removal = format!(
        r#"{{"amount":{{"Count":{{"Exactly":{{"args":1,"kind":"Constant"}}}}}},"kind":{{"Named":"GoldCounter"}},"player":{{"kind":"AbilityController"}},"recipients":{SOURCE},"selection":null}}"#
    );
    let a = activated(&activation(
        &[format!(
            r#"{{"RemoveCounters":{{"removals":[{removal}]}}}}"#
        )],
        BODY,
    ));
    assert_eq!(
        cost_of(&a).parts,
        vec![CostPart::RemoveCounters {
            from: ObjSet::One(ObjRef::Source),
            counter: Some(Counter::Gold),
            count: Num::Fixed(1),
        }]
    );
}

/// CR 122.1b: a keyword counter's name lowers to its index in the keyword
/// counters' list, as an effect.
#[test]
fn the_keyword_counters_lower_to_their_index() {
    for (name, want) in [
        ("FlyingCounter", Counter::Keyword(0)),
        ("IndestructibleCounter", Counter::Keyword(8)),
        ("TrampleCounter", Counter::Keyword(13)),
    ] {
        let kind = format!(r#"{{"Named":"{name}"}}"#);
        let Ability::Activated { body, .. } = activated(&activation(&[], &put_effect(&kind, 1)))
        else {
            unreachable!()
        };
        let [Effect::AddCounters { counter, .. }] = body.effects.as_slice() else {
            panic!("{name}: one add counters: {:?}", body.effects);
        };
        assert_eq!(*counter, want, "{name} put");
    }
}

/// CR 608.2d: a counter on a creature the ability's controller picks as it
/// resolves is one pick and then the counters on it; for another player and for
/// "up to one" it is the pick of a set, which the counters then name.
#[test]
fn a_counter_on_a_picked_creature_is_a_pick_and_then_the_counters() {
    let creatures = r#"{"args":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"kind":"Objects"}"#;
    let pick = |count: &str, player: &str| {
        put_effect(r#"{"PowerToughness":[1,1]}"#, 1)
            .replace(SOURCE, creatures)
            .replace(
                r#""selection":null"#,
                &format!(
                    r#""selection":{{"count":{{"{count}":{{"args":1,"kind":"Constant"}}}},"player":{{"kind":"{player}"}}}}"#
                ),
            )
    };
    let a = activated(&activation(&[], &pick("AsManyAsCan", "AbilityController")));
    let Ability::Activated { body, .. } = a else {
        unreachable!()
    };
    let [
        Effect::ChoosePermanent(..),
        Effect::AddCounters { on, .. },
    ] = body.effects.as_slice()
    else {
        panic!("a pick then the counters: {:?}", body.effects);
    };
    assert_eq!(*on, ObjSet::One(ObjRef::Picked(u8::MAX)));
    for (count, player, by, most) in [
        ("UpTo", "AbilityController", PlayerRef::You, true),
        ("AsManyAsCan", "EventSubject", PlayerRef::EventSubject, false),
    ] {
        let a = activated(&activation(&[], &pick(count, player)));
        let Ability::Activated { body, .. } = a else {
            unreachable!()
        };
        let [Effect::Pick(p), Effect::AddCounters { on, .. }] = body.effects.as_slice() else {
            panic!("a pick then the counters: {:?}", body.effects);
        };
        assert_eq!((p.by, p.up_to), (by, most));
        assert_eq!(*on, ObjSet::Moved(p.keep));
    }
}

#[test]
fn counters_removed_this_way_are_what_the_removal_did() {
    let draw = r#"{"args":{"operation":{"args":{"amount":{"args":0,"kind":"CountersRemoved"},
        "players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},
        "result":4294967295},"kind":"Effect"}"#;
    let of = |amount: &str, recipients: &str| {
        let gone = format!(
            r#"{{"args":{{"operation":{{"args":{{"removals":[{{"amount":{amount},"kind":{{"PowerToughness":[1,1]}},"player":{{"kind":"AbilityController"}},"recipients":{recipients},"selection":null}}]}},"kind":"RemoveCounters"}},"result":0}},"kind":"Effect"}}"#
        );
        activation(&[], &format!(r#"{{"instructions":[{gone},{draw}]}}"#))
    };
    let Ability::Activated { body, .. } = activated(&of(r#""All""#, SOURCE)) else {
        unreachable!()
    };
    let [Effect::RemoveCounters(..), Effect::Draw(_, n)] = body.effects.as_slice() else {
        panic!("the removal, then the draw: {:?}", body.effects);
    };
    assert_eq!(*n, Num::Expr(Box::new(Expr::Performed(0))));
}
