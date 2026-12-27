//! `gx-compile::effects::dynamic`: the amounts a pump or a double reads when
//! the effect is made, not when it is compiled (CR 611.2d, 613.4c, 701.10b).
//!
//! An X pump, an expression pump and a doubling each load their numbers into
//! registers just before `ADD_EFFECT`; this module finds the one dynamic pump
//! of an effect and emits those loads.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{EffectPart, X_REGS};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text, amount as routine_amount};
use crate::statics::Op;
use gx_ir::arith::Expr;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::value::Value;

/// The registers an X pump reads, or the fixed number's immediate.
pub(super) fn operand(a: Amount) -> String {
    match a {
        Amount::Fixed(n) => format!("#{}", n as u16),
        Amount::X => "ctx.x".into(),
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum DynPump<'a> {
    X(Amount, Amount),
    Expr(&'a Value, &'a Value),
    /// A base size set to computed numbers: a negative one stays (CR 107.1b).
    Set(&'a Value, &'a Value),
}

/// The one dynamic pump of an effect, if any; two different ones refuse.
pub(super) fn x_pump(x: &Continuous) -> Result<Option<DynPump<'_>>, Refusal> {
    let mut found: Option<DynPump<'_>> = None;
    for c in &x.changes {
        let cur = match c {
            Change::Pump { power, toughness } if *power == Amount::X || *toughness == Amount::X => {
                Some(DynPump::X(*power, *toughness))
            }
            Change::PumpExpr { power, toughness } => Some(DynPump::Expr(power, toughness)),
            Change::SetBasePtExpr { power, toughness } => Some(DynPump::Set(power, toughness)),
            _ => None,
        };
        if let Some(cur) = cur {
            if found.as_ref().is_some_and(|f| *f != cur) {
                return Err("engine:effect two X pumps".into());
            }
            found = Some(cur);
        }
    }
    Ok(found)
}

/// Whether the effect doubles its objects' power and toughness (CR 701.10b).
pub(super) fn has_double(x: &Continuous) -> bool {
    x.changes.iter().any(|c| matches!(c, Change::Double))
}

/// Loads an object's power and toughness into the X registers just before
/// `ADD_EFFECT`, which copies them into the record (CR 701.10b, 611.2d).
pub(super) fn load_size(o: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    use gx_prog::filter::prop;
    let (rp, rt) = X_REGS;
    if t.held(c) > rp || t.next > rp {
        return Err("engine:effect X registers".into());
    }
    t.lines.push(format!("GET r{rp}, {o}, #{}", prop::POWER));
    t.lines
        .push(format!("GET r{rt}, {o}, #{}", prop::TOUGHNESS));
    c.regs = c.regs.max(rt + 1);
    Ok(())
}

/// Signed number evaluation for dynamic pump deltas (CR 611.2d, 613.4c):
/// supports negative constants and negative constant multipliers (`-N * expr`)
/// in addition to `routine::amount`. A calculation that yields a negative
/// number is 0 (CR 107.1b): "gets +X/+X where X is its power" with a power
/// below 0 adds 0, and "gets -X/-X" subtracts 0. Only the sign the text
/// writes (a constant or a negative multiplier) makes a delta negative.
pub(super) fn signed_amount(
    v: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let negated = matches!(v, Value::Expr(e)
        if matches!(&**e, Expr::Mul(Value::Fixed(k), _) | Expr::Mul(_, Value::Fixed(k)) if *k < 0));
    let d = delta(v, c, t)?;
    // Only a computed number can come out negative: a constant is as written,
    // a count, X or a kick count is 0 or more, a negated one clamped its inside.
    if negated || !matches!(v, Value::Expr(_)) || crate::toggle::on("pump-amount-keeps-negative") {
        return Ok(d);
    }
    // A computed number sits in a register of its own: clamp it there, as
    // `routine::amount` does a difference.
    if d.strip_prefix('r').is_some_and(|n| n.parse::<u8>().is_ok()) {
        t.lines.push(format!("MAX {d}, {d}, #0"));
        return Ok(d);
    }
    let r = t.reg()?;
    t.lines.push(format!("MAX r{r}, {d}, #0"));
    Ok(format!("r{r}"))
}

