//! The M1P-7 lane's lowering (`gx_front::lower::replace_made`; CR 614.1a,
//! 614.6, 615.1a): a resolving spell's "if that creature would die this turn,
//! exile it instead" lowers to `Effect::DieExileThisTurn` and its "prevent all
//! combat damage that would be dealt to it this turn" to
//! `Effect::PreventToObject`, both over the spell's first target. The shapes
//! are the release's own for Oracle ids 3f404fe4, 57fe941c, d14f313c and
//! 6336401f; every other shape keeps today's refusal.

gx_alloc::install!();

use std::sync::OnceLock;

use gx_front::census::Schema;
use gx_front::fields;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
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

/// The pinned release and every face of it, read once per test process.
struct Pool {
    rel: ogram::Release,
    faces: Vec<ogram::FaceRec>,
}

/// The shared pool, or `None` with no release.
fn pool() -> Option<&'static Pool> {
    static POOL: OnceLock<Option<Pool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let dir = ogram::default_dir()?;
        let rel = ogram::Release::open(&dir).expect("the pinned release checks");
        let mut faces = Vec::new();
        rel.faces(|f, _| faces.push(f.clone())).expect("faces read");
        Some(Pool { rel, faces })
    })
    .as_ref()
}

/// Runs `each` over the faces whose Oracle id starts with one of `prefixes`;
/// false with no release. One pass over the shared faces for all prefixes.
fn visit_many(prefixes: &[&str], mut each: impl FnMut(&str, &Schema, &ogram::FaceRec)) -> bool {
    let Some(pool) = pool() else {
        println!("created_replacements: SKIP: {}", ogram::ABSENT);
        return false;
    };
    let schema = Schema::new(&pool.rel.schema).expect("schema types");
    let mut seen = vec![0usize; prefixes.len()];
    for f in &pool.faces {
        for (i, prefix) in prefixes.iter().enumerate() {
            if f.oracle_id.starts_with(prefix) {
                seen[i] += 1;
                each(prefix, &schema, f);
            }
        }
    }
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
        // Filtered object prevention with non-Any sources stays refused.
        json(&format!(
            r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
            "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any",
            "recipients":{{"Objects":{{"args":"Creature","kind":"CardType"}}}},"source_kind":"Permanent",
            "sources":{{"args":"Creature","kind":"CardType"}},"subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
            body(PREVENT)
        )),
        // ObjectsAndPlayers prevention with non-Any sources stays refused.
        json(&format!(
            r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
            "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any",
            "recipients":{{"ObjectsAndPlayers":{{"objects":{{"args":"Creature","kind":"CardType"}},
            "players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}}}},
            "source_kind":"Permanent","sources":{{"args":"Creature","kind":"CardType"}},
            "subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
            body(PREVENT)
        )),
        // Players prevention with Spell source_kind stays refused.
        json(&format!(
            r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
            "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any",
            "recipients":{{"Players":{{"kind":"All"}}}},"source_kind":"Spell",
            "sources":{{"args":"Creature","kind":"CardType"}},"subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
            body(PREVENT)
        )),
    ];
    for op in &others {
        // Not this lane's: the one record reads it (`replace_made`), or nothing does.
        match ability::effect(op) {
            Ok(e) => assert!(matches!(e, Effect::MakeReplacement(_)), "{e:?}"),
            Err(err) => assert!(err.contains("CreateReplacement"), "{err}"),
        }
    }
}

/// CR 614.1a, 614.6: filtered turn-duration die-exile shields lower to
/// `Effect::DieExileMatching` with all JSON fields credited.
#[test]
fn filtered_die_exile_lowers_unit_and_release() {
    let op = json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
        "event":{{"ZoneChange":{{"from":"Battlefield","objects":{{"args":"Creature","kind":"CardType"}},
        "to":"Graveyard"}}}},"limit":"UntilExpired"}}}}"#,
        body(EXILE)
    ));
    let (res, ledger) = fields::armed(&op, || ability::effect(&op));
    assert_eq!(
        res.expect("filtered die-exile lowers"),
        Effect::DieExileMatching {
            objects: Filter::Type(CardType::Creature),
        }
    );
    assert!(ledger.unread(&op).is_empty(), "{:?}", ledger.unread(&op));

    let opp_creatures = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ]);
    visit_many(&["5beb8d6e", "c7ecaa1a", "cc2d016a"], |id, schema, f| {
        let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
        let want = if id == "5beb8d6e" {
            Effect::DieExileMatching {
                objects: opp_creatures.clone(),
            }
        } else {
            Effect::DieExileMatching {
                objects: Filter::Type(CardType::Creature),
            }
        };
        let has = l.card.abilities.iter().any(|a| match a {
            Ability::Spell(b) => b.effects.contains(&want),
            _ => false,
        });
        assert!(has, "{id}: expected {want:?} in {:?}", l.card.abilities);
    });
}

