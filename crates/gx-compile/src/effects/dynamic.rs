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
            Change::PumpExpr { power, toughness } if own_size_times(power, toughness) => {
                return Err("compile:multiplied size below 0".into());
            }
            Change::PumpExpr {
                power,
                toughness: Value::Fixed(0),
            } if doubles_group(power, &x.on) => {
                return Err("compile:doubled size below 0".into());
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

/// Whether a pump adds the same multiple of one object's power and of its toughness, the form
/// in which tripling a size reaches here (CR 701.10b, 701.11b). [`signed_amount`] clamps each
/// at 0, but a tripled negative power goes further below 0 (CR 701.10c, 701.11c): refused by
/// this fault until the number keeps its sign (issue 7664), whatever registers are free.
fn own_size_times(power: &Value, toughness: &Value) -> bool {
    use gx_ir::filter::Prop;
    let times = |v: &Value| match v {
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(k), Value::Expr(of))
            | Expr::Mul(Value::Expr(of), Value::Fixed(k))
                if *k > 0 =>
            {
                Some((*k, (**of).clone()))
            }
            _ => None,
        },
        _ => None,
    };
    matches!((times(power), times(toughness)),
        (Some((j, Expr::Of(Prop::Power, a))), Some((k, Expr::Of(Prop::Toughness, b))))
            if j == k && a == b)
}

/// Whether a set's total power is added to that same set and its toughness left alone, the form in
/// which "double its power" about the event's objects reaches here. [`signed_amount`] stops at 0,
/// but a doubled negative power goes further below 0 (CR 701.10b, 701.10c): refused by this fault
/// until the number keeps its sign (issue 7664).
fn doubles_group(power: &Value, on: &gx_ir::effect::Recipient) -> bool {
    use gx_ir::effect::Recipient;
    matches!((power, on), (Value::Expr(e), Recipient::Objects(set))
        if matches!(&**e, Expr::Sum(gx_ir::filter::Prop::Power, of) if *of == *set))
}

/// Whether an activated ability of `c` adds one object's power to that same object and leaves its
/// toughness alone, the one form in which both "double its power" and "+X/+0, where X is its power"
/// reach here. The two differ on a power below 0 (CR 107.1b, 701.10c), and the card data does not
/// yet say which one the card means (issue 7664).
pub(crate) fn may_double_power(c: &gx_ir::card::Card) -> bool {
    use gx_ir::effect::{Effect, Recipient};
    use gx_ir::filter::{ObjRef, Prop};
    let doubles = |x: &Continuous| {
        x.changes.iter().any(|ch| {
            matches!((ch, &x.on),
                (Change::PumpExpr { power: Value::Expr(e), toughness: Value::Fixed(0) }, Recipient::Target(i))
                    if matches!(&**e, Expr::Of(Prop::Power, ObjRef::Target(k)) if k == i))
        })
    };
    c.abilities.iter().any(|a| {
        matches!(a, gx_ir::ability::Ability::Activated { body, .. }
            if body.effects.iter().any(|e| matches!(e, Effect::Continuous(x) if doubles(x))))
    })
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
