//! A sacrifice of "the object this is attached to" as a cost leg (CR 701.21a,
//! 602.2b, 118.3, 301.5, 303.4), in an activated ability and in a resolving
//! payment; a sacrifice of a target or of the event group stays refused by
//! name (a payment's frame does not carry either). Hand-built IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::routine;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::filter::atom;
use gx_prog::spell::{Leg, leg};

fn draw_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn sacrifice(set: ObjSet, count: u8) -> CostPart {
    CostPart::Sacrifice { set, count }
}

fn activated(part: CostPart) -> Result<Vec<Leg>, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Activated {
            cost: Cost { parts: vec![part] },
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: false,
                cond: None,
                ..Limits::default()
            },
            body: draw_one(),
        }],
        ..Card::default()
    };
    compile(&card, &Subtypes::default()).map(|row| row.abilities[0].legs.clone())
}

fn paid(part: CostPart) -> Result<Vec<u32>, String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost { parts: vec![part] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: draw_one().effects,
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default()).map(|c| c.words)
}

fn host() -> ObjSet {
    ObjSet::One(ObjRef::AttachedToSource)
}

/// CR 701.21a, 301.5, 303.4: the activation's one `SACRIFICE` leg tests the
/// attached atom, so only the object the source is attached to pays.
#[test]
fn the_attached_object_is_an_activation_leg() {
    let legs = activated(sacrifice(host(), 1)).expect("compiles");
    assert_eq!(legs.len(), 1, "{legs:?}");
    assert_eq!(legs[0].kind, leg::SACRIFICE);
    assert_eq!(legs[0].n, 1);
    assert!(legs[0].filter.reads_attached(), "{:?}", legs[0].filter);
    assert!(
        legs[0].filter.atoms[..usize::from(legs[0].filter.atoms_n)]
            .iter()
            .any(|a| a.kind == atom::ATTACHED),
    );
}

/// CR 701.21a: the same leg in a payment's cost entry.
#[test]
fn the_attached_object_is_a_payment_leg() {
    let want = activated(sacrifice(host(), 1)).expect("activation")[0];
    let w = paid(sacrifice(host(), 1)).expect("compiles");
    assert_eq!(w.first(), Some(&1), "{w:?}");
    assert_eq!(
        w.get(3),
        Some(&(u32::from(want.kind) | u32::from(want.n) << 16)),
        "{w:?}"
    );
    let mut enc = [0u32; 64];
    let n = want.filter.encode(&mut enc);
    assert_eq!(w.get(4..4 + n), Some(&enc[..n]), "{w:?}");
}

/// Only one object is attached: a count other than one is refused by name.
#[test]
fn two_of_the_attached_object_stay_refused() {
    let e = "engine:cost sacrifice".to_owned();
    assert_eq!(activated(sacrifice(host(), 2)), Err(e.clone()));
    assert_eq!(paid(sacrifice(host(), 2)), Err(e));
}

/// A payment's frame carries neither the ability's targets nor its event
/// group, so a sacrifice of either is refused by name (Left on #2752).
#[test]
fn a_target_or_the_event_group_stays_refused_by_name() {
    for (set, why) in [
        (
            ObjSet::One(ObjRef::Target(0)),
            "engine:cost sacrifice target",
        ),
        (ObjSet::EventGroup, "engine:cost sacrifice event group"),
    ] {
        assert_eq!(paid(sacrifice(set.clone(), 1)), Err(why.to_owned()));
        assert_eq!(activated(sacrifice(set, 1)), Err(why.to_owned()));
    }
}
