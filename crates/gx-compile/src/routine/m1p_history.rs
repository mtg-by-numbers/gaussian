//! `gx-compile::routine::m1p_history`: the M1P-5c lane's compile path
//! (CR 102.2, 120.3a, 500.4).
//!
//! | IR | Ops |
//! |---|---|
//! | `Cond::OpponentHistory(h, op, n)` | the number `n`, then `FOR_EACH_SEAT` over the opponents: `GET_TALLY` of `h` for the seat, the comparison with `n`, `MAX` into the result (1 when some opponent passes, else 0) |
//!
//! The seat loop walks only opponents still in the game (CR 800.4a), so a
//! departed opponent's tally is never read. The tally is the seat's own
//! `history` row, which the damage fold writes (`gx_state::event::tally`).
//! Every other tally refuses by name until a lane reads it.

use crate::filter::Refusal;
use crate::routine::{Compiled, Text, amount, players};
use gx_ir::arith::History;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::seats;
use gx_prog::spell::tally;

/// The lane's refusal: a tally no compile path reads yet.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p history not built".into())
}

/// The id of the seat's tally `h`.
fn id(h: History) -> Result<u16, Refusal> {
    match h {
        History::DamageTaken => Ok(tally::DAMAGE_TAKEN),
        _ => not_built(),
    }
}

/// The register holding 1 when some opponent of the controller still in the
/// game has a tally `h` that compares with `n` as `op` says, else 0
/// (CR 102.2, 500.4).
pub(in crate::routine) fn opponent(
    h: History,
    op: Cmp,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let tally = id(h)?;
    // Test-only wrong compiles (docs/hld/16-scenarios.md, "Oracle faces").
    let strict = crate::toggle::on("opponent-history-strict") && op == Cmp::Ge;
    let every = crate::toggle::on("opponent-history-every");
    let op = if strict { Cmp::Gt } else { op };
    let bound = amount(n, c, t)?;
    // Only the result stays taken (a routine has eight registers).
    let acc = t.reg()?;
    let mark = t.next;
    let (s, k) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #{}", u8::from(every)));
    let head = players::open(t);
    t.lines.push(format!("GET_TALLY r{k}, r{s}, #{tally}"));
    let (name, x, y) = match op {
        Cmp::Lt => ("LT", format!("r{k}"), bound),
        Cmp::Le => ("LE", format!("r{k}"), bound),
        Cmp::Gt => ("LT", bound, format!("r{k}")),
        Cmp::Ge => ("LE", bound, format!("r{k}")),
        Cmp::Eq => ("EQ", format!("r{k}"), bound),
        Cmp::Ne => ("NE", format!("r{k}"), bound),
    };
    t.lines.push(format!("{name} r{k}, {x}, {y}"));
    let fold = if every { "MIN" } else { "MAX" };
    t.lines.push(format!("{fold} r{acc}, r{acc}, r{k}"));
    players::close(
        head,
        |e| format!("FOR_EACH_SEAT r{s}, #{}, #{e}", seats::OPPONENTS),
        t,
    );
    t.next = mark;
    Ok(format!("r{acc}"))
}
