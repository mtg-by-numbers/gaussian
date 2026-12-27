//! A `*/N` card's counted power (CR 208.2a, 604.3, 613.4a): a
//! characteristic-defining `CdaChange::SetPowerCount` over its own source
//! compiles to the layer-7a part `Op::SetPowerCount`, whose `arg` is packed as
//! a counted size's; over any other subject, or as a resolved effect, it
//! refuses `engine:cda count`. Hand-built IR only.

gx_alloc::install!();

use gx_compile::cda;
use gx_compile::count;
use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::statics::{Op, Scope};
use gx_ir::arith::{Expr, History};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::spell::tally;

/// "The number of instant and sorcery cards in your graveyard".
fn yard_spells() -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Sorcery),
        ]),
    }))
}

fn power_cda(cda: bool) -> Cda {
    Cda {
        change: CdaChange::SetPowerCount(yard_spells()),
        cda,
    }
}

fn self_scope() -> Scope {
    Scope {
        self_only: true,
        ..Scope::default()
    }
}

#[test]
fn a_counted_power_compiles_to_the_power_only_part() {
    let st = Subtypes::default();
    let row = cda::part(&power_cda(true), &self_scope(), &st).expect("the counted power compiles");
    assert_eq!(
        row.op,
        Op::SetPowerCount(
            u64::from(types::INSTANT | types::SORCERY) | cda::COUNT_YARD | cda::REL_YOU
        ),
        "CR 208.2a: power alone, the same count a counted size packs"
    );
}

#[test]
fn a_counted_power_over_other_objects_or_resolved_refuses() {
    let st = Subtypes::default();
    let err = cda::part(&power_cda(true), &Scope::default(), &st).expect_err("not its own");
    assert_eq!(err, "engine:cda count");
    let row = cda::part(&power_cda(false), &self_scope(), &st).expect("layer-7b counted power");
    assert!(matches!(row.op, Op::SetBasePtCount(_, 1)));
    assert_eq!(
        cda::effect_op(&power_cda(false), &st).expect_err("no resolved counted power"),
        "engine:cda count"
    );
}

fn tally_cda(change: fn(Value) -> CdaChange, who: PlayerSet, h: History) -> Result<Op, String> {
    let n = Value::Expr(Box::new(Expr::TurnHistory(who, h)));
    let x = Cda {
        change: change(n),
        cda: true,
    };
    cda::part(&x, &self_scope(), &Subtypes::default()).map(|r| r.op)
}

/// CR 604.3a, 500.4: a counted size over the controller's own tally the turn
/// always keeps packs `COUNT_TURN_TALLY` under the commander-casts word, as a
/// static pump's does; a gated tally, another seat's and every seat's refuse.
#[test]
fn a_counted_size_over_the_own_tally_packs_the_tally_word() {
    let you = || PlayerSet::One(PlayerRef::You);
    let arg = |id: u16| {
        count::COUNT_CMDR_MV | count::COUNT_CMDR_CASTS | count::COUNT_TURN_TALLY | u64::from(id)
    };
    assert_eq!(
        tally_cda(CdaChange::SetPowerCount, you(), History::Draws),
        Ok(Op::SetPowerCount(arg(tally::DRAWS)))
    );
    assert_eq!(
        tally_cda(CdaChange::SetBasePtCount, you(), History::CreatureEntered),
        Ok(Op::SetPtCount(arg(tally::CREATURE_ENTERED)))
    );
    for who in [PlayerSet::All, PlayerSet::One(PlayerRef::Target(0))] {
        assert!(tally_cda(CdaChange::SetPowerCount, who, History::Draws).is_err());
    }
    assert!(tally_cda(CdaChange::SetPowerCount, you(), History::Attacked).is_err());
}

/// CR 201.2, 202.3, 305.6, 604.3a, 700.5: CDA count packing for distinct land
/// types (with scale), distinct names, devotion/chroma mana symbols, and
/// greatest mana value (single zone and battlefield + graveyard).
#[test]
fn distinct_mana_symbols_and_max_mv_cdas_pack() {
    use gx_ir::arith::DistinctProp;
    use gx_ir::filter::{Prop, Relation};
    use gx_prog::count::{
        AGG_MANA_SYMBOLS_BIT, AGG_MAX_MV, COUNT_DISTINCT_SHIFT, DISTINCT_LAND_TYPES,
        DISTINCT_NAMES, EXT_DISTINCT_TYPES, pack_scale,
    };
    let st = Subtypes::default();
    let lands = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]),
    };
    let gy = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };

    // 2 * distinct basic land types (*/*)
    let twice_domain = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Expr(Box::new(Expr::Distinct(
            lands.clone(),
            DistinctProp::BasicLandTypes,
        ))),
    )));
    let r = cda::part(
        &Cda {
            change: CdaChange::SetBasePtCount(twice_domain),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("domain*2 compiles");
    assert_eq!(r.ext, EXT_DISTINCT_TYPES | pack_scale(2, 2));
    assert!(matches!(r.op, Op::SetPtCount(a) if (a >> COUNT_DISTINCT_SHIFT) & 0x3F == DISTINCT_LAND_TYPES));

    // distinct names (*/*)
    let names = Value::Expr(Box::new(Expr::Distinct(lands.clone(), DistinctProp::Names)));
    let r = cda::part(
        &Cda {
            change: CdaChange::SetBasePtCount(names),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("names compiles");
    assert_eq!(r.ext, EXT_DISTINCT_TYPES);
    assert!(matches!(r.op, Op::SetPtCount(a) if (a >> COUNT_DISTINCT_SHIFT) & 0x3F == DISTINCT_NAMES));

    // devotion to green (*/3) and graveyard black chroma (*/*)
    let r = cda::part(
        &Cda {
            change: CdaChange::SetPowerCount(Value::Expr(Box::new(Expr::Devotion(1 << 4)))),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("devotion compiles");
    assert_eq!(r.ext, EXT_DISTINCT_TYPES);
    assert!(matches!(r.op, Op::SetPowerCount(a) if (a >> COUNT_DISTINCT_SHIFT) & 0x3F == (AGG_MANA_SYMBOLS_BIT | (1 << 4))));

    let r = cda::part(
        &Cda {
            change: CdaChange::SetBasePtCount(Value::Expr(Box::new(Expr::ManaSymbols(
                1 << 2,
                gy.clone(),
            )))),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("chroma compiles");
    assert_eq!(r.ext, EXT_DISTINCT_TYPES);
    assert!(matches!(
        r.op,
        Op::SetPtCount(a) if a & count::COUNT_YARD != 0
            && (a >> COUNT_DISTINCT_SHIFT) & 0x3F == (AGG_MANA_SYMBOLS_BIT | (1 << 2))
    ));

    // greatest MV across battlefield + graveyard (*/5)
    let bf_nonc = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Not(Box::new(Filter::Type(CardType::Creature))),
            Filter::Controller(Relation::You),
        ]),
    };
    let gy_nonc = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Not(Box::new(Filter::Type(CardType::Creature))),
    };
    let r = cda::part(
        &Cda {
            change: CdaChange::SetPowerCount(Value::Expr(Box::new(Expr::Most(
                Prop::ManaValue,
                ObjSet::Union(vec![bf_nonc, gy_nonc]),
            )))),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("max mv union compiles");
    assert_eq!(r.ext, EXT_DISTINCT_TYPES);
    assert!(matches!(
        r.op,
        Op::SetPowerCount(a) if a & count::COUNT_PLUS_YARD != 0
            && (a >> COUNT_DISTINCT_SHIFT) & 0x3F == AGG_MAX_MV
    ));
}
