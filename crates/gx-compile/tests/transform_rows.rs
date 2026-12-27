//! Transform and convert compile (CR 701.27a, 701.28a, 712.7): `Effect::Transform`
//! is `SET_FACE <o>, #0, #0` and `Effect::Convert` is `SET_FACE <o>, #1, #0`;
//! "whenever this transforms" (CR 701.27f) is an `On::Transforms` row; the
//! transformed filter (CR 712.6) is the signature status atom at bit 6, the
//! slot's `TRANSFORMED` bit.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout::{self, Row};
use gx_compile::routine::{assemble_text, compile};
use gx_compile::statics::{Op, PartRow, Scope};
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::{sig, status};
use gx_prog::spell::{On, this};

fn this_set() -> ObjSet {
    ObjSet::One(ObjRef::Source)
}

fn body(e: Effect) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![e],
        ..Default::default()
    }
}

fn row(a: Ability) -> Row {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![a],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).expect("compiles")
}

fn ops_of(e: Effect) -> String {
    let c = compile(&body(e), &Subtypes::default()).expect("compiles");
    format!("{:?}", c.ops)
}

fn want_ops(text: &str) -> String {
    format!("{:?}", assemble_text(text).expect("ops"))
}

/// CR 701.27a: "transform this" turns the source over.
#[test]
fn transform_this_is_set_face_code_zero() {
    assert_eq!(
        ops_of(Effect::Transform(this_set())),
        want_ops("SET_FACE ctx.self, #0, #0\nRET")
    );
}

/// CR 701.28a: convert is the other face-change code.
#[test]
fn convert_this_is_set_face_code_one() {
    assert_eq!(
        ops_of(Effect::Convert(this_set())),
        want_ops("SET_FACE ctx.self, #1, #0\nRET")
    );
}

/// CR 602.1: an activated ability's routine holds the transform.
#[test]
fn an_activated_transform_compiles() {
    let r = row(Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: body(Effect::Transform(this_set())),
    });
    assert_eq!(r.abilities.len(), 1);
    let op = &r.abilities[0].ops[0];
    // `SET_FACE` is opcode 0x65; operand b is the face-change code (transform 0).
    assert_eq!((op.code(), op.b, op.c), (0x65, 0, 0));
}

/// CR 701.27f: "whenever this permanent transforms" is an `On::Transforms` row.
#[test]
fn transforms_trigger_is_an_on_transforms_row() {
    let r = row(Ability::Triggered {
        event: TriggerEvent::Transforms(Filter::SameObject(ObjRef::Source)),
        body: body(Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )),
    });
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Transforms);
    assert_eq!(r.triggers[0].this & this::SOURCE, this::SOURCE);
}

/// CR 712.6: the transformed filter is the status atom at bit 6.
#[test]
fn transformed_filter_is_status_bit_six() {
    assert_eq!(status::TRANSFORMED, 6);
    let tapped = filter::compile(&Filter::Tapped, Site::Other, &Subtypes::default()).unwrap();
    let f = filter::compile(&Filter::Transformed, Site::Other, &Subtypes::default()).unwrap();
    assert_eq!(f.n, 1);
    let shift = status::TRANSFORMED - status::TAPPED;
    assert_eq!(f.clauses[0].mask, tapped.clauses[0].mask << shift);
    assert_eq!(f.clauses[0].want, tapped.clauses[0].want << shift);
    let _ = sig::STATUS;
}

/// CR 708.2: the face-down filter is signature status bit 2, reads `FACE_DOWN`,
/// and a scaled static pump counting face-down creatures packs `COUNT_FACE_DOWN`
/// alongside `pack_scale(2, 2)`.
#[test]
fn face_down_filter_is_status_bit_two_and_packs_counted_pump() {
    use gx_ir::arith::Expr;
    use gx_ir::filter::{CardType, ObjSet, Zone};
    use gx_prog::count::{COUNT_DISTINCT_SHIFT, COUNT_FACE_DOWN, EXT_DISTINCT_TYPES, unpack_scale};
    use gx_prog::op::spec::facet;
    assert_eq!(status::FACE_DOWN, 2);
    let tapped = filter::compile(&Filter::Tapped, Site::Other, &Subtypes::default()).unwrap();
    let f = filter::compile(&Filter::FaceDown, Site::Other, &Subtypes::default()).unwrap();
    assert_eq!(f.n, 1);
    let shift = status::FACE_DOWN - status::TAPPED;
    assert_eq!(f.clauses[0].mask, tapped.clauses[0].mask << shift);
    assert_eq!(f.clauses[0].want, tapped.clauses[0].want << shift);
    assert_ne!(f.self_reads & facet::FACE_DOWN, 0);

    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::FaceDown]),
    };
    let doubled = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Count(Box::new(set)),
    )));
    let (st, scope) = (Subtypes::default(), Scope::default());
    let parts = gx_compile::count::pump_parts(&doubled, &doubled, &st, scope).unwrap();
    let [PartRow { op: Op::ModPtCount(arg), ext, .. }] = parts[..] else {
        panic!("{parts:?}");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_FACE_DOWN);
    assert_ne!(ext & EXT_DISTINCT_TYPES, 0);
    assert_eq!(unpack_scale(ext, 1, 1), (2, 2));
}
