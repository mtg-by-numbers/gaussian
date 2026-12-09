//! The M1P-8a lane's lowering (`gx_front::lower::lanes::m1p_dmgrepl`; CR 614.1a,
//! 615.1a, 616.1): the static damage doublers of Oracle ids 321b5cc6 and
//! 7c340a39 lower to `Repl::DamageMultiply`, the prevention statics of 3a2bb47d
//! ("to and by this"), 291c7abf (noncombat damage to other creatures you
//! control), 91af5e35 (all damage to this) and 44e855a4 (all damage to this
//! by creatures) to `Repl::PreventDamage`. The shapes are the release's own; every
//! other shape keeps today's refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram;
use gx_ir::ability::{Ability, DamageClass, Repl};

/// The `Replacement` abilities of a face, as the release writes them.
fn replacements(card: &Value) -> Vec<Value> {
    card.get("abilities")
        .and_then(Value::arr)
        .expect("abilities")
        .iter()
        .filter(|a| a.get("kind").and_then(Value::str) == Some("Replacement"))
        .cloned()
        .collect()
}

/// Runs `each` over the faces whose Oracle id starts with `prefix`; false with
/// no release.
fn visit(prefix: &str, mut each: impl FnMut(&Schema, &ogram::FaceRec)) -> bool {
    let Some(dir) = ogram::default_dir() else {
        println!("damage_replacements: SKIP: {}", ogram::ABSENT);
        return false;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut seen = 0;
    rel.faces(|f, _| {
        if f.oracle_id.starts_with(prefix) {
            seen += 1;
            each(&schema, f);
        }
    })
    .expect("faces read");
    assert!(seen > 0, "{prefix} is in the release");
    true
}

/// The one replacement a face lowers to, through the shared ability lowering,
/// and the face judged whole; `None` with no release.
fn lowers(prefix: &str) -> Option<Repl> {
    let mut out = None;
    visit(prefix, |schema, f| {
        let rs = replacements(&f.card);
        let [r] = rs.as_slice() else {
            panic!("{prefix}: one replacement")
        };
        let Ability::Replacement(repl) = ability::ability(r).expect("lowers") else {
            panic!("{prefix}: a replacement")
        };
        let l = lower::judge(schema, f).unwrap_or_else(|e| panic!("{prefix}: {e:?}"));
        assert!(
            l.card
                .abilities
                .contains(&Ability::Replacement(repl.clone())),
            "{prefix}: the card carries it"
        );
        out = Some(repl);
    });
    out
}

/// CR 614.1a: "a source you control deals double damage to an opponent or a
/// permanent an opponent controls".
#[test]
fn the_source_doubler_lowers() {
    let Some(got) = lowers("321b5cc6") else {
        return;
    };
    assert_eq!(
        got,
        Repl::DamageMultiply {
            sources: Filter::Controller(Relation::You),
            objects: Filter::Controller(Relation::Opponent),
            players: PlayerSet::Opponents(PlayerRef::You),
            factor: 2,
        }
    );
}

/// CR 614.1a: "a creature you control deals double damage".
#[test]
fn the_creature_doubler_lowers() {
    let Some(got) = lowers("7c340a39") else {
        return;
    };
    assert_eq!(
        got,
        Repl::DamageMultiply {
            sources: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
            objects: Filter::Any,
            players: PlayerSet::All,
            factor: 2,
        }
    );
}

/// CR 615.1a, 510.2: "prevent all combat damage that would be dealt to and by
/// this" is one row whose sources and objects are both the source.
#[test]
fn the_to_and_by_prevention_lowers() {
    let Some(got) = lowers("3a2bb47d") else {
        return;
    };
    let me = Filter::SameObject(ObjRef::Source);
    assert_eq!(
        got,
        Repl::PreventDamage {
            sources: me.clone(),
            objects: me,
            players: Some(PlayerSet::All),
            kind: DamageClass::Combat,
        }
    );
}

/// CR 615.1a, 303.4: "prevent all (combat) damage that would be dealt to and
/// dealt by enchanted creature" is the `Either` of two damage events over the
/// attached object: one `PreventDamage` the compile reads as two rows.
#[test]
fn the_to_and_by_host_prevention_lowers() {
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    for (prefix, kind) in [
        ("13628636", DamageClass::Combat),
        ("634d0256", DamageClass::Any),
    ] {
        let Some(got) = lowers(prefix) else {
            return;
        };
        assert_eq!(
            got,
            Repl::PreventDamage {
                sources: host.clone(),
                objects: host.clone(),
                players: Some(PlayerSet::All),
                kind,
            },
            "{prefix}"
        );
    }
}

/// CR 615.1a, 120.2: "prevent all noncombat damage that would be dealt to
/// other creatures you control".
#[test]
fn the_noncombat_prevention_lowers() {
    let Some(got) = lowers("291c7abf") else {
        return;
    };
    assert_eq!(
        got,
        Repl::PreventDamage {
            sources: Filter::Any,
            objects: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            ]),
            players: None,
            kind: DamageClass::Noncombat,
        }
    );
}

