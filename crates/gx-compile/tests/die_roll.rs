//! Routine compilation for one die and its kept result (CR 706.2, 706.4,
//! 603.12), and for a total over targets (CR 608.2h).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;

fn d20() -> Value {
    Value::Expr(Box::new(Expr::RollDie(20)))
}

fn gain(n: Value) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), n)
}

fn same(b: &Body, want: &str) {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(want).expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

/// CR 706.1, 706.2: beside the roll stands the record that its player rolled, with the result (603.2).
#[test]
fn a_roll_is_read_from_its_register() {
    let b = Body {
        effects: vec![
            Effect::BindValue(128, d20()),
            gain(Value::Bound(128)),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Bound(128)),
        ],
        ..Default::default()
    };
    same(
        &b,
        "ROLL r0, #20, ctx.controller\nMUL r1, r0, #256\nADD r1, r1, #31\nDESIGNATE ctx.controller, #35, r1\n\
         GAIN_LIFE ctx.controller, r0\nDRAW ctx.controller, r0\nRET",
    );
}

/// CR 601.2c: a place with no target ("up to two") adds nothing to the total,
/// and the sum takes the roll's own register.
#[test]
fn a_roll_adds_the_total_over_its_targets() {
    let card = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    };
    let arms = [0, 1].map(|i| ObjSet::One(ObjRef::Target(i))).to_vec();
    let total = Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Union(arms))));
    let b = Body {
        targets: vec![card.clone(), card],
        effects: vec![
            Effect::BindValue(128, Value::Expr(Box::new(Expr::Add(d20(), total)))),
            gain(Value::Bound(128)),
        ],
        ..Default::default()
    };
    let mv = gx_prog::filter::prop::MANA_VALUE;
    let one = |i: u8, at: u8| {
        format!(
            "GET r4, r{i}, #{mv}\nEQ r5, r4, r4\nJUMP_IF r5, #{}\nJUMP #{}\nADD r3, r3, r4\n",
            at + 4,
            at + 5
        )
    };
    same(
        &b,
        &format!(
            "ROLL r2, #20, ctx.controller\nLOAD r3, #0\n{}{}ADD r2, r2, r3\n\
             MUL r3, r2, #256\nADD r3, r3, #31\nDESIGNATE ctx.controller, #35, r3\n\
             GAIN_LIFE ctx.controller, r2\nRET",
            one(0, 2),
            one(1, 7)
        ),
    );
}
