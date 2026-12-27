//! The one record of a replacement an effect makes ([`Effect::MakeReplacement`]; CR 611.2,
//! 614.1, 615.1) as one body shield row: what the row keeps, its codes, its limits, and the
//! shapes refused by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::replace::{filter, flags, qual, routine};
use gx_ir::ability::{Ability, DamageClass};
use gx_ir::card::Card;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::shield::{MadeChange, MadeEvent, MadeReplacement, MadeTo, RiderThen};
use gx_ir::value::Value;
use gx_prog::op::disassemble;

fn all_damage() -> MadeReplacement {
    MadeReplacement {
        event: damage(Filter::Any, MadeTo::Described { objects: None, players: Some(PlayerSet::All) }),
        change: MadeChange::Prevent(None),
        until: Duration::EndOfTurn,
        once: false,
        amount: None,
    }
}

fn damage(sources: Filter, to: MadeTo) -> MadeEvent {
    MadeEvent::Damage { kind: DamageClass::Any, sources, to }
}

fn target() -> MadeTo {
    MadeTo::Named(Recipient::Objects(ObjSet::One(ObjRef::Target(0))))
}

fn compile(x: MadeReplacement) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::MakeReplacement(Box::new(x))],
            ..Default::default()
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn text(r: &Row) -> String {
    let mut s = String::new();
    disassemble(&r.ops, &mut s).expect("disassembles");
    s
}

/// CR 611.2c, 615.7: what an effect describes is one row that keeps nobody, so one amount
/// is shared by the player and the permanents.
#[test]
fn what_is_described_is_one_row_that_keeps_nobody() {
    let r = compile(MadeReplacement {
        event: damage(
            Filter::Type(CardType::Creature),
            MadeTo::Described {
                objects: Some(Filter::Type(CardType::Creature)),
                players: Some(PlayerSet::One(PlayerRef::You)),
            },
        ),
        amount: Some(Value::Fixed(3)),
        ..all_damage()
    })
    .expect("compiles");
    assert!(text(&r).contains("SHIELD #15, #3, #2048"), "{}", text(&r));
    let [d] = r.created.as_slice() else { panic!("one row: {:?}", r.created) };
    assert_eq!(d.affected & 0xFC00, filter::UNION_BASE, "{:#x}", d.affected);
    assert_eq!((d.flags, d.qualifier, d.routine), (flags::PREVENTION, qual::ANY, routine::code(routine::SHIELD, 0)));
    assert_eq!(r.created_filters.len(), 2);
}

/// CR 615.8: "the next time" is a bit of the op above the row's index.
#[test]
fn a_named_recipient_is_kept_and_its_first_use_may_end_the_row() {
    let x = MadeReplacement { event: damage(Filter::Type(CardType::Creature), target()), ..all_damage() };
    let r = compile(x.clone()).expect("compiles");
    assert!(text(&r).contains("SHIELD r0, #65535, #0"), "{}", text(&r));
    assert_eq!(r.created[0].affected, filter::SELF);
    let r = compile(MadeReplacement { once: true, ..x }).expect("compiles");
    assert!(text(&r).contains("SHIELD r0, #65535, #1024"), "{}", text(&r));
}

/// CR 615.5: life for the damage is the shield's own; counters are the rewrite that spends none.
#[test]
fn what_follows_the_prevention_picks_the_rewrite() {
    let with = |then| compile(MadeReplacement {
        event: damage(Filter::Any, target()),
        change: MadeChange::Prevent(Some(then)),
        ..all_damage()
    });
    assert_eq!(with(RiderThen::GainLife).expect("compiles").created[0].routine, routine::code(routine::SHIELD_GAIN, 0));
    assert_eq!(
        with(RiderThen::PutCounters).expect("compiles").created[0].routine,
        routine::code(routine::PREVENT, routine::ALL_PUT_COUNTERS)
    );
}

#[test]
fn what_one_row_cannot_keep_is_refused() {
    let counters = MadeReplacement {
        event: damage(Filter::Any, target()),
        change: MadeChange::Prevent(Some(RiderThen::PutCounters)),
        ..all_damage()
    };
    let two = MadeReplacement {
        event: damage(Filter::SameObject(ObjRef::Target(0)), target()),
        ..all_damage()
    };
    // CR 609.7b, 615.9: the property a source was chosen for would be checked again.
    let chosen = MadeReplacement {
        event: damage(Filter::SameObject(ObjRef::Manifested(0)), target()),
        ..all_damage()
    };
    for (x, why) in [
        (chosen, "engine:replacement chosen source"),
        (MadeReplacement { once: true, ..counters.clone() }, "engine:replacement rewrite counters for some of the damage"),
        (MadeReplacement { amount: Some(Value::Fixed(2)), ..counters }, "engine:replacement rewrite counters for some of the damage"),
        (two, "engine:replacement names two objects"),
        (MadeReplacement { until: Duration::Indefinite, ..all_damage() }, "engine:replacement duration"),
    ] {
        assert_eq!(compile(x).err().as_deref(), Some(why));
    }
}
