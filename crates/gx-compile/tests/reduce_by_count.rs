//! A spell's own reduction counted by `CountObjects` compiles to one `PER_TYPE`
//! reduction record with `ANY_CONTROLLER` (the battlefield) or `FROM_YARD` (the
//! caster's graveyard); other sets refuse (CR 601.2f, 118.7a).

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_ir::casting::Casting;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_prog::casting::flag;
use gx_prog::spell::GENERIC;

fn row_of(set: ObjSet) -> Result<gx_prog::casting::Casting, String> {
    let mut rows = Rows::default();
    casting::row(
        &Casting::ReduceByCount(Box::new(set)),
        &Subtypes::default(),
        &mut rows,
    )?;
    assert_eq!(rows.records.len(), 1);
    Ok(rows.records[0])
}

#[test]
fn every_controllers_creatures_compile_to_an_any_controller_record() {
    let r = row_of(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    })
    .expect("compiles");
    assert_eq!(
        r.flags,
        flag::REDUCE | flag::PER_TYPE | flag::ANY_CONTROLLER
    );
    assert!(r.counted() && r.any_controller() && !r.from_yard());
    assert_eq!(r.per_types, types::CREATURE);
    assert_eq!(r.pips[GENERIC], 1);
}

#[test]
fn instants_and_sorceries_in_your_graveyard_compile_to_a_yard_record() {
    let r = row_of(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Card,
            Filter::AnyOf(vec![
                Filter::Type(CardType::Instant),
                Filter::Type(CardType::Sorcery),
            ]),
        ]),
    })
    .expect("compiles");
    assert_eq!(r.flags, flag::REDUCE | flag::PER_TYPE | flag::FROM_YARD);
    assert!(r.from_yard() && !r.any_controller());
    assert_eq!(
        r.per_types,
        (1 << CardType::Instant as u32) | (1 << CardType::Sorcery as u32)
    );
}

#[test]
fn another_zone_or_player_set_refuses() {
    let yard_all = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::All),
        filter: Filter::Type(CardType::Instant),
    };
    assert_eq!(row_of(yard_all), Err("engine:count reduction".to_owned()));
    // Another player's graveyard stays refused though its filter is compound.
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::All),
        filter: Filter::Tapped,
    };
    assert_eq!(row_of(yard), Err("engine:count reduction".to_owned()));
}

/// CR 601.2f: a count the type mask cannot hold keeps its filter on the record
/// (`Casting::filtered`: `PER_TYPE | ANY_CONTROLLER`, no type, no subtype).
#[test]
fn opponents_creatures_compile_to_a_filtered_record() {
    let r = row_of(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ]),
    })
    .expect("compiles");
    assert_eq!(
        r.flags,
        flag::REDUCE | flag::PER_TYPE | flag::ANY_CONTROLLER
    );
    assert!(r.filtered());
    assert_eq!((r.per_types, r.subtype), (0, 0));
    assert_eq!(r.pips[GENERIC], 1);
}

/// "Artifact creatures" is both types at once, so it is a filter and not a
/// two-type mask (which would count every artifact and every creature).
#[test]
fn artifact_creatures_are_a_filter_not_a_type_mask() {
    let r = row_of(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Type(CardType::Creature),
        ]),
    })
    .expect("compiles");
    assert!(r.filtered());
    assert_eq!(r.per_types, 0);
}

/// Attacking creatures: the filter carries the clause.
#[test]
fn attacking_creatures_compile_to_a_filtered_record() {
    let r = row_of(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Attacking]),
    })
    .expect("compiles");
    assert!(r.filtered());
}
