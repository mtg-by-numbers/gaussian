//! `gx-compile::routine::arith`: computed numbers (CR 107.1) as routine
//! operands.
//!
//! Each node leaves its number in a register of its own, its operands
//! computed first through `routine::amount`.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Mul(a, b)`, `Add(a, b)` | `MUL`, `ADD d, a, b` | 107.1 |
//! | `Sub(a, b)` | `SUB d, a, b`, `MAX d, d, #0` (a negative amount is 0) | 107.1b |
//! | `Div(a, b, r)` | `LOAD d, #0`, `EQ z, b, #0`, `JUMP_IF z, #end`, `DIV` or `DIV_UP d, a, b` (a divisor that is a nonzero constant needs no guard; a zero one gives 0) | 107.1a, 107.2 |
//! | `Most(p, s)`, `Sum(p, s)` | `LOAD acc, #0`, `FOR_EACH_OBJ o, #f, #end`, `GET v, o, #p`, `MAX` or `ADD acc, acc, v`, `NEXT` (no member: 0) | 208.1, 202.3 |
//! | `Players(p)` | `LOAD acc, #0`, `FOR_EACH_SEAT s, #all or #opponents, #end`, `ADD acc, acc, #1`, `NEXT` | 102.1 |
//! | `Life(p)` | `GET v, seat, #LIFE` | 119.1 |
//! | `Of(p, o)` | `GET v, o, #p`, through the target's copy register when the body reads its information (CR 608.2h) | 608.2h, 208.1, 202.3 |
//! | `EventAmount` | `ctx.event_n`, the triggering event's amount (a damage group's sum) | 603.2, 120.3 |
//!
//! A set that skips the source ("other") adds `EQ k, o, ctx.self` and
//! `JUMP_IF k, #next` ahead of the `GET`. A routine past its register
//! budget refuses `compile:registers`.

use super::{
    Compiled, Text, amount as operand, emit_guards, eval_guards, event_group_filter_ref,
    filter_ref, owner_needs_live_guard, patch_guards, player, set_filter_owner,
};
use crate::filter::Refusal;
use gx_ir::arith::{Expr, Round};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::value::Value;
use gx_prog::filter::{prop, seats};

/// The operand that holds the number `x` (an immediate, or a register its
/// ops in `t` compute, as `routine::amount` does for a count).
pub(super) fn amount(x: &Expr, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match x {
        Expr::Mul(a, b) => binary("MUL", a, b, c, t),
        Expr::Add(a, b) => binary("ADD", a, b, c, t),
        Expr::Sub(a, b) => {
            let d = binary("SUB", a, b, c, t)?;
            t.lines.push(format!("MAX {d}, {d}, #0"));
            Ok(d)
        }
        Expr::Div(a, b, r) => divide(a, b, *r, c, t),
        Expr::Most(p, s) => fold("MAX", *p, s, c, t),
        Expr::Sum(p, s) => fold("ADD", *p, s, c, t),
        Expr::Players(p) => players(p, t),
        Expr::Life(p) => life(p, t),
        // CR 400.7j, 608.2h: the power (toughness, mana value) of the object
        // a cost moved is the number the activation leg wrote into X.
        Expr::Of(_, ObjRef::Paid(_)) => {
            c.x = true;
            Ok("ctx.x".into())
        }
        Expr::Of(p, o) => of(*p, *o, t),
        Expr::EventAmount => Ok("ctx.event_n".into()),
        // CR 903.4f: the corpus names an identity only as a life cost, which
        // the activation leg pays (`layout::parts::leg`), never as a routine's
        // amount.
        Expr::IdentityColours(_) => Err("compile:identity colours".into()),
        // Seam M1-IR2 (M1L-17, CHUNK-m1thisway's M1L-12): built by those lanes.
        Expr::StartingLife(_) => Err("engine:starting life not built".into()),
        Expr::OpponentsWithMore(_) => Err("engine:opponents with more not built".into()),
        Expr::Performed(_) => Err("engine:performed amount not built".into()),
        Expr::Devotion(_) => Err("engine:devotion not built".into()),
        // SEAM-LAY-1 (LAY-X1, seam 12-04): built by LAY-X15.
        Expr::TimesMutated => Err("engine:times mutated".into()),
    }
}

/// `Effect::BindValue`: computes `v` once and binds its register to `id` for
/// later `Value::Bound` reads (CR 608.2h).
pub(super) fn bind(id: u8, v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let op = operand(v, c, t)?;
    let r = if let Some(reg) = op.strip_prefix('r').and_then(|s| s.parse::<u8>().ok()) {
        reg
    } else {
        let reg = t.reg()?;
        t.lines.push(format!("LOAD r{reg}, {op}"));
        reg
    };
    t.bound_values.push((id, r));
    Ok(())
}

