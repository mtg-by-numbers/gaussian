//! The M1P-8a lane's lowering (`gx_front::lower::lanes::m1p_dmgrepl`; CR 614.1a,
//! 615.1a, 616.1): the static damage doublers of Oracle ids 321b5cc6 and
//! 7c340a39 lower to `Repl::DamageMultiply`, the prevention statics of 3a2bb47d
//! ("to and by this"), 291c7abf (noncombat damage to other creatures you
//! control), 91af5e35 (all damage to this) and 44e855a4 (all damage to this
//! by creatures) to `Repl::PreventDamage`. The shapes are the release's own; every
//! other shape keeps today's refusal.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::census::Schema;
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram;
use gx_ir::enter::{Changed, Entering};
use gx_ir::ability::{Ability, CounterRider, DamageClass, RedirectTo, Repl};
use gx_ir::shield::{DamageEdit, DamageHow};

/// All combat damage to this is prevented (CR 615.1, 510.2).
fn no_combat_damage() -> Repl {
    Repl::PreventDamage {
        sources: Filter::Any,
        objects: Filter::SameObject(ObjRef::Source),
        players: None,
        kind: DamageClass::Combat,
    }
}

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

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("damage_replacements: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// Runs `each` over the faces whose Oracle id starts with `prefix`; false with
/// no release.
fn visit(prefix: &str, mut each: impl FnMut(&Schema, &ogram::FaceRec)) -> bool {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("damage_replacements.rs")) else {
        return false;
    };
    let mut seen = 0;
    for f in faces.iter().filter(|f| f.oracle_id.starts_with(prefix)) {
        seen += 1;
        each(&schema, f);
    }
    assert!(seen > 0, "{prefix} is in the release and in this file");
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
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                ]),
                Filter::Zone(Zone::Battlefield),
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

/// CR 615.1, 615.5, 122.1: a prevention of all the damage and a change of the
/// damaged object's +1/+1 counters is one replacement, whichever way the
/// release names the object the counters go on.
#[test]
fn prevention_with_a_counter_change_lowers_to_one_replacement() {
    let this = Filter::SameObject(ObjRef::Source);
    let creature_you = vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ];
    let others = [creature_you.clone(), vec![Filter::Not(Box::new(this.clone()))]].concat();
    let cases = [
        ("1755b3d4", this.clone(), DamageClass::Any, CounterRider::RemoveOne),
        ("2e83e8c8", this, DamageClass::Noncombat, CounterRider::PutPerPrevented),
        ("70787d8b", Filter::AllOf(others), DamageClass::Any, CounterRider::PutPerPrevented),
        (
            "75ec25b3",
            Filter::SameObject(ObjRef::AttachedToSource),
            DamageClass::Any,
            CounterRider::PutThatMany,
        ),
    ];
    for (prefix, objects, kind, rider) in cases {
        let want = Repl::PreventDamageCounters {
            objects,
            kind,
            rider,
        };
        // The card may hold other replacements (how it enters); one is this.
        visit(prefix, |_, f| {
            let got: Vec<_> = replacements(&f.card)
                .iter()
                .filter_map(|r| ability::ability(r).ok())
                .collect();
            assert!(
                got.contains(&Ability::Replacement(want.clone())),
                "{prefix}: {got:?}"
            );
        });
    }
}

