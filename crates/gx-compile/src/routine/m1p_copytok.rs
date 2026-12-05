//! `gx-compile::routine::m1p_copytok`: the M1P-6 lane's compile path, token
//! copies of an object (CR 707.2, 701.7a, 111.2).
//!
//! | count | ops |
//! |---|---|
//! | 1 | `CREATE_TOKEN_COPY rD, of, who` |
//! | 2 to [`UNROLL`] | `BATCH_OPEN`, that many `CREATE_TOKEN_COPY`, `BATCH_CLOSE` |
//! | more, X, count or expr | evaluate count, then `BATCH_OPEN`, countdown loop on `rN` (`LE` against 0, CR 107.1b), `BATCH_CLOSE` |
//!
//! `CREATE_TOKEN_COPY` (`gx-core::exec::faces`) reads the object's copiable
//! values from `chars` while it is live and from its held last-known
//! information once it has left (CR 608.2h, 707.2); a stale object makes no
//! token. Inside an enclosing simultaneous batch the pair is omitted, as
//! `routine::tokens` does.

use crate::filter::Refusal;
use crate::routine::{Compiled, Text, amount, guards::resolve_obj, player};
use gx_ir::tokens::CopyTokens;
use gx_ir::value::Value;

/// Fixed counts up to this are unrolled; past it, a loop.
const UNROLL: u16 = crate::routine::tokens::UNROLL;

/// The M1P-6 lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p copytok not built".into())
}

/// Compiles `Effect::CreateTokenCopies`.
pub(crate) fn line(k: &CopyTokens, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let fixed = match &k.count {
        Value::Fixed(n) => Some(u16::try_from(*n).map_err(|_| "compile:negative amount")?),
        _ => None,
    };
    // Scoped wrong compile (CR 701.7a): one token whatever the count.
    let fixed = if crate::toggle::on("token-copy-made-once") {
        Some(1)
    } else {
        fixed
    };
    if fixed == Some(0) {
        return Ok(());
    }
    let from = match fixed {
        Some(n) if n <= UNROLL => None,
        _ => Some(amount(&k.count, c, t)?),
    };
    let of = resolve_obj(k.of, t)?;
    let who = player(&k.who, t)?;
    let d = match t.token_dest {
        Some(d) => d,
        None => {
            let d = t.reg()?;
            t.token_dest = Some(d);
            d
        }
    };
    let op = format!("CREATE_TOKEN_COPY r{d}, {of}, {who}");
    let alone = t.batched;
    let open = |t: &mut Text<'_>, s: &str| {
        if !alone {
            t.lines.push(s.into());
        }
    };
    match fixed {
        Some(1) => t.lines.push(op),
        Some(n) if n <= UNROLL => {
            open(t, "BATCH_OPEN");
            for _ in 0..n {
                t.lines.push(op.clone());
            }
            open(t, "BATCH_CLOSE");
        }
        _ => {
            let from = from.unwrap_or_else(|| "#0".to_owned());
            let left = t.reg()?;
            let done = t.reg()?;
            open(t, "BATCH_OPEN");
            t.lines.push(format!("LOAD r{left}, {from}"));
            let head = t.pc();
            t.lines.push(format!("LE r{done}, r{left}, #0"));
            t.lines.push(format!("JUMP_IF r{done}, #{}", head + 5));
            t.lines.push(op);
            t.lines.push(format!("SUB r{left}, r{left}, #1"));
            t.lines.push(format!("JUMP #{head}"));
            open(t, "BATCH_CLOSE");
        }
    }
    Ok(())
}
