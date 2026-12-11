//! The M1P-7 lane's lowering (`gx_front::lower::lanes::m1p_created`; CR 614.1a,
//! 614.6, 615.1a): a resolving spell's "if that creature would die this turn,
//! exile it instead" lowers to `Effect::DieExileThisTurn` and its "prevent all
//! combat damage that would be dealt to it this turn" to
//! `Effect::PreventToObject`, both over the spell's first target. The shapes
//! are the release's own for Oracle ids 3f404fe4, 57fe941c, d14f313c and
//! 6336401f; every other shape keeps today's refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjRef, ObjSet};
use gx_front::ir::shield::{CreatedShield, PreventToObject};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram;
use gx_ir::ability::Ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The `CreateReplacement` operations of the first spell of a face, as the
/// release writes them.
fn replacements(card: &Value) -> Vec<Value> {
    let spell = &card
        .get("abilities")
        .and_then(Value::arr)
        .expect("abilities")[0];
    let ins = spell
        .get("args")
        .and_then(|a| a.get("body"))
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .expect("a spell body");
    ins.iter()
        .filter_map(|i| i.get("args")?.get("operation"))
        .filter(|op| op.get("kind").and_then(Value::str) == Some("CreateReplacement"))
        .cloned()
        .collect()
}

/// Runs `each` over the faces whose Oracle id starts with one of `prefixes`;
/// false with no release. One pass over the release for all prefixes.
fn visit_many(prefixes: &[&str], mut each: impl FnMut(&str, &Schema, &ogram::FaceRec)) -> bool {
    let Some(dir) = ogram::default_dir() else {
        println!("created_replacements: SKIP: {}", ogram::ABSENT);
        return false;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut seen = vec![0usize; prefixes.len()];
    rel.faces(|f, _| {
        for (i, prefix) in prefixes.iter().enumerate() {
            if f.oracle_id.starts_with(prefix) {
                seen[i] += 1;
                each(prefix, &schema, f);
            }
        }
    })
    .expect("faces read");
    for (prefix, count) in prefixes.iter().zip(seen) {
        assert!(count > 0, "{prefix} is in the release");
    }
    true
}

/// Runs `each` over the faces whose Oracle id starts with `prefix`; false with
/// no release.
fn visit(prefix: &str, mut each: impl FnMut(&Schema, &ogram::FaceRec)) -> bool {
    visit_many(&[prefix], |_, schema, f| each(schema, f))
}

/// The object the replacement names: the spell's first target.
fn first_target() -> ObjSet {
    ObjSet::One(ObjRef::Target(0))
}

/// CR 614.1a, 614.6: the three die-exile spells lower whole, and their body
/// holds the effect after the damage.
#[test]
fn the_die_exile_spells_lower() {
    for id in ["3f404fe4", "57fe941c", "d14f313c"] {
        visit(id, |schema, f| {
            let ops = replacements(&f.card);
            let [op] = ops.as_slice() else {
                panic!("{id}: one replacement")
            };
            assert_eq!(
                ability::effect(op).expect("lowers"),
                Effect::DieExileThisTurn(first_target()),
                "{id}"
            );
            let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
            let Some(Ability::Spell(body)) = l.card.abilities.first() else {
                panic!("{id}: a spell")
            };
            assert_eq!(
                body.effects.last(),
                Some(&Effect::DieExileThisTurn(first_target())),
                "{id}"
            );
        });
    }
}

/// CR 615.1a, 510.2: combat damage to the one object is prevented.
#[test]
fn the_prevention_spell_lowers() {
    visit("6336401f", |_, f| {
        let ops = replacements(&f.card);
        let [op] = ops.as_slice() else {
            panic!("one replacement")
        };
        assert_eq!(
            ability::effect(op).expect("lowers"),
            Effect::PreventToObject(Box::new(PreventToObject {
                set: first_target(),
                combat_only: true,
            }))
        );
    });
}

/// CR 615.1, 615.3, 510.2: "prevent all combat damage that would be dealt this
/// turn" (`source_kind: Any`, `sources: Any`, `recipients: Any`) lowers whole
/// on the release's spells.
#[test]
fn all_combat_damage_spells_lower() {
    let want = Effect::CreateShield(Box::new(CreatedShield {
        sources: Filter::Any,
        combat_only: true,
        gain_prevented: false,
    }));
    visit_many(
        &["27e9db49", "932708ae", "98423a34", "cbf743a5"],
        |id, schema, f| {
            let ops = replacements(&f.card);
            let [op] = ops.as_slice() else {
                panic!("{id}: one replacement");
            };
            assert_eq!(ability::effect(op).expect("lowers"), want, "{id}");
            let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
            let Some(Ability::Spell(body)) = l.card.abilities.first() else {
                panic!("{id}: a spell");
            };
            assert_eq!(
                body.effects.as_slice(),
                core::slice::from_ref(&want),
                "{id}"
            );
        },
    );
}

const TARGET: &str =
    r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"SameObject"}"#;
