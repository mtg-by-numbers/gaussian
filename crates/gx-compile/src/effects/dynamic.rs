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
use crate::routine::{self, Compiled, Text, amount as routine_amount};
use crate::statics::Op;
use gx_ir::arith::Expr;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::filter::Prop;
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
    /// A base power, toughness or both set to computed numbers: a negative one stays (CR 107.1b).
    Set(Option<&'a Value>, Option<&'a Value>),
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
            Change::SetBasePtExpr { power, toughness } => {
                Some(DynPump::Set(power.as_ref(), toughness.as_ref()))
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

/// How many times their power and toughness the effect makes its objects have (CR 701.10b, 701.11b).
fn times(x: &Continuous) -> Option<(u8, u8)> {
    x.changes.iter().find_map(|c| match *c {
        Change::Times { power, toughness } => Some((power, toughness)),
        _ => None,
    })
}

/// Whether the effect doubles or triples a size of its objects (CR 701.10b, 701.11b).
pub(super) fn has_double(x: &Continuous) -> bool {
    times(x).is_some()
}

/// Loads what `x` adds to an object's power and toughness into the X registers just before
/// `ADD_EFFECT`, which copies them into the record (CR 701.10b, 701.11b, 611.2d). A negative size
/// is added as it is (CR 701.10c, 701.11c).
pub(super) fn load_size(
    x: &Continuous,
    o: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    use gx_prog::filter::prop;
    let (rp, rt) = X_REGS;
    if t.held(c) > rp || t.next > rp {
        return Err("engine:effect X registers".into());
    }
    let (power, toughness) = times(x).ok_or("compile:no size")?;
    for (r, prop, n) in [(rp, prop::POWER, power), (rt, prop::TOUGHNESS, toughness)] {
        if n < 2 {
            t.lines.push(format!("LOAD r{r}, #0"));
            continue;
        }
        t.lines.push(format!("GET r{r}, {o}, #{prop}"));
        if n > 2 {
            t.lines.push(format!("MUL r{r}, r{r}, #{}", n - 1));
        }
    }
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

/// The power and toughness operands of a computed pump, clamped at 0.
pub(super) fn operands(
    p: &Value,
    ta: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(String, String), Refusal> {
    let po = signed_amount(p, c, t)?;
    let to = if p == ta {
        po.clone()
    } else {
        signed_amount(ta, c, t)?
    };
    Ok((po, to))
}

/// The operands of a base size set to computed numbers, a negative one kept (CR 107.1b); 0 for a
/// side the effect leaves as it is, which no part reads.
pub(super) fn set_operands(
    p: Option<&Value>,
    ta: Option<&Value>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(String, String), Refusal> {
    let mut one = |v: Option<&Value>| v.map_or(Ok("#0".into()), |v| set_amount(v, c, t));
    let po = one(p)?;
    let to = if p == ta { po.clone() } else { one(ta)? };
    Ok((po, to))
}

/// A number a base size is set to: a negative result is kept (CR 107.1b: an
/// effect that sets power or toughness to a value may set it below 0), so no
/// clamp as in [`signed_amount`], and the greatest of only negative sizes is negative.
fn set_amount(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    // Scoped wrong compile (CR 107.1b): the set number is clamped as a pump's.
    if crate::toggle::on("set-base-pt-clamps") {
        return signed_amount(v, c, t);
    }
    let Value::Expr(e) = v else {
        return delta(v, c, t);
    };
    match &**e {
        Expr::Most(p @ (Prop::Power | Prop::Toughness), set)
            if routine::results::any(set).is_none() =>
        {
            routine::arith::greatest(*p, set, c, t)
        }
        Expr::Add(a, b) if greatest_size(a) || greatest_size(b) => {
            let (a, b) = (set_amount(a, c, t)?, set_amount(b, c, t)?);
            let r = t.reg()?;
            t.lines.push(format!("ADD r{r}, {a}, {b}"));
            Ok(format!("r{r}"))
        }
        _ => delta(v, c, t),
    }
}

/// Whether `v` is the greatest power or toughness among some objects, which may be negative.
fn greatest_size(v: &Value) -> bool {
    matches!(v, Value::Expr(e) if matches!(&**e, Expr::Most(Prop::Power | Prop::Toughness, _)))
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
/// `emit_pump` loads, read as the effect is made (CR 611.2c, 613.4b); `sides`: power, toughness.
pub(super) fn set_base_part(
    regs: Option<(u8, u8)>,
    sides: (bool, bool),
) -> Result<EffectPart, Refusal> {
    let (p, t) = regs.ok_or("engine:effect two X pumps")?;
    let (p, t) = (i16::from(p), i16::from(t));
    // Scoped wrong compile (CR 613.4b): a base size set is added.
    let op = if crate::toggle::on("set-base-pt-is-a-pump") {
        Op::ModPt { p, t }
    } else {
        match sides {
            (true, false) => Op::SetPower(p),
            (false, true) => Op::SetToughness(t),
            _ => Op::SetPt { p, t },
        }
    };
    Ok(EffectPart::new(op, true))
}
