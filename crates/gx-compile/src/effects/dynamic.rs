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
}

/// The one dynamic pump of an effect, if any; two different ones refuse.
pub(super) fn x_pump(x: &Continuous) -> Result<Option<DynPump<'_>>, Refusal> {
    let mut found: Option<DynPump<'_>> = None;
    for c in &x.changes {
        let cur = match c {
            Change::Pump { power, toughness } if *power == Amount::X || *toughness == Amount::X => {
                Some(DynPump::X(*power, *toughness))
            }
            Change::PumpExpr { power, toughness } | Change::SetBasePtExpr { power, toughness } => {
                Some(DynPump::Expr(power, toughness))
            }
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
    if c.targets > rp || t.next > rp {
        return Err("engine:effect X registers".into());
    }
    t.lines.push(format!("GET r{rp}, {o}, #{}", prop::POWER));
    t.lines
        .push(format!("GET r{rt}, {o}, #{}", prop::TOUGHNESS));
    c.regs = c.regs.max(rt + 1);
    Ok(())
}

/// Signed number evaluation for dynamic pump deltas (CR 611.2d, 613.4c):
/// supports negative constants, negative constant multipliers (`-N * expr`)
/// and unclamped subtraction in addition to `routine::amount`.
pub(super) fn signed_amount(
    v: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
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
                let (a, b) = (signed_amount(a, c, t)?, signed_amount(b, c, t)?);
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
