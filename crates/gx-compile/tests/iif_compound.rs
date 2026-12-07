//! A compound intervening "if" on a trigger row (CR 603.4): `Any` or `All`
//! of two conditions the row tests one at a time is the row's `ANY_OF` or
//! `ALL_OF` kind with the two members beside it; `Not` of a kick is the kick
//! test negated. Wider compounds, and compounds inside a compound, refuse by
//! name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::cond;

/// The row of "when this enters, if `k`, you gain 1 life".
fn row(k: C) -> Result<layout::TriggerRow, String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(k),
            Effect::GainLife(
                gx_ir::filter::PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            ),
        ],
        ..Default::default()
    };
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::SameObject(ObjRef::Source),
    };
    layout::trigger_row(&ev, &body, &Subtypes::default())
}

fn mine(t: CardType) -> C {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(t),
            Filter::Controller(gx_ir::filter::Relation::You),
        ]),
    };
    C::Compare(Value::Count(Box::new(set)), Cmp::Ge, Value::Fixed(1))
}

fn source_is(t: CardType) -> C {
    C::Is(ObjRef::Source, Filter::Type(t))
}

/// CR 603.4: "if you control an artifact and an enchantment" is two row
/// tests that both must hold.
#[test]
fn all_of_two_counts_is_an_all_of_row() {
    let r = row(C::All(vec![
        mine(CardType::Artifact),
        mine(CardType::Enchantment),
    ]))
    .unwrap();
    assert_eq!(r.cond.kind, cond::ALL_OF);
    assert_eq!(r.members[0].kind, cond::COUNT);
    assert_eq!(r.members[1].kind, cond::COUNT);
    assert_ne!(r.members[0].filter, r.members[1].filter);
}

/// CR 603.4: "if you control an artifact or an enchantment".
#[test]
fn any_of_two_counts_is_an_any_of_row() {
    let r = row(C::Any(vec![
        mine(CardType::Artifact),
        mine(CardType::Enchantment),
    ]))
    .unwrap();
    assert_eq!(r.cond.kind, cond::ANY_OF);
    assert_eq!(r.members[1].kind, cond::COUNT);
}

/// A source test and a count are different row kinds, so no one filter folds
/// them: the pair carries both.
#[test]
fn a_source_test_and_a_count_make_a_pair() {
    let r = row(C::All(vec![
        source_is(CardType::Creature),
        mine(CardType::Artifact),
    ]))
    .unwrap();
    assert_eq!(r.members[0].kind, cond::SOURCE);
    assert_eq!(r.members[1].kind, cond::COUNT);
}

/// CR 702.33d, 603.4: "if it wasn't kicked" is the kick test negated.
#[test]
fn not_kicked_is_the_kick_test_negated() {
    let r = row(C::Not(Box::new(C::Kicked))).unwrap();
    assert_eq!(r.cond.kind, cond::KICKED);
    assert_ne!(r.cond.cmp, 0);
    let plain = row(C::Kicked).unwrap();
    assert_eq!(plain.cond.cmp, 0);
}

/// The slice caps a compound at two members and refuses wider ones by name.
#[test]
fn a_third_member_refuses_by_name() {
    let three = vec![
        mine(CardType::Artifact),
        mine(CardType::Enchantment),
        mine(CardType::Creature),
    ];
    assert_eq!(
        row(C::Any(three.clone())).unwrap_err(),
        "engine:intervening if Any of more than two"
    );
    assert_eq!(
        row(C::All(three)).unwrap_err(),
        "engine:intervening if All of more than two"
    );
}

/// A compound inside a compound, and `Not` of a compound, refuse by name.
#[test]
fn nested_compounds_refuse_by_name() {
    let inner = C::Any(vec![mine(CardType::Artifact), mine(CardType::Enchantment)]);
    let nested = C::All(vec![inner.clone(), mine(CardType::Creature)]);
    assert_eq!(
        row(nested).unwrap_err(),
        "engine:intervening if All of a compound"
    );
    assert_eq!(
        row(C::Not(Box::new(inner))).unwrap_err(),
        "engine:intervening if Not of a compound"
    );
}
