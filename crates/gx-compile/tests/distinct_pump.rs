//! A static pump of the basic land types or the colours among a battlefield set
//! (CR 305.6, 105.2, 613.4c) compiles to the layer-7c counted part with the
//! count word's distinct property in `arg` bits 26..32; a size that is a
//! characteristic-defining ability, a graveyard set, and a set that tests a
//! keyword keep their refusal (Part of #4251). Hand-built IR.

gx_alloc::install!();

use gx_compile::count::{COUNT_KEYWORD_SHIFT, REL_YOU};
use gx_compile::filter::Subtypes;
use gx_compile::layout::keyword_bit;
use gx_compile::layout::types::{CREATURE, LAND};
use gx_compile::statics::{Op, PartRow, row};
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::count::{
    COUNT_DISTINCT_SHIFT, COUNT_OTHER_SOURCE, DISTINCT_COLOURS, DISTINCT_LAND_TYPES,
    EXT_DISTINCT_TYPES, EXT_SUPERTYPES, pack_scale,
};

fn field(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn yours(t: CardType) -> ObjSet {
    field(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(t),
        Filter::Controller(Relation::You),
    ]))
}

fn distinct(set: ObjSet, p: DistinctProp) -> Value {
    Value::Expr(Box::new(Expr::Distinct(set, p)))
}

fn mul(k: i32, v: Value) -> Value {
    Value::Expr(Box::new(Expr::Mul(Value::Fixed(k), v)))
}

fn part(power: Value, toughness: Value) -> Result<PartRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::PumpExpr { power, toughness }],
        cond: None,
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new())?;
    let [p] = r.parts.as_slice() else {
        panic!("expected one part, got {}", r.parts.len());
    };
    Ok(*p)
}

#[test]
fn the_basic_land_types_among_your_lands_compile_to_a_counted_part() {
    let n = distinct(yours(CardType::Land), DistinctProp::BasicLandTypes);
    let p = part(n.clone(), n).expect("compiles");
    assert_eq!(
        p.op,
        Op::ModPtCount(
            u64::from(LAND) | REL_YOU | DISTINCT_LAND_TYPES << COUNT_DISTINCT_SHIFT
        )
    );
    assert_eq!(p.ext, EXT_DISTINCT_TYPES);
}

#[test]
fn the_colours_among_other_legendary_permanents_compile() {
    // CR 105.2, 611.3a: a supertype test and "other" ride the same word.
    let set = field(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Supertype(gx_ir::filter::Supertype::Legendary),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]));
    let n = distinct(set, DistinctProp::Colours);
    let p = part(n.clone(), n).expect("compiles");
    let Op::ModPtCount(arg) = p.op else {
        panic!("not a counted part: {:?}", p.op);
    };
    assert_eq!(arg >> COUNT_DISTINCT_SHIFT & 0x3F, DISTINCT_COLOURS);
    assert_ne!(arg & COUNT_OTHER_SOURCE, 0);
    assert_eq!(p.ext & EXT_DISTINCT_TYPES, EXT_DISTINCT_TYPES);
    assert_ne!(p.ext & EXT_SUPERTYPES, 0);
}

#[test]
fn a_pump_of_a_multiple_of_the_count_keeps_its_multiplier() {
    // "+1/+0 for each ..." packs the signed multipliers beside the mode bit.
    let n = distinct(yours(CardType::Creature), DistinctProp::Colours);
    let p = part(n, Value::Fixed(0)).expect("compiles");
    assert_eq!(p.ext, EXT_DISTINCT_TYPES | pack_scale(1, 0));
    let n = distinct(yours(CardType::Creature), DistinctProp::Colours);
    let q = part(mul(2, n.clone()), n).expect("compiles");
    assert_eq!(q.ext, EXT_DISTINCT_TYPES | pack_scale(2, 1));
    assert_eq!(
        q.op,
        Op::ModPtCount(
            u64::from(CREATURE) | REL_YOU | DISTINCT_COLOURS << COUNT_DISTINCT_SHIFT
        )
    );
}

#[test]
fn other_distinct_counts_and_keyword_sets_stay_refused() {
    for p in [DistinctProp::Powers, DistinctProp::Names] {
        let n = distinct(yours(CardType::Land), p);
        assert_eq!(part(n.clone(), n), Err("engine:static amount".to_owned()));
    }
    // The keyword test shares the property's bits: it cannot ride along.
    let set = field(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Controller(Relation::You),
        Filter::Keyword(Keyword::Flying),
    ]));
    let n = distinct(set, DistinctProp::Colours);
    assert_eq!(part(n.clone(), n), Err("engine:static amount".to_owned()));
    assert_ne!(keyword_bit(Keyword::Flying), 0);
    assert_eq!(COUNT_KEYWORD_SHIFT, COUNT_DISTINCT_SHIFT);
}
