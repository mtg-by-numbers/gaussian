//! The pay family's routines (`gx_compile::routine::pay`): a payment is an ask
//! op and a pay op over one register, its cost entry sits in the routine's
//! constants, and `Cond::Paid` reads a copy of the register (CR 118.12,
//! 608.2c). The pay family edits this file alone.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn pay(cost: Vec<CostPart>) -> Effect {
    Effect::Pay(Box::new(Pay {
        cost: Cost { parts: cost },
    }))
}

fn must(cost: Vec<CostPart>) -> Effect {
    Effect::PayMust(Box::new(Pay {
        cost: Cost { parts: cost },
    }))
}

fn two() -> CostPart {
    CostPart::Mana(ManaCost {
        generic: 2,
        ..ManaCost::default()
    })
}

fn draw(n: i32) -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

fn if_paid(n: u8, then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::Paid(n),
        then,
        otherwise: Vec::new(),
    }
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn ops(c: &gx_compile::routine::Compiled) -> Vec<Instr> {
    c.ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a valid op"))
        .collect()
}

/// "You may pay {2}. If you do, draw two cards": the ask op, the pay op, a
/// copy of the register, the jump, the draw.
#[test]
fn a_payment_is_an_ask_and_a_pay_over_one_register() {
    let b = body(vec![pay(vec![two()]), if_paid(0, vec![draw(2)])]);
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let o = ops(&c);
    let pays: Vec<&Instr> = o.iter().filter(|i| i.op == Opcode::PayCost).collect();
    assert_eq!(pays.len(), 2);
    let [ask, go] = [pays[0], pays[1]];
    assert_eq!(ask.args[0], go.args[0], "one result register");
    assert_eq!(ask.args[1], Arg::Imm(0), "payment 0, asking");
    assert_eq!(go.args[1], Arg::Imm(16), "payment 0, paying");
    assert_eq!(ask.args[2], go.args[2], "one cost entry");
    // The entry: no legs, the generic pip, in the constants after the mana words.
    let Arg::Imm(at) = ask.args[2] else {
        panic!("{ask:?}")
    };
    let words = &c.words[usize::from(at) - c.adds.len()..];
    assert_eq!(words[0], 0, "no legs");
    assert_eq!(words[1] & 0xff, 0);
    let g = gx_prog::spell::GENERIC;
    assert_eq!(words[1 + g / 4] >> (8 * (g % 4)) & 0xff, 2, "two generic");
    assert!(
        o.iter().any(|i| i.op == Opcode::Max),
        "the condition reads a copy of the register"
    );
}

/// CR 118.12: a payment that is not optional is the same two ops over one
/// register, the ask op carrying `PAY_MUST` (bit 5) so the engine pays at
/// once instead of asking; `Cond::Paid` reads the same copy of the register
/// as it does after an optional payment.
#[test]
fn a_mandatory_payment_asks_with_the_must_bit() {
    let b = body(vec![must(vec![two()]), if_paid(0, vec![draw(2)])]);
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let o = ops(&c);
    let pays: Vec<&Instr> = o.iter().filter(|i| i.op == Opcode::PayCost).collect();
    assert_eq!(pays.len(), 2);
    let [ask, go] = [pays[0], pays[1]];
    assert_eq!(ask.args[0], Arg::Reg(0), "the ask's result register");
    assert_eq!(ask.args[1], Arg::Imm(32), "payment 0, a must ask");
    assert_eq!(go.args[0], Arg::Reg(0), "one result register");
    assert_eq!(go.args[1], Arg::Imm(16), "payment 0, paying");
    assert_eq!(ask.args[2], go.args[2], "one cost entry");
    // Everything after the pair, the condition's copy included, is the
    // optional payment's own routine.
    let optional = compile(
        &body(vec![pay(vec![two()]), if_paid(0, vec![draw(2)])]),
        &Subtypes::default(),
    )
    .expect("compiles");
    assert_eq!(c.ops[2..], optional.ops[2..]);
    assert_eq!(c.words, optional.words);
}

