//! Dynamic numeric comparisons (`Filter::Compare` with non-constant `Value`)
//! inside routine object-set loops and counts (CR 107.1, 107.3, 202.3, 208.1).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;

fn assert_ops(body: &Body, expect: &str) {
    let c = compile(body, &Subtypes::default()).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

/// CR 107.3, 208.1: "Destroy all creatures with power X or less" evaluates the
/// dynamic comparison inside `FOR_EACH_OBJ` using `GET` + `LE`, a `JUMP_IF`
/// over the body and a `JUMP` past it (a dead comparison skips the body).
#[test]
fn destroy_creatures_with_power_at_most_x() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Power, Cmp::Le, Value::X),
        ]),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(set)],
        ..Default::default()
    };
    let p = prop::POWER;
    let c = compile(&body, &Subtypes::default()).expect("compiles");
    assert!(c.x, "dynamic X comparison marks routine as reading ctx.x");
    assert_ops(
        &body,
        &format!(
            "BATCH_OPEN\nFOR_EACH_OBJ r0, #0, #8\nGET r1, r0, #{p}\nLE r2, r1, ctx.x\nJUMP_IF r2, #6\nJUMP #7\nDESTROY r0\nNEXT #1\nBATCH_CLOSE"
        ),
    );
}

/// CR 107.1, 202.3: "Exile each creature with mana value greater than the
/// number of lands you control" evaluates `COUNT` once before the loop and
/// checks `LT count, mv` per member.
#[test]
fn exile_creatures_with_mv_greater_than_land_count() {
    let lands = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]),
    };
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::ManaValue, Cmp::Gt, Value::Count(Box::new(lands))),
        ]),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(set, Destination::Exile)],
        ..Default::default()
    };
    let mv = prop::MANA_VALUE;
    assert_ops(
        &body,
        &format!(
            "COUNT r0, #0\nBATCH_OPEN\nFOR_EACH_OBJ r1, #10, #9\nGET r2, r1, #{mv}\nLT r3, r0, r2\nJUMP_IF r3, #7\nJUMP #8\nEXILE r1\nNEXT #2\nBATCH_CLOSE"
        ),
    );
}

/// CR 107.1, 208.1: `Value::Count` over a set with a dynamic comparison
/// counts matching objects in a loop.
#[test]
fn count_creatures_with_toughness_at_least_x() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Toughness, Cmp::Ge, Value::X),
        ]),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(set)),
        )],
        ..Default::default()
    };
    let t = prop::TOUGHNESS;
    assert_ops(
        &body,
        &format!(
            "LOAD r0, #0\nFOR_EACH_OBJ r1, #0, #8\nGET r2, r1, #{t}\nLE r3, ctx.x, r2\nJUMP_IF r3, #6\nJUMP #7\nADD r0, r0, #1\nNEXT #1\nGAIN_LIFE ctx.controller, r0"
        ),
    );
}

/// CR 107.1, 208.1: `Expr::Sum` over a set with a dynamic comparison and
/// "other" skips both the source and non-matching objects.
#[test]
fn sum_power_of_other_creatures_with_mv_equal_to_x() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            Filter::Compare(Prop::ManaValue, Cmp::Eq, Value::X),
        ]),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::Sum(Prop::Power, set))),
        )],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("compiles");
    assert!(c.x);
}