/// CR 510.2, 615.1, 615.1a, 615.3: filtered `Objects` and `InSet(Targets)`
/// damage-prevention shields lower to `Effect::PreventToObject`.
#[test]
fn filtered_object_prevention_lowers_unit_and_release() {
    let bf = |filter| ObjSet::Zone { zone: Zone::Battlefield, players: None, filter };
    let creatures_you = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let pto = |set, combat_only| Effect::PreventToObject(Box::new(PreventToObject { set, combat_only }));
    let op = json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
        "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Combat",
        "recipients":{{"Objects":{{"args":[{{"args":"Creature","kind":"CardType"}},
        {{"args":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"kind":"ControlledBy"}}],
        "kind":"AllOf"}}}},"source_kind":"Any","sources":{{"kind":"Any"}},
        "subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
        body(PREVENT)
    ));
    let (res, ledger) = fields::armed(&op, || ability::effect(&op));
    assert_eq!(res.expect("filtered object prevention lowers"), pto(bf(creatures_you.clone()), true));
    assert!(ledger.unread(&op).is_empty(), "{:?}", ledger.unread(&op));

    visit_many(
        &["50555471", "59f8f2c4", "6cf8191c", "924bf3bb", "3701ed34", "ee988017", "c2032f88"],
        |id, schema, f| {
            let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
            let effects: Vec<&Effect> = l
                .card
                .abilities
                .iter()
                .flat_map(|a| match a {
                    Ability::Spell(b) | Ability::Activated { body: b, .. } | Ability::Triggered { body: b, .. } => {
                        b.effects.as_slice()
                    }
                    _ => &[],
                })
                .collect();
            let want = match id {
                "50555471" | "59f8f2c4" => pto(bf(Filter::Type(CardType::Creature)), false),
                "6cf8191c" => pto(bf(creatures_you.clone()), true),
                "924bf3bb" => pto(bf(creatures_you.clone()), false),
                "3701ed34" => pto(
                    bf(Filter::AllOf(vec![Filter::Subtype("Dog".into()), Filter::Controller(Relation::You)])),
                    true,
                ),
                "ee988017" => pto(
                    bf(Filter::AllOf(vec![Filter::Type(CardType::Artifact), Filter::Type(CardType::Creature)])),
                    false,
                ),
                "c2032f88" => {
                    assert_eq!(
                        effects,
                        vec![
                            &pto(ObjSet::One(ObjRef::Target(0)), false),
                            &pto(ObjSet::One(ObjRef::Target(1)), false),
                        ],
                        "{id}"
                    );
                    return;
                }
                _ => unreachable!(),
            };
            assert!(effects.contains(&&want), "{id}: expected {want:?} in {effects:?}");
        },
    );
}