/// CR 614.1a, 615.1, 614.12: the combat-only multiplier, the halved prevention
/// and "creatures enter tapped" lower to the shapes the compile reads.
#[test]
fn damage_edits_and_entering_tapped_lower_over_any_filter() {
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    let edit = |how, kind, sources| {
        let e = DamageEdit {
            sources,
            objects: Some(Filter::Any),
            players: Some(PlayerSet::All),
            kind,
            how,
        };
        Ability::Replacement(Repl::DamageEdit(Box::new(e)))
    };
    let cases = [
        ("0afcc646", edit(DamageHow::Times(2), DamageClass::Combat, host)),
        (
            "f6828a87",
            Ability::Replacement(Changed::plain(Filter::Type(CardType::Creature), Entering::Tapped)),
        ),
    ];
    for (prefix, want) in cases {
        visit(prefix, |_, f| {
            let got: Vec<_> = replacements(&f.card)
                .iter()
                .filter_map(|r| ability::ability(r).ok())
                .collect();
            assert!(got.contains(&want), "{prefix}: {got:?}");
        });
    }
    visit("66f9f325", |_, f| {
        let got: Vec<_> = replacements(&f.card)
            .iter()
            .filter_map(|r| ability::ability(r).ok())
            .collect();
        let half = |a: &Ability| {
            matches!(a, Ability::Replacement(Repl::DamageEdit(e)) if e.how == DamageHow::PreventHalfUp)
        };
        assert!(got.iter().any(half), "{got:?}");
    });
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

/// Another kind, an unread member or another change stays refused as today.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let others = [
        sample("Excess", r#"{"PreventDamage":"All"}"#, ""),
        sample("Combat", r#""Cancel""#, ""),
        sample(
            "Combat",
            r#"{"PreventDamage":{"AllBut":{"kind":"Constant","args":0}}}"#,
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
/// from any source is one prevention, as any other set of damage is.
#[test]
fn combat_damage_to_this_is_a_prevention_like_any_other() {
    for prefix in ["7c565975", "84ee74e9", "964e065f"] {
        if lowers(prefix).is_some_and(|got| {
            assert_eq!(got, no_combat_damage(), "{prefix}");
            true
        }) {
            continue;
        }
        return;
    }
}

/// CR 615.1a, 609.7c: static damage prevention to you, to/by the attached
/// permanent, and to this from an artifact/colour/opponent source lower to
/// `Repl::PreventDamage`.
#[test]
fn static_prevent_damage_shapes_lower() {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::filter::{Colour, PlayerRef, PlayerSet};

    let repl = |kind: &str, src_kind: &str, sources: &str, recipients: &str| {
        let v = json(&format!(
            r#"{{"kind":"Replacement","args":{{"active":"Battlefield","body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{{"PreventDamage":"All"}}}},"kind":"ModifyEvent"}},"result":4294967295}},"kind":"Effect"}}]}},"event":{{"Damage":{{"grouping":"SourceRecipient","kind":{kind:?},"recipients":{recipients},"source_kind":{src_kind:?},"sources":{sources},"subject":"Recipient"}}}}}}}}"#
        ));
        ability::ability(&v)
    };
    let any = r#"{"kind":"Any"}"#;
    let you = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let host_f = r#"{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}"#;
    let self_f = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
    let artifact = r#"{"kind":"CardType","args":"Artifact"}"#;
    let red = r#"{"kind":"Color","args":"Red"}"#;
    let host_ir = Filter::SameObject(ObjRef::AttachedToSource);

    // Prevent all damage to you.
    assert_eq!(
        repl("Any", "Any", any, you),
        Ok(Ability::Replacement(Repl::PreventDamage {
            sources: Filter::Any,
            objects: Filter::Not(Box::new(Filter::Any)),
            players: Some(PlayerSet::One(PlayerRef::You)),
            kind: DamageClass::Any,
        }))
    );
    // Prevent all (or combat) damage dealt by attached permanent.
    for (k, dc) in [("Any", DamageClass::Any), ("Combat", DamageClass::Combat)] {
        assert_eq!(
            repl(k, "Permanent", host_f, r#""Any""#),
            Ok(Ability::Replacement(Repl::PreventDamage {
                sources: host_ir.clone(),
                objects: Filter::Any,
                players: Some(PlayerSet::All),
                kind: dc,
            }))
        );
    }
    // Prevent all damage dealt to attached permanent.
    assert_eq!(
        repl("Any", "Any", any, &format!(r#"{{"Objects":{host_f}}}"#)),
        Ok(Ability::Replacement(Repl::PreventDamage {
            sources: Filter::Any,
            objects: host_ir,
            players: None,
            kind: DamageClass::Any,
        }))
    );
    // Prevent all damage dealt to this by artifact or red sources.
    assert_eq!(
        repl(
            "Any",
            "Any",
            artifact,
            &format!(r#"{{"Objects":{self_f}}}"#)
        ),
        Ok(Ability::Replacement(Repl::PreventDamage {
            sources: Filter::Type(CardType::Artifact),
            objects: Filter::SameObject(ObjRef::Source),
            players: None,
            kind: DamageClass::Any,
        }))
    );
    assert_eq!(
        repl("Any", "Any", red, &format!(r#"{{"Objects":{self_f}}}"#)),
        Ok(Ability::Replacement(Repl::PreventDamage {
            sources: Filter::Colour(Colour::R),
            objects: Filter::SameObject(ObjRef::Source),
            players: None,
            kind: DamageClass::Any,
        }))
    );
}

/// CR 614.1, 615.1a, 510.2: "prevent all combat damage that would be dealt to
/// and dealt by creatures you control" (`ReplacementEvent::Either`, Oracle id
/// 854ef7c2) lowers as two replacement registrations sharing one body.
#[test]
fn the_to_and_by_creatures_you_control_prevention_lowers() {
    let creature_you = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    visit("854ef7c2", |schema, f| {
        let l = lower::judge(schema, f).unwrap_or_else(|e| panic!("854ef7c2: {e:?}"));
        let repls: Vec<&Repl> = l
            .card
            .abilities
            .iter()
            .filter_map(|a| match a {
                Ability::Replacement(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(
            repls,
            vec![
                &Repl::PreventDamage {
                    sources: Filter::Any,
                    objects: creature_you.clone(),
                    players: None,
                    kind: DamageClass::Combat,
                },
                &Repl::PreventDamage {
                    sources: Filter::AllOf(vec![creature_you.clone(), Filter::Zone(Zone::Battlefield)]),
                    objects: Filter::Any,
                    players: Some(PlayerSet::All),
                    kind: DamageClass::Combat,
                },
            ]
        );
    });
}

/// CR 614.1a, 614.6: "if a red instant or sorcery spell you control or a red
/// planeswalker you control would deal damage to a permanent or player, it
/// deals that much damage plus 2 instead" (`ReplacementEvent::Either`, Oracle
/// id 5cbb70e7) lowers as two replacement registrations sharing one body.
#[test]
fn the_either_red_spell_or_planeswalker_plus_two_lowers() {
    use gx_front::ir::filter::Colour;
    visit("5cbb70e7", |schema, f| {
        let l = lower::judge(schema, f).unwrap_or_else(|e| panic!("5cbb70e7: {e:?}"));
        let repls: Vec<&Repl> = l
            .card
            .abilities
            .iter()
            .filter_map(|a| match a {
                Ability::Replacement(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(
            repls,
            vec![
                &Repl::DamagePlus {
                    sources: Filter::AllOf(vec![Filter::AllOf(vec![
                        Filter::Colour(Colour::R),
                        Filter::AnyOf(vec![
                            Filter::Type(CardType::Instant),
                            Filter::Type(CardType::Sorcery),
                        ]),
                        Filter::Controller(Relation::You),
                    ]), Filter::Zone(Zone::Stack)]),
                    objects: Filter::Any,
                    players: PlayerSet::All,
                    kind: DamageClass::Any,
                    amount: 2,
                },
                &Repl::DamagePlus {
                    sources: Filter::AllOf(vec![Filter::AllOf(vec![
                        Filter::Type(CardType::Planeswalker),
                        Filter::Colour(Colour::R),
                        Filter::Controller(Relation::You),
                    ]), Filter::Zone(Zone::Battlefield)]),
                    objects: Filter::Any,
                    players: PlayerSet::All,
                    kind: DamageClass::Any,
                    amount: 2,
                },
            ]
        );
    });
}

/// CR 614.1a, 609.7: "another source you control deals 1 more damage to an
/// opponent or their permanent" lowers over any source filter, "another" kept
/// (Oracle id 44c2fefb).
#[test]
fn another_source_you_control_plus_one_lowers_with_another() {
    let Some(r) = lowers("44c2fefb") else { return };
    let Repl::DamagePlus {
        sources,
        objects,
        players,
        kind,
        amount,
    } = r
    else {
        panic!("a damage plus: {r:?}")
    };
    assert_eq!((kind, amount), (DamageClass::Any, 1));
    assert_eq!(
        sources,
        Filter::AllOf(vec![
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ])
    );
    assert_eq!(objects, Filter::Controller(Relation::Opponent));
    assert_eq!(players, PlayerSet::Opponents(PlayerRef::You));
}

/// CR 615.1, 609.7c: damage to this by creatures with a keyword (Oracle id df344469).
#[test]
fn prevention_from_creatures_with_a_keyword_lowers() {
    let Some(r) = lowers("df344469") else { return };
    let Repl::PreventDamage {
        sources,
        objects,
        players,
        kind,
    } = r
    else {
        panic!("a prevention: {r:?}")
    };
    assert_eq!(kind, DamageClass::Any);
    assert_eq!(objects, Filter::SameObject(ObjRef::Source));
    assert_eq!(players, None);
    let Filter::AllOf(parts) = sources else {
        panic!("a creature filter")
    };
    assert!(parts.contains(&Filter::Type(CardType::Creature)), "{parts:?}");
}

/// CR 614.9: "damage that would be dealt to you is dealt to this creature
/// instead" lowers to a redirect of the whole amount onto the source.
#[test]
fn the_redirect_to_this_lowers() {
    let Some(got) = lowers("3a105959") else {
        return;
    };
    assert_eq!(
        got,
        Repl::RedirectDamage {
            sources: Filter::Any,
            objects: Filter::Not(Box::new(Filter::Any)),
            players: Some(PlayerSet::One(PlayerRef::You)),
            kind: DamageClass::Any,
            to: RedirectTo::Source,
        }
    );
}

/// CR 615.5, 122.1: "while it has a +1/+1 counter on it, prevent that damage
/// and remove a counter (that many counters)" lowers to the counter rider over
/// this permanent with a counter test, whole through the `Conditional`.
#[test]
fn prevention_while_it_has_a_counter_lowers_with_the_test_on_its_recipients() {
    let want = |rider| {
        Ability::Replacement(Repl::PreventDamageCounters {
            objects: Filter::AllOf(vec![
                Filter::SameObject(ObjRef::Source),
                Filter::Counters {
                    kind: gx_ir::effect::Counter::PlusOne,
                    cmp: gx_ir::value::Cmp::Gt,
                    value: gx_ir::value::Value::Fixed(0),
                },
            ]),
            kind: DamageClass::Any,
            rider,
        })
    };
    for (prefix, rider) in [
        ("cb0eb84d", CounterRider::RemoveOne),
        ("787055e6", CounterRider::RemoveThatMany),
    ] {
        visit(prefix, |schema, f| {
            let got = lower::judge(schema, f)
                .unwrap_or_else(|e| panic!("{prefix}: {e:?}"))
                .card
                .abilities;
            assert!(got.contains(&want(rider)), "{prefix}: {got:?}");
        });
    }
}
