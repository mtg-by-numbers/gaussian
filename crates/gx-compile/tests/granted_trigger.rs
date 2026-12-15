//! A static "<objects> have '<triggered ability>'" compiles (CR 113.10,
//! 613.1f): a layer-6 `GrantTrigger` part whose value indexes the granted
//! trigger's row, appended after the card's printed triggers (CR 113.7,
//! 603.3a). A ninth trigger refuses by name (a granted activated ability
//! compiles: `granted_ability.rs`); a leaves-the-battlefield trigger compiles
//! (CR 603.10a: the engine proves the look-back in
//! `gx-core/tests/granted_leaves_trigger.rs`).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::{census::Schema, lower, ogram};
use gx_compile::statics::Op;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::spell::On;

fn gain() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn attacks() -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: gain(),
    }
}

fn grant(a: Ability) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        }),
        changes: vec![Change::GrantAbility(Box::new(a))],
        cond: None,
    })
}

fn card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities,
        ..Card::default()
    }
}

#[test]
fn a_static_grant_of_a_trigger_compiles_after_the_printed_ones() {
    let r = compile(&card(vec![grant(attacks())]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.own_triggers, 0);
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Attacks);
    assert_eq!(r.statics.len(), 1);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantTrigger(0));
    // Every per-trigger table lines up with the trigger list.
    assert_eq!(r.effects.triggers.len(), 1);
    assert_eq!(r.tokens.triggers.len(), 1);
}

#[test]
fn a_grant_after_a_printed_trigger_indexes_past_it() {
    let own = Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: gain(),
    };
    let r = compile(&card(vec![own, grant(attacks())]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.own_triggers, 1);
    assert_eq!(r.triggers.len(), 2);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantTrigger(1));
    assert_eq!(r.effects.triggers.len(), 2);
    assert_eq!(r.tokens.triggers.len(), 2);
}

#[test]
fn a_granted_leaves_trigger_compiles() {
    let a = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: gain(),
    };
    let r = compile(&card(vec![grant(a)]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Die);
}

#[test]
fn own_plus_granted_past_twelve_refuses() {
    let mut abilities = vec![attacks(); 12];
    abilities.push(grant(attacks()));
    let e = compile(&card(abilities), &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:granted triggers");
}

/// CR 113.10, 613.1f: real cards that grant persist, undying, evolve or
/// afterlife (a static or an until-end-of-turn effect) lower and compile.
/// The statics (the first three) carry a layer-6 `GrantTrigger` part.
#[test]
fn real_cards_granting_a_trigger_mechanic_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_trigger: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let oids = [
        ("12a43da3-57aa-4394-8cce-e53ec7e3538e", true),
        ("5d27c63e-d1ef-48af-b51d-01ebc6daeac9", true),
        ("313130ab-13db-4d0a-b3f3-b60e060b303c", true),
        ("3ceaeb1b-8b25-453d-ac09-e466cfdd9c77", false),
        ("05501e88-d4c3-4474-92a9-c02ab15b107b", false),
    ];
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some(&(_, statik)) = oids.iter().find(|(id, _)| f.oracle_id.starts_with(id)) else {
            return;
        };
        if f.layout != "normal" || !f.pool {
            return;
        }
        seen += 1;
        let lowered = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        let row = compile(&lowered.card, &Subtypes::default())
            .unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
        let grants = row
            .statics
            .iter()
            .flat_map(|s| &s.parts)
            .any(|p| matches!(p.op, Op::GrantTrigger(_)));
        assert_eq!(grants, statik, "{}", f.oracle_id);
    })
    .expect("faces decode");
    assert_eq!(seen, oids.len(), "every card is in the release");
}

/// CR 702.116a, 113.10, 613.1f: a static that grants myriad compiles the
/// myriad trigger row (its own attack row, the grantee its source), named by a
/// layer-6 `GrantTrigger`; a second grant of it shares that row.
#[test]
fn a_static_grant_of_myriad_compiles_its_trigger_row() {
    let myriad = || grant(Ability::Keyword(gx_ir::keyword::Keyword::Myriad));
    let r = compile(&card(vec![myriad()]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.own_triggers, 0);
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Attacks);
    assert!(r.triggers[0].ops.len() > 8, "the myriad routine, not an inert row");
    assert_eq!(r.statics[0].parts[0].op, Op::GrantTrigger(0));
    let r = compile(&card(vec![myriad(), myriad()]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.statics[1].parts[0].op, Op::GrantTrigger(0));
}

/// Real cards that grant myriad (a static, an equipment, a creature's
/// until-end-of-turn effect) lower and compile; the first three carry the
/// layer-6 `GrantTrigger` part.
#[test]
fn real_cards_granting_myriad_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_trigger: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let oids = [
        ("24e39d26-6a2b-461e-b194-bda575bcf898", true),
        ("8d035688-089f-4d5c-bcad-9140a6c1681b", true),
        ("9c329f3d-4d0a-4012-8aa6-92afdd120a52", true),
        ("3ceffadd-c32d-4508-b307-e03bf3c8e7b8", false),
        ("eee99fdc-b116-4f06-9f9f-7b7dda5743c1", false),
    ];
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some(&(_, statik)) = oids.iter().find(|(id, _)| f.oracle_id.starts_with(id)) else {
            return;
        };
        if f.layout != "normal" || !f.pool {
            return;
        }
        seen += 1;
        let lowered = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        let row = compile(&lowered.card, &Subtypes::default())
            .unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
        let grants = row
            .statics
            .iter()
            .flat_map(|s| &s.parts)
            .any(|p| matches!(p.op, Op::GrantTrigger(_)));
        assert_eq!(grants, statik, "{}", f.oracle_id);
    })
    .expect("faces decode");
    assert_eq!(seen, oids.len(), "every card is in the release");
}