/// A routine makes two payments at most (the entry key has one bit for it).
#[test]
fn a_third_payment_in_a_routine_refuses() {
    let p = || pay(vec![two()]);
    let ok = body(vec![p(), p()]);
    assert!(compile(&ok, &Subtypes::default()).is_ok());
    let three = body(vec![p(), p(), p()]);
    assert_eq!(
        compile(&three, &Subtypes::default()).err().as_deref(),
        Some("compile:pay count")
    );
}

/// `{T}` is not a payment the engine makes.
#[test]
fn tap_refuses() {
    let b = body(vec![pay(vec![CostPart::Tap])]);
    assert_eq!(
        compile(&b, &Subtypes::default()).err().as_deref(),
        Some("engine:pay tap")
    );
}

/// A condition naming a payment the routine does not make refuses.
#[test]
fn a_missing_payment_refuses() {
    let b = body(vec![pay(vec![two()]), if_paid(1, vec![draw(1)])]);
    assert_eq!(
        compile(&b, &Subtypes::default()).err().as_deref(),
        Some("compile:payment number")
    );
}

fn not_paid(n: u8, then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::Not(Box::new(Cond::Paid(n))),
        then,
        otherwise: Vec::new(),
    }
}

fn asks(b: &Body) -> Vec<u16> {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    ops(&c)
        .iter()
        .filter(|i| i.op == Opcode::PayCost)
        .filter_map(|i| match i.args[1] {
            Arg::Imm(ix) if ix & 16 == 0 => Some(ix),
            _ => None,
        })
        .collect()
}

/// CR 118.12: "pay {2}, if you don't ..." takes its consequence when the cost
/// was not paid, so its ask carries `PAY_UNLESS` (64); "if you do" does not.
#[test]
fn an_unless_payment_marks_its_ask() {
    let unless = body(vec![pay(vec![two()]), not_paid(0, vec![draw(1)])]);
    assert_eq!(asks(&unless), vec![64]);
    let ordinary = body(vec![pay(vec![two()]), if_paid(0, vec![draw(2)])]);
    assert_eq!(asks(&ordinary), vec![0]);
}

/// "Counter it unless its controller pays {2}. If they do, surveil 2" is one
/// `If` on the payment with two arms: its ask is marked too.
#[test]
fn a_payment_with_an_otherwise_marks_its_ask() {
    let both = body(vec![
        pay(vec![two()]),
        Effect::If {
            cond: Cond::Paid(0),
            then: vec![draw(2)],
            otherwise: vec![draw(1)],
        },
    ]);
    assert_eq!(asks(&both), vec![64]);
}

/// The mark belongs to the payment the `Not` names, not to the other one.
#[test]
fn only_the_negated_payment_is_marked() {
    let b = body(vec![
        pay(vec![two()]),
        pay(vec![two()]),
        not_paid(1, vec![draw(1)]),
        if_paid(0, vec![draw(2)]),
    ]);
    assert_eq!(asks(&b), vec![0, 65]);
}

/// CR 118.12a: "counter target spell unless its controller pays {2}": the
/// target's controller goes into a register first, and both ops carry the
/// payer bit with that register's number in the index's high byte.
#[test]
fn another_players_payment_names_its_payer_register() {
    use gx_compile::routine::pay::{PAY_PAYER, PAY_PHASE, PAYER_SHIFT};
    use gx_ir::filter::ObjRef;
    use gx_ir::pay::PayBy;
    let by = Effect::PayBy(Box::new(PayBy {
        payer: PlayerRef::Target(0),
        pay: Pay {
            cost: Cost { parts: vec![two()] },
        },
        must: false,
    }));
    let b = body(vec![by, if_paid(0, vec![draw(2)])]);
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let o = ops(&c);
    let pays: Vec<&Instr> = o.iter().filter(|i| i.op == Opcode::PayCost).collect();
    assert_eq!(pays.len(), 2);
    let want = PAY_PAYER;
    let (Arg::Imm(ask), Arg::Imm(go)) = (pays[0].args[1], pays[1].args[1]) else {
        panic!("{pays:?}")
    };
    assert_eq!(ask & 0xff, want, "payment 0, asking, another payer");
    assert_eq!(
        go & 0xff,
        want | PAY_PHASE,
        "payment 0, paying, another payer"
    );
    assert_eq!(ask >> PAYER_SHIFT, 0, "target player 0's register");
    assert_eq!(go >> PAYER_SHIFT, 0);
    // The controller of a target spell is read into a fresh register.
    let by = Effect::PayBy(Box::new(PayBy {
        payer: PlayerRef::ControllerOf(ObjRef::Target(0)),
        pay: Pay {
            cost: Cost { parts: vec![two()] },
        },
        must: true,
    }));
    let c = compile(&body(vec![by]), &Subtypes::default()).expect("compiles");
    let o = ops(&c);
    let get = o
        .iter()
        .position(|i| i.op == Opcode::Get)
        .expect("reads the controller");
    let Arg::Reg(r) = o[get].args[0] else {
        panic!("{:?}", o[get])
    };
    let ask = o.iter().find(|i| i.op == Opcode::PayCost).expect("asks");
    let Arg::Imm(ix) = ask.args[1] else {
        panic!("{ask:?}")
    };
    assert_eq!(ix >> PAYER_SHIFT, u16::from(r));
    assert_ne!(ix & 32, 0, "a must payment");
}