/// CR 510.2, 615.1, 615.1a, 615.3: `Players` and `ObjectsAndPlayers`
/// damage-prevention shields lower to `Effect::PreventToPlayers` (and
/// `Effect::PreventToObject` for the permanent half).
#[test]
fn players_and_objects_and_players_prevention_lowers_unit_and_release() {
    let ptp = |players, sources, combat_only| Effect::PreventToPlayers { players, sources, combat_only };
    let pto = |set, combat_only| Effect::PreventToObject(Box::new(PreventToObject { set, combat_only }));
    let bf = |filter| ObjSet::Zone { zone: Zone::Battlefield, players: None, filter };
    let you = PlayerSet::One(PlayerRef::You);
    let creatures_you = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);

    let op = json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
        "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any",
        "recipients":{{"Players":{{"kind":"All"}}}},"source_kind":"Permanent",
        "sources":{{"args":"Creature","kind":"CardType"}},"subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
        body(PREVENT)
    ));
    let (res, ledger) = fields::armed(&op, || ability::effect(&op));
    assert_eq!(res.expect("player prevention lowers"), ptp(PlayerSet::All, Filter::Type(CardType::Creature), false));
    assert!(ledger.unread(&op).is_empty(), "{:?}", ledger.unread(&op));

    // A word with no code of its own names permanents too (CR 109.2).
    let op = json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":"EndOfTurn",
        "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any",
        "recipients":{{"Players":{{"kind":"All"}}}},"source_kind":"Permanent",
        "sources":{{"args":"Enchantment","kind":"CardType"}},"subject":"Recipient"}}}},"limit":"UntilExpired"}}}}"#,
        body(PREVENT)
    ));
    let enchantments = Filter::AllOf(vec![Filter::Type(CardType::Enchantment), Filter::Zone(Zone::Battlefield)]);
    assert_eq!(ability::effect(&op), Ok(ptp(PlayerSet::All, enchantments, false)));

    for (kind, combat_only) in [("Any", false), ("Combat", true)] {
        let oap_spell = json(&format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{{"args":{{"operation":{{"kind":"CreateReplacement","args":{{"body":{},
            "duration":"EndOfTurn","event":{{"Damage":{{"grouping":"SourceRecipient","kind":{kind:?},
            "recipients":{{"ObjectsAndPlayers":{{"objects":{{"args":{{"args":{{"kind":"AbilityController"}},
            "kind":"One"}},"kind":"ControlledBy"}},"players":{{"args":{{"kind":"AbilityController"}},
            "kind":"One"}}}}}},"source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Recipient"}}}},
            "limit":"UntilExpired"}}}},"result":4294967294}},"kind":"Effect"}}]}}}}}}"#,
            body(PREVENT)
        ));
        let (res, ledger) = fields::armed(&oap_spell, || ability::ability(&oap_spell));
        let Ability::Spell(b) = res.expect("ObjectsAndPlayers spell lowers") else {
            panic!("expected spell");
        };
        assert_eq!(
            b.effects,
            vec![ptp(you, Filter::Any, combat_only), pto(bf(Filter::Controller(Relation::You)), combat_only)]
        );
        assert!(ledger.unread(&oap_spell).is_empty(), "{:?}", ledger.unread(&oap_spell));
    }

    visit_many(
        &["1dd64972", "56ea8f6b", "6ac8ac31", "a189e20f", "dfa459a1", "f4cd32f0"],
        |id, schema, f| {
            let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
            let Some(Ability::Spell(b)) = l.card.abilities.first() else {
                panic!("{id}: expected spell in {:?}", l.card.abilities);
            };
            match id {
                "1dd64972" | "56ea8f6b" => assert_eq!(b.effects, vec![ptp(PlayerSet::All, Filter::Any, true)], "{id}"),
                "6ac8ac31" => assert_eq!(b.effects, vec![ptp(PlayerSet::All, Filter::Type(CardType::Creature), false)], "{id}"),
                "a189e20f" => assert!(b.effects.contains(&ptp(you, Filter::Any, false)), "{id}: {:?}", b.effects),
                "dfa459a1" => assert_eq!(
                    b.effects,
                    vec![ptp(you, Filter::Any, false), pto(bf(creatures_you.clone()), false)],
                    "{id}"
                ),
                "f4cd32f0" => assert_eq!(
                    b.effects,
                    vec![ptp(you, Filter::Any, false), pto(bf(Filter::Controller(Relation::You)), false)],
                    "{id}"
                ),
                _ => unreachable!(),
            }
        },
    );
}

