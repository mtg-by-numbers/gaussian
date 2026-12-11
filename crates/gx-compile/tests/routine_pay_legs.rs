//! A resolving payment ("you may [cost]. If you do, ...") takes the activation's
//! object legs (CR 118.3, 118.12, 602.2b): a permanent you control returned to
//! its owner's hand (CR 400.3) or exiled (CR 406.2), and untapped permanents
//! tapped (CR 602.2b). A cost never targets, a hybrid or Phyrexian symbol is
//! announced by an activation only, and "another" has no move leg: each of
//! those refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone,
};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn yours(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![filter, Filter::Controller(Relation::You)]),
    }
}

fn creature() -> Filter {
    Filter::Type(CardType::Creature)
}

fn payment(p: CostPart) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost { parts: vec![p] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    }
}

fn mv(set: ObjSet, to: Destination) -> CostPart {
    CostPart::Move { set, count: 1, to }
}

/// The entry's leg head: its kind with the count in the high half.
fn head(kind: u8, n: u16) -> u32 {
    u32::from(kind) | u32::from(n) << 16
}

fn must_payment(p: CostPart) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::PayMust(Box::new(Pay {
                cost: Cost { parts: vec![p] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    }
}

fn words(p: CostPart) -> Vec<u32> {
    routine::compile(&must_payment(p), &Subtypes::default())
        .expect("compiles")
        .words
}

fn refusal(p: CostPart) -> String {
    routine::compile(&payment(p), &Subtypes::default()).unwrap_err()
}

/// CR 118.3, 400.3: "return a creature you control to its owner's hand" is
/// one chosen `MOVE` leg of the entry.
#[test]
fn a_return_to_hand_is_a_move_leg() {
    let w = words(mv(yours(creature()), Destination::Hand));
    assert_eq!(w.first(), Some(&1), "one leg: {w:?}");
    assert_eq!(w.get(3), Some(&head(leg::MOVE, 1)), "{w:?}");
}

/// CR 118.3, 406.2: "exile a creature you control" is one `MOVE_EXILE` leg.
#[test]
fn an_exile_from_the_battlefield_is_a_move_exile_leg() {
    let w = words(mv(yours(creature()), Destination::Exile));
    assert_eq!(w.get(3), Some(&head(leg::MOVE_EXILE, 1)), "{w:?}");
}

/// CR 602.2b: "tap two untapped creatures you control" is one `TAP_UNTAPPED` leg.
#[test]
fn a_tap_of_untapped_permanents_is_a_tap_leg() {
    let w = words(CostPart::TapUntapped {
        count: 2,
        set: yours(Filter::AllOf(vec![
            creature(),
            Filter::Not(Box::new(Filter::Tapped)),
        ])),
    });
    assert_eq!(w.get(3), Some(&head(leg::TAP_UNTAPPED, 2)), "{w:?}");
}

/// CR 601.2c: a cost never targets; a lowered move of target 0 is a defect.
#[test]
fn a_cost_that_names_a_target_refuses() {
    for to in [Destination::Hand, Destination::Exile] {
        assert_eq!(
            refusal(mv(ObjSet::One(ObjRef::Target(0)), to)),
            "engine:cost names a target"
        );
    }
}

/// CR 107.4e: the announcement of a hybrid symbol is an activation's stage,
/// which a payment's frame does not run; it refuses by name.
#[test]
fn a_hybrid_symbol_in_a_payment_refuses() {
    let mut m = ManaCost::default();
    assert!(m.flex.push(FlexPip::Hybrid(Colour::W, Colour::U)));
    assert_eq!(
        refusal(CostPart::Mana(m)),
        "engine:flex pip in resolving payment"
    );
}

/// "Another" (CR 109.2) is a filter atom the payment reads against the source;
/// a move to the graveyard stays refused, by the set it moves.
#[test]
fn another_compiles_and_other_destinations_refuse() {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let w = words(mv(
        yours(Filter::AllOf(vec![creature(), other])),
        Destination::Hand,
    ));
    assert_eq!(w.get(3), Some(&head(leg::MOVE, 1)), "{w:?}");
    assert_eq!(
        refusal(mv(yours(creature()), Destination::Graveyard)),
        "engine:cost move destination"
    );
    assert_eq!(
        refusal(mv(ObjSet::One(ObjRef::Source), Destination::Graveyard)),
        "engine:cost move destination"
    );
}
