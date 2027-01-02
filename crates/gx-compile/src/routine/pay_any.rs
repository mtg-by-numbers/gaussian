//! `gx-compile::routine::pay_any`: "pay any amount of {R}" as an instruction resolves (CR 107.1b, 118.1, 118.12).
//!
//! A payment whose one cost part is [`CostPart::ManaAnyNumberOfTimes`] is the
//! scaled payment of `routine::pay` ([`PAY_SCALE`], the cost paid once per
//! unit of a count register `rN`) with the count picked by the payer:
//!
//! ```text
//! PAY_COST rK, #(ANY|SCALE|N|j), #F   ask: one pick of a number, 0 up to the most the payer can pay now, into rN
//! LE rK, #1, rN                        paying at all: the number is 1 or more
//! PAY_COST rK, #(16|SCALE|N|j), #F    pay: the cost once per unit of rN, rK back to 0 when it cannot be paid
//! MUL rA, rN, rK                       the amount paid: the units, or 0 when nothing was paid
//! ```
//!
//! The pick is one `OPTION` choice of `0..=most` (never a yes or no per unit),
//! posed by the engine (`gx-core::exec::pay`); paying 0 leaves `rK` at 0, so a
//! reflexive trigger that follows ([`super::reflexive`]) is not put (CR 603.12)
//! and "that much" is `rA`: `Expr::Performed` of the payment, carried to the
//! trigger's row as `ctx.event_n` (`gx_prog::delayed::AMOUNT`).
//!
//! A payment of "one or more" sets [`PAY_SOME`] on the ask: the pick is of
//! `1..=most`, and declining is an answer of its own that leaves `rN` at 0.
//!
//! "Up to three times" is the same with the bound in the ask's bits from [`MOST_SHIFT`] up, and evidence X
//! (CR 701.59a) is the pick of an `{X}` (`line_x`).
//!
//! Refused: another cost part beside it (`engine:pay any amount part`), `{X}`
//! (`engine:pay X`), a hybrid or Phyrexian symbol (`engine:flex pip in
//! resolving payment`).

use super::pay::{entry_pair, scale_by};
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_ir::pay::Pay;

/// The ask op's any-amount bit: the payer picks how many units to pay.
pub const PAY_ANY: u16 = 1 << 12;
/// The ask op's "one or more" bit, beside [`PAY_ANY`] (`gx-core`
/// `exec::pay::PAY_SOME`, CR 107.14, 118.12): 0 is no amount the payer can name.
pub const PAY_SOME: u16 = 1 << 11;

/// Where the ask op holds the most units the payer may pick, 1 to [`MOST`], beside [`PAY_ANY`]; 0 is no bound
/// (`gx-core` `exec::pay::MOST_SHIFT`, CR 603.12a).
pub const MOST_SHIFT: u16 = 1;
/// The greatest such bound.
pub const MOST: u16 = 7;

/// Whether payment `x` has a part of this kind.
pub(super) fn is(x: &Pay) -> bool {
    x.cost.parts.iter().any(|p| {
        matches!(
            p,
            CostPart::ManaAnyNumberOfTimes(_)
                | CostPart::ManaUpToTimes(..)
                | CostPart::ManaChosenX(_)
                | CostPart::CollectEvidenceX
                | CostPart::PayEnergyAnyAmount
                | CostPart::PayEnergyOneOrMore
        )
    })
}

/// Compiles payment `x` of any amount into `t` (the module docs).
pub(super) fn line(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mut most = 0;
    match x.cost.parts.as_slice() {
        [CostPart::ManaAnyNumberOfTimes(m) | CostPart::ManaUpToTimes(m, _)] => {
            if m.x > 0 {
                return Err("engine:pay X".into());
            }
            if !m.flex.is_empty() {
                return Err("engine:flex pip in resolving payment".into());
            }
            if let [CostPart::ManaUpToTimes(_, n)] = x.cost.parts[..] {
                if !(1..=MOST).contains(&u16::from(n)) {
                    return Err("engine:pay several times".into());
                }
                most = u16::from(n) << MOST_SHIFT;
            }
        }
        // CR 107.14: one energy a unit, the same pick of a number.
        [CostPart::PayEnergyAnyAmount | CostPart::PayEnergyOneOrMore] => {}
        // CR 107.3f, 118.12: `{X}` picked as paid, the pick of a number shifted by one (below).
        [CostPart::ManaChosenX(m)] => {
            if m.x == 0 || !m.flex.is_empty() {
                return Err("engine:pay X".into());
            }
            return line_x(x, c, t);
        }
        // CR 701.59a: the same pick of an X, and the cards are picked once it is known.
        [CostPart::CollectEvidenceX] => return line_x(x, c, t),
        _ => return Err("engine:pay any amount part".into()),
    }
    // Test-only wrong compile (`EnergySomeIsAny`): "one or more" asks from 0.
    let some = x.cost.parts == [CostPart::PayEnergyOneOrMore]
        && !crate::toggle::on("energy-one-or-more-is-any-amount");
    let least = if some { PAY_SOME } else { 0 };
    let n = t.reg()?;
    let k = entry_pair(
        x,
        c,
        t,
        scale_by(n)? | PAY_ANY | least | most,
        None,
        |t, k| {
            // Test-only wrong compile (`M1pMana::PayAnyZeroTriggers`): a pick of
            // 0 counts as paid.
            if crate::toggle::on("pay-any-zero-triggers") {
                t.lines.push(format!("LOAD r{k}, #1"));
            } else {
                t.lines.push(format!("LE r{k}, #1, r{n}"));
            }
        },
    )?;
    let a = t.reg()?;
    t.lines.push(format!("MUL r{a}, r{n}, r{k}"));
    t.pay_any = Some((k, a));
    // CR 608.2c: a later instruction of the body reads the number paid.
    let at = t.this_way.at;
    // Test-only wrong compile (`PayAnyPerformedIsFlag`): the amount read later
    // is whether anything was paid, not how much.
    let read = if crate::toggle::on("pay-any-performed-is-flag") {
        k
    } else {
        a
    };
    t.performed.record(at, read);
    Ok(())
}

/// Compiles "you may pay {X}{R}" and "you may collect evidence X" with the X picked as it is paid (CR 107.3f,
/// 118.12) into `t`. The payer's pick `rN` is one more than the X: 0 declines
/// (an X of 0 is a payment of the rest of the cost), so the ops are those of
/// [`line`]; the X is `rN - rK`, 0 when nothing was paid, and a later
/// instruction names it by the payment's number (`Value::Bound`).
fn line_x(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let id = u8::try_from(super::pay::ordinal(t)).map_err(|_| "compile:pay count".to_owned())?;
    let n = t.reg()?;
    let k = entry_pair(x, c, t, scale_by(n)? | PAY_ANY, None, |t, k| {
        t.lines.push(format!("LE r{k}, #1, r{n}"))
    })?;
    let a = t.reg()?;
    // Test-only wrong compile (`PayXOffByOne`): the pick itself is the X.
    if crate::toggle::on("pay-x-off-by-one") {
        t.lines.push(format!("MUL r{a}, r{n}, r{k}"));
    } else {
        t.lines.push(format!("SUB r{a}, r{n}, r{k}"));
    }
    t.pay_any = Some((k, a));
    t.bound_values.push((id, a));
    Ok(())
}
