//! CR 601.2f, 118.7: a spell's own reduction under a condition that counts
//! permanents on the battlefield ("this spell costs {1} less to cast if you
//! control a Wizard") compiles to one counted `PER_TYPE` record with
//! `AT_LEAST`; another rule, condition or count is refused by name. The
//! release card `fe1556cc` (FDN) lowers to `Casting::If` and compiles so.
//! Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::Cost;
use gx_ir::effect::Body;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::flag;
use gx_prog::spell::GENERIC;

fn count(filter: Filter) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }))
}

fn yours(f: Filter) -> Filter {
    Filter::AllOf(vec![
        Filter::AllOf(vec![Filter::Permanent, f]),
        Filter::Controller(Relation::You),
    ])
}

fn at_least(v: Value, n: i32) -> Cond {
    Cond::Compare(v, Cmp::Ge, Value::Fixed(n))
}

fn compiled(cond: Cond, rule: Casting) -> Result<layout::Row, String> {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::If(Box::new(cond), Box::new(rule)))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn one_less() -> Casting {
    Casting::ReduceSelf(vec![(None, 1)])
}

#[test]
fn you_control_a_card_type_is_one_at_least_record() {
    let cond = at_least(count(yours(Filter::Type(CardType::Artifact))), 2);
    let row = compiled(cond, one_less()).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert_eq!(rec.flags, flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST);
    assert_eq!(
        (rec.per_types, rec.subtype, rec.at_least),
        (types::ARTIFACT, 0, 2)
    );
    assert_eq!(rec.pips[GENERIC], 1);
}

#[test]
fn every_controllers_permanents_count_with_any_controller() {
    let f = Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]);
    let row = compiled(at_least(count(f), 13), one_less()).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(
        rec.flags,
        flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST | flag::ANY_CONTROLLER
    );
    assert_eq!((rec.per_types, rec.at_least), (types::CREATURE, 13));
}

#[test]
fn a_subtype_counts_by_its_id() {
    let cond = at_least(count(yours(Filter::Subtype("Wizard".into()))), 1);
    let row = compiled(cond, one_less()).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(rec.per_types, 0);
    assert_ne!(rec.subtype, 0);
    assert_eq!(rec.at_least, 1);
}

#[test]
fn other_shapes_are_refused_by_name() {
    let wizard = || at_least(count(yours(Filter::Subtype("Wizard".into()))), 1);
    let alt = Casting::AlternativeCost(Box::new(Cost::default()));
    assert_eq!(
        compiled(wizard(), alt).err().as_deref(),
        Some("engine:conditional cast cost rule")
    );
    let not = Cond::Not(Box::new(wizard()));
    assert_eq!(
        compiled(not, one_less()).err().as_deref(),
        Some("engine:conditional cast cost condition")
    );
    let zero = at_least(count(yours(Filter::Subtype("Wizard".into()))), 0);
    assert_eq!(
        compiled(zero, one_less()).err().as_deref(),
        Some("engine:conditional cast cost condition")
    );
    let yard = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Type(CardType::Instant),
    }));
    assert_eq!(
        compiled(at_least(yard, 1), one_less()).err().as_deref(),
        Some("engine:conditional cast cost count")
    );
    let two = yours(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Subtype("Wizard".into()),
    ]));
    assert_eq!(
        compiled(at_least(count(two), 1), one_less())
            .err()
            .as_deref(),
        Some("engine:conditional cast cost count")
    );
}

/// The release card `fe1556cc` (FDN): "costs {1} less to cast if you control
/// a Wizard" lowers to `Casting::If` and compiles to an `AT_LEAST` record.
#[test]
fn the_release_wizard_reduction_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("fe1556cc"))
        .expect("the card lowers");
    assert!(
        l.card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::If(..)))),
        "no conditional casting ability"
    );
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.at_least())
        .expect("an AT_LEAST record");
    assert_eq!((rec.at_least, rec.pips[GENERIC]), (1, 1));
    assert!(rec.subtype != 0 && !rec.any_controller());
}