/// CR 611.2c, 615.1, 615.5, 615.7: a made prevention no older lane reads is the one record.
#[test]
fn other_made_preventions_are_one_record() {
    use gx_front::ir::shield::{MadeChange, MadeEvent, MadeReplacement, MadeTo, RiderThen};
    let made = |f: &ogram::FaceRec| -> MadeReplacement {
        let ops = replacements(&f.card);
        let [op] = ops.as_slice() else { panic!("one replacement") };
        match ability::effect(op) {
            Ok(Effect::MakeReplacement(x)) => *x,
            other => panic!("{other:?}"),
        }
    };
    visit("35ba0e70", |_, f| {
        let x = made(f);
        let MadeEvent::Damage { sources, to, .. } = &x.event;
        assert_ne!(*sources, Filter::Any);
        assert!(
            matches!(to, MadeTo::Described { objects: Some(_), players: Some(PlayerSet::One(PlayerRef::You)) }),
            "{to:?}"
        );
        assert_eq!((x.change, x.once, x.amount), (MadeChange::Prevent(None), false, None));
    });
    visit("7509b934", |_, f| {
        let x = made(f);
        assert!(matches!(x.event, MadeEvent::Damage { to: MadeTo::Named(_), .. }));
        assert_eq!(x.change, MadeChange::Prevent(Some(RiderThen::GainLife)));
        assert!(x.amount.is_some());
    });
    visit("f250fb94", |_, f| {
        assert_eq!(made(f).change, MadeChange::Prevent(Some(RiderThen::PutCounters)));
    });
}

/// CR 615.5: what follows a prevention is kept as a text, about one target of the effect or about the source of the
/// damage; the question whether any damage was prevented is none of it.
#[test]
fn the_text_behind_a_prevention_is_about_one_target_or_the_source() {
    use gx_front::ir::shield::{MadeChange, ShieldTextOf};
    for (id, about) in [
        ("fe4a9464", ShieldTextOf::Target(0)),
        ("4b3d1cfb", ShieldTextOf::Target(0)),
        ("01f29158", ShieldTextOf::DamageSource),
    ] {
        visit(id, |_, f| {
            let ops = replacements(&f.card);
            let [op] = ops.as_slice() else { panic!("one replacement") };
            let Ok(Effect::MakeReplacement(x)) = ability::effect(op) else { panic!("{id}") };
            assert_eq!(x.change, MadeChange::Prevent(None));
            let then = x.then.expect("a text");
            assert_eq!((then.about, then.text.effects.len()), (about, 1), "{id}");
        });
    }
}

/// CR 615.5: "put that many counters on it" counts all the damage dealt at one time. Of one kind of damage, or
/// of the next so much, it is a text that follows the prevention.
#[test]
fn counters_for_some_of_the_damage_are_a_text() {
    use gx_front::ir::shield::{MadeChange, RiderThen, ShieldTextOf};
    let op = |damage: &str, limit: &str| {
        json(&format!(
            r#"{{"kind":"CreateReplacement","args":{{"body":{{"instructions":[
            {{"kind":"Effect","args":{{"operation":{PREVENT},"result":1}}}},
            {{"kind":"Effect","args":{{"operation":{{"kind":"PutCounters","args":{{"placements":[
            {{"amount":{{"kind":"Performed","args":1}},"kind":{{"PowerToughness":[1,1]}},
            "recipients":{{"kind":"Objects","args":{{"kind":"One","args":{{"kind":"Target",
            "args":{{"index":0,"slot":0}}}}}}}}}}]}}}},"result":4294967295}}}}]}},
            "duration":"EndOfTurn","event":{{"Damage":{{"grouping":"Recipient",
            "kind":{damage:?},"recipients":{{"Objects":{TARGET}}},"source_kind":"Any",
            "sources":{{"kind":"Any"}},"subject":"Recipient"}}}},"limit":{limit}}}}}"#
        ))
    };
    let read = |damage: &str, limit: &str| match ability::effect(&op(damage, limit)) {
        Ok(Effect::MakeReplacement(x)) => (x.change, x.then.map(|t| t.about)),
        other => panic!("{other:?}"),
    };
    let all = r#""UntilExpired""#;
    let next = r#"{"TotalDamage":{"kind":"Constant","args":3}}"#;
    let whole = (MadeChange::Prevent(Some(RiderThen::PutCounters)), None);
    let text = (MadeChange::Prevent(None), Some(ShieldTextOf::Target(0)));
    assert_eq!(read("Any", all), whole);
    assert_eq!(read("Combat", all), text);
    assert_eq!(read("Any", next), text);
}