/// One object's power, toughness or mana value, current or last known
/// (CR 608.2h, 208.1, 202.3).
fn of(p: Prop, o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    let src = match o {
        // CR 608.2h: the copy register holds the original reference, so a
        // read after the target moved is its last known information.
        ObjRef::Target(i) => format!("r{}", t.copy(i)),
        ObjRef::Source => "ctx.self".into(),
        ObjRef::AttachedToSource => return Err("compile:object property attached".into()),
        // The source's card is a filter atom, never a property read.
        ObjRef::SourceCard => return Err("compile:object property source card".into()),
        // Only a paid object's power is an operand: the leg writes it to X.
        ObjRef::Paid(_) => return Err("compile:paid object".into()),
        ObjRef::AttachedToSourceLki => return Err("engine:attached to source lki not built".into()),
        // M1L-19 (seam M1-IR2): built by that lane.
        ObjRef::TargetBecame(_) | ObjRef::SourceBecame | ObjRef::EventDestination => {
            return Err("engine:object after a move not built".into());
        }
        // SK-E1 (seam 12-04): built by that lane.
        ObjRef::EventSubject => return Err("engine:event subject".into()),
    };
    let code = match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
    };
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, {src}, #{code}"));
    Ok(format!("r{d}"))
}

/// `name d, a, b` over two numbers.
fn binary(
    name: &str,
    a: &Value,
    b: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let (a, b) = (operand(a, c, t)?, operand(b, c, t)?);
    let d = format!("r{}", t.reg()?);
    t.lines.push(format!("{name} {d}, {a}, {b}"));
    Ok(d)
}

/// A division: 0 for a divisor of 0 (CR 107.2), never a stall.
fn divide(
    a: &Value,
    b: &Value,
    r: Round,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let name = match r {
        Round::Down => "DIV",
        Round::Up => "DIV_UP",
    };
    let (a, b) = (operand(a, c, t)?, operand(b, c, t)?);
    let d = format!("r{}", t.reg()?);
    t.lines.push(format!("LOAD {d}, #0"));
    match b.strip_prefix('#').and_then(|n| n.parse::<u16>().ok()) {
        Some(0) => {}
        Some(_) => t.lines.push(format!("{name} {d}, {a}, {b}")),
        None => {
            let z = format!("r{}", t.reg()?);
            t.lines.push(format!("EQ {z}, {b}, #0"));
            let end = t.pc() + 2;
            t.lines.push(format!("JUMP_IF {z}, #{end}"));
            t.lines.push(format!("{name} {d}, {a}, {b}"));
        }
    }
    Ok(d)
}

/// The greatest (`MAX`) or the total (`ADD`) of a characteristic over a set.
fn fold(
    name: &str,
    p: Prop,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let zs = set_filter_owner(s)?;
    let owner_guard = zs
        .owner
        .as_ref()
        .is_some_and(|(who, _)| owner_needs_live_guard(who));
    let owner = match zs.owner {
        Some((who, want_eq)) => Some((player(&who, t)?, want_eq)),
        None => None,
    };
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = if zs.event_group {
        event_group_filter_ref(c)
    } else {
        filter_ref(c, &zs.filter, t.st)?
    };
    let code = match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
    };
    let (acc, o, v) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
        t.lines.push(format!("LOAD r{o}, #0"));
        t.lines.push(format!("EQ r{o}, {who}, {who}"));
        let at = t.pc();
        t.lines.push(String::new());
        Some(at)
    } else {
        None
    };
    let head = t.pc();
    t.lines.push(String::new());
    let skips = emit_guards(o, &zs.excluded, owner, &eval, t)?;
    t.lines.push(format!("GET r{v}, r{o}, #{code}"));
    t.lines.push(format!("{name} r{acc}, r{acc}, r{v}"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
    }
    if let Some(at) = dead_skip
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF_NOT r{o}, #{end}");
    }
    patch_guards(&skips, next, t);
    Ok(format!("r{acc}"))
}

/// The number of seats in a set: one per seat the loop visits.
fn players(p: &PlayerSet, t: &mut Text<'_>) -> Result<String, Refusal> {
    let code = match p {
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        _ => return Err("engine:count of these players".into()),
    };
    let (acc, s) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ADD r{acc}, r{acc}, #1"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    }
    Ok(format!("r{acc}"))
}

/// A seat's life total (CR 119.1).
fn life(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    let seat = player(p, t)?;
    let v = t.reg()?;
    t.lines.push(format!("GET r{v}, {seat}, #{}", prop::LIFE));
    Ok(format!("r{v}"))
}
