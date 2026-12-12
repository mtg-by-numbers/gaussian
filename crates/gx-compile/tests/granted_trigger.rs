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
fn own_plus_granted_past_eight_refuses() {
    let mut abilities = vec![attacks(); 8];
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
