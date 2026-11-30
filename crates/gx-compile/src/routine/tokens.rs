//! `gx-compile::routine::tokens`: "create N tokens" as `CREATE_TOKEN` ops
//! (CR 111.1, 111.2, 701.7a).
//!
//! The token's card is the immediate `#J`: a placeholder, the index of this
//! effect among the routine's token-making effects, which the program
//! replaces with the card id of the token face it serves when it links the
//! routine (`crate::tokens`). Every token of one effect
//! is created in one batch (D4, 608.2c), owned and controlled by the
//! player the effect names (CR 111.2):
//!
//! | count | ops |
//! |---|---|
//! | 1 | `CREATE_TOKEN rD, #J, who` |
//! | 2 to [`UNROLL`] | `BATCH_OPEN`, that many `CREATE_TOKEN`, `BATCH_CLOSE` |
//! | more, or X | `BATCH_OPEN`, a loop counting `rN` down to 0, `BATCH_CLOSE` |
//!
//! A count of objects refuses (`engine:token count`).

use super::{Compiled, Text, player};
use crate::filter::Refusal;
use gx_ir::tokens::CreateTokens;
use gx_ir::value::Value;

/// Fixed counts up to this are unrolled; past it, a loop.
pub const UNROLL: u16 = 4;

/// The token-making effects already compiled into this routine: one
/// `CREATE_TOKEN` placeholder per effect.
fn made(t: &Text<'_>) -> usize {
    let mut ks: Vec<&str> = t
        .lines
        .iter()
        .filter_map(|l| l.strip_prefix("CREATE_TOKEN "))
        .filter_map(|l| l.split(", ").nth(1))
        .collect();
    ks.sort_unstable();
    ks.dedup();
    ks.len()
}

/// Compiles one token-making effect.
pub(super) fn line(k: &CreateTokens, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let count = match &k.count {
        Value::Fixed(n) => Some(u16::try_from(*n).map_err(|_| "compile:negative amount")?),
        Value::X => {
            c.x = true;
            None
        }
        Value::Count(_) | Value::Expr(_) => return Err("engine:token count".into()),
    };
    if count == Some(0) {
        return Ok(());
    }
    let j = made(t);
    let who = player(&k.who, t)?;
    let d = t.reg()?;
    let op = format!("CREATE_TOKEN r{d}, #{j}, {who}");
    match count {
        Some(1) => t.lines.push(op),
        Some(n) if n <= UNROLL => {
            t.lines.push("BATCH_OPEN".into());
            for _ in 0..n {
                t.lines.push(op.clone());
            }
            t.lines.push("BATCH_CLOSE".into());
        }
        n => {
            let left = t.reg()?;
            let done = t.reg()?;
            let from = n.map_or_else(|| "ctx.x".to_owned(), |n| format!("#{n}"));
            t.lines.push("BATCH_OPEN".into());
            t.lines.push(format!("LOAD r{left}, {from}"));
            let head = t.pc();
            t.lines.push(format!("EQ r{done}, r{left}, #0"));
            let exit = head + 5;
            t.lines.push(format!("JUMP_IF r{done}, #{exit}"));
            t.lines.push(op);
            t.lines.push(format!("SUB r{left}, r{left}, #1"));
            t.lines.push(format!("JUMP #{head}"));
            t.lines.push("BATCH_CLOSE".into());
        }
    }
    Ok(())
}