/// The power and toughness operands of a computed pump (`set` false: clamped
/// at 0) or of a base size set to computed numbers (`set` true: kept).
pub(super) fn operands(
    p: &Value,
    ta: &Value,
    set: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(String, String), Refusal> {
    let one = |v: &Value, c: &mut Compiled, t: &mut Text<'_>| {
        if set {
            set_amount(v, c, t)
        } else {
            signed_amount(v, c, t)
        }
    };
    let po = one(p, c, t)?;
    let to = if p == ta { po.clone() } else { one(ta, c, t)? };
    Ok((po, to))
}

/// Loads a computed pump's power, then its toughness, each worked out in the registers the
/// one before gave back (CR 611.2d): for a body whose targets leave no room for both at once.
pub(super) fn load_in_turn(
    dp: DynPump<'_>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let refused = || Refusal::from("engine:effect X registers");
    let (p, ta, set) = match dp {
        DynPump::X(..) => return Err(refused()),
        DynPump::Expr(p, ta) => (p, ta, false),
        DynPump::Set(p, ta) => (p, ta, true),
    };
    // Wrong compile (scenario mutant): the toughness takes the power's number.
    let ta = if crate::toggle::on("pump-in-turn-reads-power") {
        p
    } else {
        ta
    };
    let mark = t.next;
    for (v, r) in [(p, X_REGS.0), (ta, X_REGS.1)] {
        let (o, _) = operands(v, v, set, c, t)?;
        if t.next > X_REGS.0 {
            return Err(refused());
        }
        t.lines.push(format!("LOAD r{r}, {o}"));
        t.release(mark, c);
    }
    c.regs = c.regs.max(X_REGS.1 + 1);
    Ok(())
}

/// A number a base size is set to: a negative result is kept (CR 107.1b: an
/// effect that sets power or toughness to a value may set it below 0), so no
/// clamp as in [`signed_amount`].
fn set_amount(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    // Scoped wrong compile (CR 107.1b): the set number is clamped as a pump's.
    if crate::toggle::on("set-base-pt-clamps") {
        return signed_amount(v, c, t);
    }
    delta(v, c, t)
}

/// [`signed_amount`] before the clamp: a negative multiplier negates its
/// (clamped) operand, a difference keeps the sign of its two sides.
fn delta(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match v {
        Value::Fixed(n) => i16::try_from(*n)
            .map(|n| format!("#{}", n as u16))
            .map_err(|_| "compile:pump amount".into()),
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(k), other) | Expr::Mul(other, Value::Fixed(k)) if *k < 0 => {
                let x = signed_amount(other, c, t)?;
                let pos = if *k == -1 {
                    x
                } else {
                    let mag = u16::try_from(-*k).map_err(|_| "compile:pump amount")?;
                    let r = t.reg()?;
                    t.lines.push(format!("MUL r{r}, #{mag}, {x}"));
                    format!("r{r}")
                };
                let r = t.reg()?;
                t.lines.push(format!("SUB r{r}, #0, {pos}"));
                Ok(format!("r{r}"))
            }
            Expr::Sub(a, b) => {
                let (a, b) = (delta(a, c, t)?, delta(b, c, t)?);
                let r = t.reg()?;
                t.lines.push(format!("SUB r{r}, {a}, {b}"));
                Ok(format!("r{r}"))
            }
            _ => routine_amount(v, c, t),
        },
        _ => routine_amount(v, c, t),
    }
}

/// The layer-7b part of a base size set to computed numbers: the two registers
/// `emit_pump` loads, read as the effect is made (CR 611.2c, 613.4b).
pub(super) fn set_base_part(regs: Option<(u8, u8)>) -> Result<EffectPart, Refusal> {
    let (p, t) = regs.ok_or("engine:effect two X pumps")?;
    let (p, t) = (i16::from(p), i16::from(t));
    // Scoped wrong compile (CR 613.4b): a base size set is added.
    let op = if crate::toggle::on("set-base-pt-is-a-pump") {
        Op::ModPt { p, t }
    } else {
        Op::SetPt { p, t }
    };
    Ok(EffectPart::new(op, true))
}