/// CR 118.3, 118.12, 608.2d: `Effect::May` wrapping a mandatory payment (alone
/// or followed by its reflexive trigger) compiles directly as an optional
/// payment (`PAY_COST` without `PAY_MUST` and without `CHOOSE_MAY`) so the
/// engine tests affordability before posing any yes/no choice.
#[test]
fn may_wrapping_must_pay_and_reflexive_emits_optional_pay_without_choose_may() {
    use gx_compile::routine::pay::{PAY_MUST, PAY_PHASE};
    use gx_ir::filter::Filter;

    let mut two_w = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    two_w.pips[0] = 1;
    let mana_pay = must(vec![CostPart::Mana(two_w)]);

    // With a reflexive trigger: PAY_COST (optional, no PAY_MUST), no CHOOSE_MAY,
    // followed by a guarded REFLEX.
    let with_reflex = body(vec![Effect::May(vec![
        mana_pay.clone(),
        Effect::Reflexive {
            after: 0,
            body: Box::new(Body::default()),
        },
    ])]);
    let c = compile(&with_reflex, &Subtypes::default()).expect("compiles");
    let o = ops(&c);
    assert!(
        o.iter().all(|i| i.op != Opcode::ChooseMay),
        "no unconditional CHOOSE_MAY before payment: {o:?}"
    );
    let pays: Vec<&Instr> = o.iter().filter(|i| i.op == Opcode::PayCost).collect();
    assert_eq!(pays.len(), 2, "{o:?}");
    let Arg::Imm(ask_ix) = pays[0].args[1] else {
        panic!("{:?}", pays[0]);
    };
    assert_eq!(ask_ix & PAY_MUST, 0, "optional ask without PAY_MUST: {o:?}");
    assert_eq!(ask_ix, 0);
    assert_eq!(pays[1].args[1], Arg::Imm(PAY_PHASE));
    let at = o
        .iter()
        .position(|i| i.op == Opcode::Reflex)
        .expect("REFLEX");
    assert_eq!(o[at - 2].op, Opcode::JumpIf, "{o:?}");
    assert_eq!(o[at - 1].op, Opcode::Jump, "{o:?}");

    // Alone: still compiles directly as optional PAY_COST with no CHOOSE_MAY.
    let alone = body(vec![Effect::May(vec![mana_pay])]);
    let c_alone = compile(&alone, &Subtypes::default()).expect("compiles");
    let o_alone = ops(&c_alone);
    assert!(
        o_alone.iter().all(|i| i.op != Opcode::ChooseMay),
        "no CHOOSE_MAY: {o_alone:?}"
    );
    let pays_alone: Vec<&Instr> = o_alone.iter().filter(|i| i.op == Opcode::PayCost).collect();
    assert_eq!(pays_alone.len(), 2, "{o_alone:?}");
    assert_eq!(pays_alone[0].args[1], Arg::Imm(0));
    assert_eq!(pays_alone[1].args[1], Arg::Imm(PAY_PHASE));

    // Single-card discard payment followed by a reflexive trigger uses pay_chosen
    // (one up-to-one pick list, no CHOOSE_MAY) and still guards REFLEX cleanly.
    let discard_pay = must(vec![CostPart::Discard {
        count: 1,
        filter: Filter::Any,
        random: false,
    }]);
    let discard_reflex = body(vec![Effect::May(vec![
        discard_pay,
        Effect::Reflexive {
            after: 0,
            body: Box::new(Body::default()),
        },
    ])]);
    let c_disc = compile(&discard_reflex, &Subtypes::default()).expect("discard + reflex compiles");
    let o_disc = ops(&c_disc);
    assert!(
        o_disc.iter().all(|i| i.op != Opcode::ChooseMay),
        "no CHOOSE_MAY: {o_disc:?}"
    );
    let at_disc = o_disc
        .iter()
        .position(|i| i.op == Opcode::Reflex)
        .expect("REFLEX");
    assert_eq!(o_disc[at_disc - 3].op, Opcode::CountSet, "{o_disc:?}");
    assert_eq!(o_disc[at_disc - 2].op, Opcode::JumpIf, "{o_disc:?}");
    assert_eq!(o_disc[at_disc - 1].op, Opcode::Jump, "{o_disc:?}");
}

