//! `gx-compile::routine::flow::prime`: "if you control a prime number of lands" (CR 107.1), asked by
//! the ops every condition has, so a trigger row runs them too (`layout::tested`, CR 603.4). No list
//! of primes: each number from 2 on is tried until its square is above the one asked about.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".
//!
//! ```text
//! LOAD d, #2 ; LE b, d, n ; LOAD d, #2 ; JUMP_IF_NOT b, end   0 and 1 are not prime
//! head: MUL m, d, d ; LT b, n, m ; JUMP_IF b, end        nothing divided it: b is 1
//! step: NE b, m, n ; JUMP_IF_NOT b, end                  a multiple of d: b is 0
//!       ADD m, m, d ; LE b, m, n ; JUMP_IF b, step
//!       ADD d, d, #1 ; JUMP head
//! ```

use super::{fill, hole};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::value::Value;

/// The register that is 1 when `n` is prime, else 0.
pub(super) fn test(n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let n = crate::routine::amount(n, c, t)?;
    let (d, m, b) = (t.reg()?, t.reg()?, t.reg()?);
    // Wrong compile (scenario mutant): 1 is prime too.
    let least = 2 - u8::from(crate::toggle::on("one-is-a-prime-number"));
    t.lines.push(format!("LOAD r{d}, #{least}"));
    t.lines.push(format!("LE r{b}, r{d}, {n}"));
    t.lines.push(format!("LOAD r{d}, #2"));
    let small = hole(t);
    let head = t.pc();
    t.lines.push(format!("MUL r{m}, r{d}, r{d}"));
    t.lines.push(format!("LT r{b}, {n}, r{m}"));
    let prime = hole(t);
    let step = t.pc();
    t.lines.push(format!("NE r{b}, r{m}, {n}"));
    let divided = hole(t);
    t.lines.push(format!("ADD r{m}, r{m}, r{d}"));
    t.lines.push(format!("LE r{b}, r{m}, {n}"));
    t.lines.push(format!("JUMP_IF r{b}, #{step}"));
    t.lines.push(format!("ADD r{d}, r{d}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    fill(t, small, format!("JUMP_IF_NOT r{b}, #{end}"));
    fill(t, prime, format!("JUMP_IF r{b}, #{end}"));
    fill(t, divided, format!("JUMP_IF_NOT r{b}, #{end}"));
    Ok(format!("r{b}"))
}
