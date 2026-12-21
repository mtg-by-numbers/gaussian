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

/// The battlefield set of creatures that also match `f`.
fn creatures(f: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), f]),
    }
}

/// CR 601.2f: a filter that reads a fact the count does not fill refuses by the
/// fact's name, plain or negated: it would read a default and charge wrongly.
#[test]
fn a_fact_the_count_does_not_fill_refuses_by_name() {
    use gx_ir::filter::ObjRef;
    use gx_ir::filter::Prop;
    use gx_ir::value::{Cmp, Value};
    let counters = Filter::Counters {
        kind: 1,
        cmp: Cmp::Ge,
        value: Value::Fixed(1),
    };
    for (f, fact) in [
        (counters, "counters"),
        (Filter::Modified, "attachment state"),
        (Filter::Equipped, "attachment state"),
        (Filter::Enchanted, "attachment state"),
        (Filter::AttachedTo(ObjRef::Source), "an attachment"),
        (Filter::AttachedTo(ObjRef::Target(0)), "an attachment"),
        (
            Filter::SameObject(ObjRef::AttachedToSource),
            "an attachment",
        ),
        (
            Filter::AttackingPlayer(Relation::You),
            "the attacked player",
        ),
        (
            Filter::AttackingPlayer(Relation::Opponent),
            "the attacked player",
        ),
        (Filter::AttackedControllerThisCombat, "the attacked player"),
        (Filter::Unblocked, "unblocked attackers"),
        (Filter::ChosenType, "a chosen value"),
        (Filter::ChosenColour, "a chosen value"),
        (
            Filter::DealtDamageToControllerBySource,
            "damage by the source",
        ),
        (
            Filter::Controller(Relation::DefendingPlayerOfSource),
            "a named player",
        ),
        (Filter::Controller(Relation::EventSubject), "a named player"),
        (
            Filter::Controller(Relation::OpponentSeat(0)),
            "a named player",
        ),
        (Filter::SameObject(ObjRef::SourceCard), "another fact"),
    ] {
        let want = Err(format!("engine:count reduction of {fact}"));
        assert_eq!(row_of(creatures(f.clone())), want, "{f:?}");
        let not = Filter::Not(Box::new(f));
        assert_eq!(row_of(creatures(not.clone())), want, "{not:?}");
    }
    // A number that is not a constant has no value as costs are determined.
    let x = Filter::Compare(Prop::Power, Cmp::Ge, Value::X);
    assert!(row_of(creatures(x)).is_err());
}

/// The facts the count fills: the object's signature, numbers, subtypes,
/// commander mark and this-turn history.
#[test]
fn a_fact_the_count_fills_compiles() {
    use gx_ir::filter::Prop;
    use gx_ir::value::{Cmp, Value};
    for f in [
        Filter::Attacking,
        Filter::Blocking,
        Filter::Tapped,
        Filter::Token,
        Filter::Commander,
        Filter::Transformed,
        Filter::Subtype("Goblin".to_owned()),
        Filter::Owner(Relation::Opponent),
        Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        Filter::EnteredThisTurn,
        Filter::WasDealtDamageThisTurn,
        Filter::AttackedThisTurn,
        Filter::DealtDamageThisTurn,
    ] {
        let r = row_of(creatures(f.clone())).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        assert!(r.filtered(), "{f:?}");
    }
}

/// CR 601.2f, 118.7a, 700.8: a reduction by the caster's party size is one
/// `PARTY` record of {1} a member; any other value refuses by name.
#[test]
fn a_party_reduction_compiles_to_a_party_record() {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value;
    let row = |v: Value| {
        let mut rows = Rows::default();
        casting::row(&Casting::ReduceByValue(v), &Subtypes::default(), &mut rows)
            .map(|()| rows.records[0])
    };
    let r = row(Value::Expr(Box::new(Expr::PartySize(PlayerRef::You)))).expect("compiles");
    assert_eq!(r.flags, flag::REDUCE | flag::VALUE);
    assert!(r.party() && r.devotion() == 0 && !r.counted());
    assert_eq!(r.pips[GENERIC], 1);
    assert_eq!(
        row(Value::Fixed(2)),
        Err("engine:value reduction".to_owned())
    );
    assert_eq!(
        row(Value::Expr(Box::new(Expr::PartySize(PlayerRef::Target(0))))),
        Err("engine:value reduction".to_owned())
    );
}

/// CR 601.2f, 118.7a, 700.5: a reduction by the caster's devotion to one
/// colour is one `VALUE` record of {1} a symbol whose `subtype` holds the
/// colour; it is no party record, and devotion to no colour, or to two or
/// more (#6681), refuses by name.
#[test]
fn a_devotion_reduction_compiles_to_a_value_record_with_its_colours() {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value;
    let row = |v: Value| {
        let mut rows = Rows::default();
        casting::row(&Casting::ReduceByValue(v), &Subtypes::default(), &mut rows)
            .map(|()| rows.records[0])
    };
    for mask in [0b00001u8, 0b00100, 0b10000] {
        let r = row(Value::Expr(Box::new(Expr::Devotion(mask)))).expect("compiles");
        assert_eq!(r.flags, flag::REDUCE | flag::VALUE, "{mask:#b}");
        assert_eq!((r.devotion(), r.subtype), (mask, u16::from(mask)));
        assert!(r.by_value() && !r.party() && !r.counted() && !r.filtered());
        assert_eq!((r.pips[GENERIC], r.per_types), (1, 0));
    }
    for mask in [0u8, 0b10010, 0b11111] {
        assert_eq!(
            row(Value::Expr(Box::new(Expr::Devotion(mask)))),
            Err("engine:value reduction".to_owned()),
            "{mask:#b}"
        );
    }
    // The wrong compile counts every colour.
    let wrong = gx_compile::toggle::with(Some("devotion-reduction-any-colour"), || {
        row(Value::Expr(Box::new(Expr::Devotion(0b00100))))
    });
    assert_eq!(wrong.expect("compiles").devotion(), 0b11111);
}