/// CR 611.2, 614.1a: an effect worded as a permanent's own replacement is read as one; a player it
/// names is kept beside it, and "the next time" is one draw only.
#[test]
fn a_printed_replacement_is_read_for_a_turn() {
    use gx_front::ir::ability::{DrawnInstead, Repl};
    use gx_front::ir::shield::BodyAct;
    let op = |event: &str, who: &str, then: &str, limit: &str| {
        ability::effect(&json(&format!(
            r#"{{"kind":"CreateReplacement","args":{{"body":{{"instructions":[
            {{"kind":"Effect","args":{{"operation":{{"kind":"ModifyEvent","args":{{"change":"Cancel"}}}},
            "result":4294967295}}}}{then}]}},"duration":"EndOfTurn","event":{{"Player":{{"event":{event:?},
            "players":{{"kind":"One","args":{who}}}}}}},"limit":{limit:?}}}}}"#
        )))
    };
    let you = r#"{"kind":"AbilityController"}"#;
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let draw = format!(
        r#",{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{
        "amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{you}}}}}}},"result":4294967294}}}}"#
    );
    let Ok(Effect::MakePrinted(x)) = op("Draw", target, &draw, "UntilExpired") else {
        panic!("a target's draws")
    };
    assert_eq!((x.on, x.once), (Some(PlayerRef::Target(0)), false));
    let Repl::DrawInstead { instead: DrawnInstead::Step(step), .. } = &x.repl else {
        panic!("{:?}", x.repl)
    };
    assert_eq!(step.act, BodyAct::Draw);
    let Ok(Effect::MakePrinted(x)) = op("Draw", you, "", "NextOccurrence") else {
        panic!("the next draw")
    };
    assert_eq!((x.on, x.once), (None, true));
    assert!(op("GainLife", you, "", "UntilExpired").is_ok());
    assert!(op("GainLife", you, "", "NextOccurrence").is_err());
}

/// CR 609.7a, 615.5, 614.1a: what is done to the damage of one chosen source, and the text that follows it: after a
/// prevention, or beside damage that stays ("deals that much damage to you and").
#[test]
fn the_next_damage_of_a_chosen_source_has_a_text() {
    use gx_front::ir::shield::{DamageHow, MadeChange, MadeReplacement};
    let made = |id: &str, each: fn(&MadeReplacement)| {
        visit(id, |schema, f| {
            let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
            let effects = l.card.abilities.iter().flat_map(|a| match a {
                Ability::Spell(b) | Ability::Activated { body: b, .. } => b.effects.as_slice(),
                _ => &[],
            });
            let mut n = 0;
            for e in effects {
                let Effect::MakeReplacement(x) = e else { continue };
                assert!(x.chosen.is_some() && !x.whole, "{id}");
                each(x);
                n += 1;
            }
            assert_ne!(n, 0, "{id}");
        });
    };
    for id in ["dc5dffc8", "429368e6", "9e9ec33b"] {
        made(id, |x| {
            assert_eq!(x.change, MadeChange::Prevent(None));
            assert!(x.once && x.then.is_some());
        });
    }
    made("22647b1a", |x| {
        assert_eq!(x.change, MadeChange::Edit(DamageHow::Times(1)));
        assert!(x.once && x.then.is_some());
    });
    made("397f53f7", |x| {
        assert_eq!(x.change, MadeChange::Edit(DamageHow::PreventHalfDown));
        assert!(x.once && x.then.is_none());
    });
    // Each time, for the whole turn.
    made("af669df1", |x| assert!(!x.once && x.then.is_some()));
}
