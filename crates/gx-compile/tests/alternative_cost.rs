//! The casting rows (`gx_compile::casting`): an alternative cost of mana and a
//! tap compiles to one record whose `pips` are the mana part and whose `alt`
//! leg is the tap part (CR 601.2b, 118.9); a second alternative cost on the
//! same face is refused.

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::Subtypes;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_prog::casting::flag;
use gx_prog::spell::leg;

fn tap_set() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn alternative(parts: Vec<CostPart>) -> Casting {
    Casting::AlternativeCost(Box::new(Cost { parts }))
}

fn row(x: &Casting) -> Result<Rows, String> {
    let mut rows = Rows::default();
    casting::row(x, &Subtypes::default(), &mut rows).map(|()| rows)
}

/// CR 601.2b, 118.9: `{W}` or tap four untapped creatures is one record.
#[test]
fn an_alternative_cost_is_one_record() {
    let x = alternative(vec![
        CostPart::Mana(ManaCost {
            pips: [1, 0, 0, 0, 0, 0],
            ..ManaCost::default()
        }),
        CostPart::TapUntapped {
            count: 4,
            set: tap_set(),
        },
    ]);
    let rows = row(&x).unwrap();
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert!(r.alternative());
    assert_eq!(r.flags, flag::ALTERNATIVE);
    assert_eq!(r.pips, [1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.alt.kind, leg::TAP_UNTAPPED);
    assert_eq!(r.alt.n, 4);
}

/// A mana-only alternative cost has no tap leg.
#[test]
fn a_mana_only_alternative_cost_has_no_leg() {
    let x = alternative(vec![CostPart::Mana(ManaCost {
        generic: 2,
        ..ManaCost::default()
    })]);
    let r = row(&x).unwrap().records[0];
    assert!(r.alternative());
    assert_eq!(r.pips, [0, 0, 0, 0, 0, 0, 0, 2]);
    assert_eq!(r.alt.kind, 0);
    assert_eq!(r.alt.n, 0);
}

/// A second alternative cost on one face is refused: one card offers one
/// (CR 118.9a).
#[test]
fn a_second_alternative_cost_is_refused() {
    let x = alternative(vec![CostPart::Mana(ManaCost {
        pips: [1, 0, 0, 0, 0, 0],
        ..ManaCost::default()
    })]);
    let mut rows = Rows::default();
    let st = Subtypes::default();
    casting::row(&x, &st, &mut rows).unwrap();
    assert_eq!(
        casting::row(&x, &st, &mut rows).err().as_deref(),
        Some("engine:alternative cost")
    );
}

/// CR 601.2b, 601.2g, 601.2h: the engine's alternative-cost tap guard tracks
/// sets of up to four tapped permanents, so a leg asking for more is refused
/// by name.
#[test]
fn an_alternative_cost_tapping_more_than_four_is_refused() {
    let x = alternative(vec![
        CostPart::Mana(ManaCost {
            pips: [1, 0, 0, 0, 0, 0],
            ..ManaCost::default()
        }),
        CostPart::TapUntapped {
            count: 5,
            set: tap_set(),
        },
    ]);
    assert_eq!(row(&x).err().as_deref(), Some("engine:alt tap over 4"));
}