const EXILE: &str = r#"{"args":{"change":{"SetDestination":"Exile"}},"kind":"ModifyEvent"}"#;
const PREVENT: &str = r#"{"args":{"change":{"PreventDamage":"All"}},"kind":"ModifyEvent"}"#;

fn body(op: &str) -> String {
    format!(
        r#"{{"instructions":[{{"args":{{"operation":{op},"result":4294967294}},"kind":"Effect"}}]}}"#
    )
}

fn zone_change(to: &str, op: &str, duration: &str) -> Value {
    json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":{duration:?},
        "event":{{"ZoneChange":{{"from":"Battlefield","objects":{TARGET},"to":{to:?}}}}},
        "limit":"UntilExpired"}}}}"#,
        body(op)
    ))
}

fn damage(kind: &str, op: &str) -> Value {
    json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
        "event":{{"Damage":{{"grouping":"SourceRecipient","kind":{kind:?},
        "recipients":{{"Objects":{TARGET}}},"source_kind":"Any","sources":{{"kind":"Any"}},
        "subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
        body(op)
    ))
}

/// A noncombat damage prevention is the same shape with `combat_only` unset.
#[test]
fn any_damage_is_not_combat_only() {
    assert_eq!(
        ability::effect(&damage("Any", PREVENT)).expect("lowers"),
        Effect::PreventToObject(Box::new(PreventToObject {
            set: first_target(),
            combat_only: false,
        }))
    );
}

/// CR 615.1, 615.3, 510.2, 611.2c, 400.7: "prevent all combat damage that
/// would be dealt to and dealt by [target creature] this turn" (`Either` of
/// recipient and permanent-source arms over the same `SameObject(Target)`)
/// lowers to `PreventToObject` followed by `CreateShield` in one body.
#[test]
fn to_and_by_target_creature_lowers() {
    let want = [
        Effect::PreventToObject(Box::new(PreventToObject {
            set: first_target(),
            combat_only: true,
        })),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::SameObject(ObjRef::Target(0)),
            combat_only: true,
            gain_prevented: false,
        })),
    ];
    visit_many(&["38a12bd7", "6c270e6a", "d39a492e"], |id, schema, f| {
        let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
        let has = l.card.abilities.iter().any(|a| match a {
            Ability::Activated { body, .. } | Ability::Spell(body) => {
                body.effects.windows(2).any(|w| w == want)
            }
            _ => false,
        });
        assert!(has, "{id}: expected to-and-by pair in {:?}", l.card.abilities);
    });
}

/// CR 615.1, 615.3, 510.2, 611.2c, 400.7: "prevent all combat damage that
/// would be dealt to and dealt by this creature this turn" (`Either` over
/// `SameObject(Source)`, Oracle ids 12a8c546 and f8b5d2f4) lowers to
/// `PreventToObject` followed by `CreateShield` over `ObjRef::Source`.
#[test]
fn to_and_by_source_creature_lowers() {
    let want = [
        Effect::PreventToObject(Box::new(PreventToObject {
            set: ObjSet::One(ObjRef::Source),
            combat_only: true,
        })),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::SameObject(ObjRef::Source),
            combat_only: true,
            gain_prevented: false,
        })),
    ];
    visit_many(&["12a8c546", "f8b5d2f4"], |id, schema, f| {
        let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
        let has = l.card.abilities.iter().any(|a| match a {
            Ability::Activated { body, .. } => body.effects.windows(2).any(|w| w == want),
            _ => false,
        });
        assert!(has, "{id}: expected source to-and-by pair in {:?}", l.card.abilities);
    });
}

/// Another destination, duration, change or event stays refused by the
/// operation's own kind.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let others = [
        // A destination other than exile.
        zone_change(
            "Graveyard",
            r#"{"args":{"change":{"SetDestination":"Hand"}},"kind":"ModifyEvent"}"#,
            "EndOfTurn",
        ),
        // Another zone pair: a replaced move to the hand.
        zone_change("Hand", EXILE, "EndOfTurn"),
        // A longer duration.
        zone_change("Graveyard", EXILE, "Indefinite"),
        // A prevention body on a zone change.
        zone_change("Graveyard", PREVENT, "EndOfTurn"),
        // An exile body on a damage event.
        damage("Combat", EXILE),
    ];
    for op in &others {
        let err = ability::effect(op).expect_err("refused");
        assert!(err.contains("CreateReplacement"), "{err}");
    }
}
