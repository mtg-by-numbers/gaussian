//! `Expr::Excess(i, of)`: the excess damage effect `i` dealt (CR 120.10, 608.2c).
//!
//! The engine keeps the excess damage dealt to each permanent this turn (`GET` of
//! `prop::EXCESS`, `gx_core::replace::excess`). It is read before and after the instruction, of
//! the target it names or of every permanent together, and the rise is what was dealt this way:
//!
//! ```text
//! GET rE, <target or ctx.controller>, #EXCESS
//! <effect i>
//! GET rV, <the same>, #EXCESS
//! SUB rE, rV, rE
//! ```

use super::Refusal;
use super::{Text, targets};
use gx_ir::effect::Body;
use gx_prog::filter::prop;

/// An effect index and the target it reads, `None` for every permanent.
pub(super) type Key = (u8, Option<u8>);

/// The excess damage a body reads.
#[derive(Default)]
pub(super) struct Excess {
    /// What the body reads, once each.
    reads: Vec<Key>,
    /// The register that holds each read taken so far.
    pub(super) held: Vec<(Key, u8)>,
}

impl Excess {
    /// The reads of `b`'s effects.
    pub(super) fn new(b: &Body) -> Excess {
        Excess {
            reads: targets::excess_reads(&b.effects),
            held: Vec::new(),
        }
    }
}

/// One `GET` of what `of` was dealt this turn into register `r`.
fn get(of: Option<u8>, r: u8, t: &mut Text<'_>) {
    // Wrong compile (CR 120.10): what the instruction dealt to any other object counts too.
    let of = of.filter(|_| !crate::toggle::on("excess-of-every-object"));
    let from = of.map_or_else(|| "ctx.controller".to_owned(), |i| format!("r{i}"));
    t.lines.push(format!("GET r{r}, {from}, #{}", prop::EXCESS));
}

/// Before effect `i`: what each target its excess is read of was dealt already.
pub(super) fn before(i: usize, t: &mut Text<'_>) -> Result<(), Refusal> {
    for key in t.excess.reads.clone() {
        if usize::from(key.0) == i {
            let r = t.reg()?;
            get(key.1, r, t);
            t.excess.held.push((key, r));
        }
    }
    Ok(())
}

/// After effect `i`: the rise.
pub(super) fn after(i: usize, t: &mut Text<'_>) -> Result<(), Refusal> {
    for (key, r) in t.excess.held.clone() {
        if usize::from(key.0) == i {
            let v = t.reg()?;
            get(key.1, v, t);
            // Wrong compile (CR 608.2c): an earlier resolution of the turn counts too.
            let keeps = crate::toggle::on("excess-of-the-whole-turn");
            let line = match keeps {
                true => format!("SUB r{r}, r{v}, #0"),
                false => format!("SUB r{r}, r{v}, r{r}"),
            };
            t.lines.push(line);
        }
    }
    Ok(())
}

/// The register holding the excess damage of `key`, whose effect came before.
pub(super) fn read(key: Key, t: &Text<'_>) -> Result<String, Refusal> {
    let held = t.excess.held.iter().find(|h| h.0 == key);
    held.map(|h| format!("r{}", h.1))
        .ok_or_else(|| "compile:excess damage".into())
}

/// The register of the one reading of excess damage taken so far, for a trigger that is put with it.
pub(super) fn only(t: &Text<'_>) -> Result<u8, Refusal> {
    match t.excess.held[..] {
        [(_, r)] => Ok(r),
        _ => Err("compile:reflexive reads outer".into()),
    }
}
