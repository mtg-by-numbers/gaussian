//! Affinity for a card type compiles to one `PER_TYPE` reduction record whose
//! `per_types` bit agrees with `gx_compile::layout::types` (CR 702.41a, 702.41b).

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::{Subtypes, type_bit};
use gx_compile::layout::types;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;
use gx_prog::casting::flag;
use gx_prog::spell::GENERIC;

#[test]
fn affinity_compiles_to_a_per_type_reduction_record() {
    let mut rows = Rows::default();
    casting::row(
        &Casting::Affinity(CardType::Artifact),
        &Subtypes::default(),
        &mut rows,
    )
    .expect("affinity compiles");
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, flag::REDUCE | flag::PER_TYPE);
    assert!(r.reduces());
    assert!(r.per_type());
    let mut want_pips = [0u8; 8];
    want_pips[GENERIC] = 1;
    assert_eq!(r.pips, want_pips);
    assert_eq!(1u16 << type_bit(CardType::Artifact), types::ARTIFACT);
    assert_eq!(r.per_types, types::ARTIFACT);
}

#[test]
fn two_affinity_abilities_compile_to_two_records() {
    let mut rows = Rows::default();
    let st = Subtypes::default();
    casting::row(&Casting::Affinity(CardType::Artifact), &st, &mut rows).unwrap();
    casting::row(&Casting::Affinity(CardType::Creature), &st, &mut rows).unwrap();
    assert_eq!(rows.records.len(), 2);
    assert_eq!(rows.records[0].per_types, types::ARTIFACT);
    assert_eq!(rows.records[1].per_types, types::CREATURE);
}

#[test]
fn affinity_subtype_compiles_with_zero_types_and_subtype_id() {
    let mut rows = Rows::default();
    let st = Subtypes::default();
    let island = st.id("Island").unwrap();
    casting::row(
        &Casting::AffinitySubtype("Island".to_owned()),
        &st,
        &mut rows,
    )
    .expect("subtype affinity compiles");
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, flag::REDUCE | flag::PER_TYPE);
    assert_eq!(r.per_types, 0);
    assert_eq!(r.subtype, island);
    let mut want_pips = [0u8; 8];
    want_pips[GENERIC] = 1;
    assert_eq!(r.pips, want_pips);
}

#[test]
fn per_counter_cost_mod_compiles_with_counter_id() {
    use gx_compile::costred::{self, Rows as CostRows};
    use gx_ir::costred::{CostMod, Scale, Who};
    use gx_ir::effect::Counter;
    use gx_ir::filter::Filter;

    let st = Subtypes::default();
    let mut rows = CostRows::default();
    costred::row(
        &CostMod {
            who: Who::You,
            spells: Filter::Subtype("Angel".to_owned()),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::PerSourceCounter(Counter::PlusOne),
            coloured_only: false,
            cond: None,
        },
        &st,
        &mut rows,
    )
    .expect("per-counter cost mod compiles");
    assert_eq!(rows.mods.len(), 1);
    let m = rows.mods[0];
    assert_eq!(m.per_counter, gx_compile::routine::counter::PLUS_ONE);
    assert_eq!(m.pips[GENERIC], 1);
}

/// A coloured-only reduction compiles to a row with its flag and its colours; the mark
/// on an increase, or on generic mana, is refused (CR 601.2f, 118.7).
#[test]
fn coloured_only_cost_mod_compiles_with_its_flag_and_refuses_an_increase() {
    use gx_compile::costred::{self, Rows as CostRows};
    use gx_ir::costred::{CostMod, Scale, Who};
    use gx_ir::effect::Mana;
    use gx_ir::filter::Filter;
    use gx_prog::costmod::flag;

    let st = Subtypes::default();
    let mk = |pips, increase| CostMod {
        who: Who::You,
        spells: Filter::Subtype("Angel".to_owned()),
        pips,
        increase,
        scale: Scale::Fixed,
        coloured_only: true,
        cond: None,
    };
    let mut rows = CostRows::default();
    costred::row(&mk(vec![(Some(Mana::W), 1), (Some(Mana::U), 1)], false), &st, &mut rows)
        .expect("a coloured-only reduction compiles");
    let m = rows.mods[0];
    assert_eq!(m.flags, flag::YOU | flag::COLOURED_ONLY);
    assert_eq!((m.pips[0], m.pips[1], m.pips[GENERIC]), (1, 1, 0));
    let mut rows = CostRows::default();
    let e = costred::row(&mk(vec![(Some(Mana::W), 1)], true), &st, &mut rows);
    assert_eq!(e.unwrap_err(), "engine:cost modifier coloured only");
    let e = costred::row(&mk(vec![(None, 1)], false), &st, &mut rows);
    assert_eq!(e.unwrap_err(), "engine:cost modifier coloured only");
}

/// A static reduction counted by permanents compiles to a row that holds the counted
/// filter and the `PER_FILTER` flag; an increase, or a set that is not the battlefield,
/// is refused (CR 601.2f, 118.7a).
#[test]
fn per_counted_cost_mod_compiles_with_its_filter() {
    use gx_compile::costred::{self, Rows as CostRows};
    use gx_ir::costred::{CostMod, Scale, Who};
    use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
    use gx_prog::costmod::flag;

    let st = Subtypes::default();
    let set = |zone| {
        Box::new(ObjSet::Zone {
            zone,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        })
    };
    let mk = |zone, increase| CostMod {
        who: Who::You,
        spells: Filter::Any,
        pips: vec![(None, 1)],
        increase,
        scale: Scale::PerCounted(set(zone)),
        coloured_only: false,
        cond: None,
    };
    let mut rows = CostRows::default();
    costred::row(&mk(Zone::Battlefield, false), &st, &mut rows).expect("compiles");
    let m = rows.mods[0];
    assert_eq!(m.flags, flag::YOU | flag::PER_FILTER);
    assert_eq!((m.per_type, m.per_counter), (0, 0));
    assert!(!m.counted.is_any());
    assert!(m.filter.is_any());
    let mut rows = CostRows::default();
    let e = costred::row(&mk(Zone::Battlefield, true), &st, &mut rows);
    assert_eq!(e.unwrap_err(), "engine:cost modifier count increase");
    let e = costred::row(&mk(Zone::Graveyard, false), &st, &mut rows);
    assert_eq!(e.unwrap_err(), "engine:count reduction");
}