/// CR 608.2b, 118.12: a payment by a player read from a register (a target or
/// a target's controller) is guarded by `EQ rK, who, who; JUMP_IF rK, #live;
/// JUMP #end` so a dead payer register skips the payment without asking and
/// leaves `rK` dead.
#[test]
fn register_payer_payment_guards_against_dead_payer_register() {
    use gx_ir::filter::ObjRef;
    use gx_ir::pay::PayBy;
    let by = Effect::PayBy(Box::new(PayBy {
        payer: PlayerRef::ControllerOf(ObjRef::Target(0)),
        pay: Pay {
            cost: Cost { parts: vec![two()] },
        },
        must: false,
    }));
    let c = compile(&body(vec![by]), &Subtypes::default()).expect("compiles");
    let o = ops(&c);
    let get = o
        .iter()
        .position(|i| i.op == Opcode::Get)
        .expect("reads controller");
    let Arg::Reg(who) = o[get].args[0] else {
        panic!("{:?}", o[get]);
    };
    let ask = o
        .iter()
        .position(|i| i.op == Opcode::PayCost)
        .expect("asks");
    let Arg::Reg(k) = o[ask].args[0] else {
        panic!("{:?}", o[ask]);
    };
    assert_eq!(o[get + 1].op, Opcode::Eq, "{o:?}");
    assert_eq!(o[get + 1].args, [Arg::Reg(k), Arg::Reg(who), Arg::Reg(who)]);
    assert_eq!(o[get + 2].op, Opcode::JumpIf, "{o:?}");
    assert_eq!(o[get + 2].args[0], Arg::Reg(k));
    assert_eq!(o[get + 2].args[1], Arg::Imm((get + 4) as u16));
    assert_eq!(o[get + 3].op, Opcode::Jump, "{o:?}");
    assert_eq!(o[get + 3].args[0], Arg::Imm((ask + 2) as u16));

    // `OneOf` also patches its actual result register `k` (never `r0`).
    let one = Effect::PayBy(Box::new(PayBy {
        payer: PlayerRef::ControllerOf(ObjRef::Target(0)),
        pay: Pay {
            cost: Cost {
                parts: vec![CostPart::OneOf(vec![
                    Cost { parts: vec![two()] },
                    Cost {
                        parts: vec![CostPart::PayLife(gx_ir::value::Value::Fixed(2))],
                    },
                ])],
            },
        },
        must: false,
    }));
    let c1 = compile(&body(vec![one]), &Subtypes::default()).expect("one-of compiles");
    let o1 = ops(&c1);
    let get1 = o1.iter().position(|i| i.op == Opcode::Get).expect("get");
    let ask1 = o1
        .iter()
        .position(|i| i.op == Opcode::PayCost)
        .expect("ask");
    let last_pay = o1
        .iter()
        .rposition(|i| i.op == Opcode::PayCost)
        .expect("last pay");
    assert_eq!(o1[get1 + 1].op, Opcode::Eq, "{o1:?}");
    assert_eq!(o1[get1 + 1].args[0], o1[ask1].args[0]);
    assert_eq!(o1[get1 + 3].args[0], Arg::Imm((last_pay + 1) as u16));
}
