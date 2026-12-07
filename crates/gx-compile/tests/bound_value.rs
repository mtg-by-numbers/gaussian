//! Routine compilation for `Effect::BindValue` and `Value::Bound` (CR 608.2h):
//! the bound number is computed once into a register and reused by later effects.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;

fn controlled_creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

#[test]
fn bound_value_computes_once_and_reuses_register() {
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects: vec![
            Effect::BindValue(0, Value::Count(Box::new(controlled_creatures()))),
            Effect::Damage {
                to: Recipient::Target(0),
                amount: Value::Bound(0),
            },
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Bound(0)),
        ],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "COUNT r1, #0\nDEAL_DAMAGE ctx.self, r0, r1\nGAIN_LIFE ctx.controller, r1\nRET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn bound_constant_loads_into_register_and_unbound_refuses() {
    let ok = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::BindValue(1, Value::Fixed(3)),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Bound(1)),
            Effect::LoseLife(PlayerSet::One(PlayerRef::You), Value::Bound(1)),
        ],
        ..Default::default()
    };
    let c = compile(&ok, &Subtypes::default()).expect("compiles");
    let want =
        assemble_text("LOAD r0, #3\nDRAW ctx.controller, r0\nLOSE_LIFE ctx.controller, r0\nRET")
            .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));

    let bad = Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Bound(7),
        )],
        ..Default::default()
    };
    assert_eq!(
        compile(&bad, &Subtypes::default()).err().as_deref(),
        Some("compile:unbound value")
    );
}