/// CR 615.1a: "prevent all damage that would be dealt to this", from any
/// source, combat and noncombat alike.
#[test]
fn all_damage_to_this_lowers() {
    let Some(got) = lowers("91af5e35") else {
        return;
    };
    assert_eq!(
        got,
        Repl::PreventDamage {
            sources: Filter::Any,
            objects: Filter::SameObject(ObjRef::Source),
            players: None,
            kind: DamageClass::Any,
        }
    );
}

/// CR 609.7c: "prevent all damage that would be dealt to this by creatures",
/// a source clause on a static prevention.
#[test]
fn all_damage_to_this_by_creatures_lowers() {
    let Some(got) = lowers("44e855a4") else {
        return;
    };
    assert_eq!(
        got,
        Repl::PreventDamage {
            sources: Filter::Type(CardType::Creature),
            objects: Filter::SameObject(ObjRef::Source),
            players: None,
            kind: DamageClass::Any,
        }
    );
}

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A damage replacement ability with the given pieces.
fn sample(kind: &str, change: &str, extra: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"Battlefield"{extra},
        "body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{change}}},
        "kind":"ModifyEvent"}},"result":4294967295}},"kind":"Effect"}}]}},
        "event":{{"Damage":{{"grouping":"SourceRecipient","kind":{kind:?},
        "recipients":{{"Objects":{{"kind":"Any"}}}},"source_kind":"Any",
        "sources":{{"kind":"Any"}},"subject":"Recipient"}}}}}}}}"#
    ))
}

/// Another kind, an unread member, another change, or a prevention the
/// compile does not build (here damage to any object) stays refused as today.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let others = [
        sample("Combat", r#"{"PreventDamage":"All"}"#, ""),
        sample("Noncombat", r#"{"PreventDamage":"All"}"#, ""),
        sample("Excess", r#"{"PreventDamage":"All"}"#, ""),
        sample("Combat", r#""Cancel""#, ""),
        sample(
            "Combat",
            r#"{"PreventDamage":{"AllBut":{"kind":"Constant","args":1}}}"#,
            "",
        ),
        sample("Combat", r#"{"PreventDamage":"All"}"#, r#","unread":1"#),
    ];
    for a in &others {
        assert_eq!(
            ability::ability(a).expect_err("refused"),
            "Ability::Replacement"
        );
    }
}

/// CR 615.1a, 510.2: "prevent all combat damage that would be dealt to this"
/// from any source stays the M1 shape: this lane's hook leaves it to
/// `lower::replace` (three census cards compile from it).
#[test]
fn combat_damage_to_this_stays_the_m1_shape() {
    for prefix in ["7c565975", "84ee74e9", "964e065f"] {
        if lowers(prefix).is_some_and(|got| {
            assert_eq!(got, Repl::PreventCombatDamageToSelf, "{prefix}");
            true
        }) {
            continue;
        }
        return;
    }
}
