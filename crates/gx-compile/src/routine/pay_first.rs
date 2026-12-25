//! `gx-compile::routine::pay_first`: a payment any one of several players may make (CR 101.4,
//! 118.12) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PayBy { payer: FirstWilling(seats), pay }` | `FOR_EACH_SEAT rS, #seats, #end`; the payment by the player in `rS` (`pay::line_by`) into `rK`; `JUMP_IF rK, #end`; `NEXT` | 101.4, 118.12 |
//! | `Cond::Paid(n)`, `n` this payment | a copy of `rK`, the last player asked's answer: 1 when somebody paid | 608.2c |
//!
//! The players are asked in turn order from the active player (CR 101.4), one at a time, and
//! nobody is asked once one has paid. The loop's pair of `PAY_COST` ops is one payment of the
//! routine, whoever makes it.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, flow, pay};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::cost::CostPart;
use gx_ir::filter::PlayerRef;
use gx_ir::pay::{Pay, PayBy};
use gx_ir::players::Seats;
use gx_ir::value::Value;
use gx_prog::filter::seats;

/// Compiles the payment `x` offered to each of `who` until one pays.
pub(super) fn line(
    x: &PayBy,
    who: Seats,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if x.must {
        return Err("engine:any player must pay".into());
    }
    let code = match who {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
    };
    let s = t.reg()?;
    let head = flow::hole(t);
    // The seat's register stands for the payer, as in `players::line`.
    let one = PayBy {
        payer: PlayerRef::Target(s),
        pay: own(&x.pay),
        must: false,
    };
    pay::line_by(&one, c, t)?;
    let Some(k) = pay::last(t) else {
        return Err("engine:any player's payment without an ask".into());
    };
    // Wrong compile (scenario mutant, CR 118.12): the next player is asked although one paid.
    let stop = (!crate::toggle::on("first-willing-asks-on")).then(|| flow::hole(t));
    // Wrong compile (scenario mutant, CR 101.4): only the first player is asked.
    if crate::toggle::on("first-willing-asks-one") {
        t.lines.push(format!("JUMP #{}", t.pc() + 2));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(at) = stop {
        flow::fill(t, at, format!("JUMP_IF r{k}, #{end}"));
    }
    flow::fill(t, head, format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"));
    Ok(())
}

/// `x` with the payer's own life total read as the payer's (CR 118.12): the half-life leg
/// counts the life of whoever pays.
fn own(x: &Pay) -> Pay {
    let mut x = x.clone();
    for p in &mut x.cost.parts {
        if let CostPart::PayLife(Value::Expr(e)) = p
            && let Expr::Div(Value::Expr(l), ..) = &mut **e
            && matches!(**l, Expr::Life(PlayerRef::FirstWilling(_)))
        {
            **l = Expr::Life(PlayerRef::You);
        }
    }
    x
}
