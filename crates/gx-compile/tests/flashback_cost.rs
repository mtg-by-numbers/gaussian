//! Flashback costs with non-mana legs (CR 702.34a, 118.3, 601.2h): one
//! FLASHBACK record, optional mana in `pips`, and the leg in `alt`.

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::Subtypes;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::casting::flag;
use gx_prog::spell::leg;

fn row_with(parts: Vec<CostPart>, st: &Subtypes) -> Result<Rows, String> {
    let mut rows = Rows::default();
    let x = Casting::Flashback(FlashCost::Cost(Box::new(Cost { parts })));
    casting::row(&x, st, &mut rows).map(|()| rows)
}

fn row(parts: Vec<CostPart>) -> Result<Rows, String> {
    row_with(parts, &Subtypes::default())
}

fn mana() -> CostPart {
    CostPart::Mana(ManaCost {
        pips: [0, 0, 0, 1, 0, 0],
        generic: 2,
        ..Default::default()
    })
}

#[test]
fn a_flashback_with_life_is_one_record_with_a_life_leg() {
    let rows = row(vec![mana(), CostPart::PayLife(Value::Fixed(3))]).unwrap();
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, flag::FLASHBACK);
    assert!(r.flashback() && !r.alternative());
    assert_eq!(r.pips, [0, 0, 0, 1, 0, 0, 0, 2]);
    assert_eq!((r.alt.kind, r.alt.n), (leg::LIFE, 3));
}

#[test]
fn non_mana_flashback_legs_compile_to_flashback_records() {
    let st = Subtypes::default();
    st.id("Mountain").unwrap();
    let sac_mtn = row_with(
        vec![CostPart::Sacrifice {
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Subtype("Mountain".into()),
            },
            count: 1,
        }],
        &st,
    )
    .unwrap();
    let r = sac_mtn.records[0];
    assert_eq!(r.flags, flag::FLASHBACK);
    assert_eq!(r.pips, [0; 8]);
    assert_eq!((r.alt.kind, r.alt.n), (leg::SACRIFICE, 1));

    let sac_three = row(vec![CostPart::Sacrifice {
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        },
        count: 3,
    }])
    .unwrap();
    assert_eq!(
        (sac_three.records[0].alt.kind, sac_three.records[0].alt.n),
        (leg::SACRIFICE, 3)
    );

    let tap_w = row(vec![CostPart::TapUntapped {
        count: 1,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Colour(Colour::W),
                Filter::Controller(Relation::You),
            ]),
        },
    }])
    .unwrap();
    assert_eq!(
        (tap_w.records[0].alt.kind, tap_w.records[0].alt.n),
        (leg::TAP_UNTAPPED, 1)
    );
}

/// CR 702.34a: a cost with no part but mana is a record of its mana alone.
#[test]
fn a_flashback_of_mana_alone_is_one_record_without_a_leg() {
    let rows = row(vec![mana()]).unwrap();
    let [record] = rows.records[..] else {
        panic!("not one record: {:?}", rows.records);
    };
    assert!(record.flashback());
    assert_eq!((record.pips, record.alt.kind), ([0, 0, 0, 1, 0, 0, 0, 2], 0));
}

#[test]
fn invalid_flashback_costs_are_refused() {
    assert!(row(vec![mana(), CostPart::PayLife(Value::Fixed(0))]).is_err());
    assert!(
        row(vec![CostPart::TapUntapped {
            count: 5,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            },
        }])
        .is_err()
    );
}
