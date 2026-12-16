//! `gx-compile::routine::operand`: a routine filter's computed right sides
//! (CR 608.2h: "the answer is determined only once, when the effect is
//! applied"). Each compare against a value that is not a constant is
//! computed into a register before the op, with the routine's own `amount`,
//! and the filter's operand names that register
//! ([`crate::filter::compile_regs`]); the engine copies the registers into
//! the filter context when the op runs.

use gx_ir::filter::Filter;
use gx_ir::value::Value;
use gx_prog::filter::MAX_OPERANDS;

use super::{Compiled, Text, amount};
use crate::filter::{self, Refusal};

const NUMBER: &str = "engine:filter number";

/// The distinct values `f` compares against that are neither constants nor
/// the announced X, in first-seen order.
fn dynamic(f: &Filter, out: &mut Vec<Value>, x: bool) {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().for_each(|f| dynamic(f, out, x)),
        Filter::Not(f) => dynamic(f, out, x),
        Filter::Compare(_, _, v)
            if !matches!(v, Value::Fixed(_)) && (x || *v != Value::X) && !out.contains(v) =>
        {
            out.push(v.clone());
        }
        _ => {}
    }
}

/// The register an [`amount`] result names. Only a number a routine register
/// holds can be copied into the filter context: `ctx.x` here is a paid
/// object's number (CR 400.7j; the carrier is not built), anything else
/// that is not a register (a constant) is refused by name; `ctx.event_n` is copied into one by the caller.
fn register(a: &str) -> Result<u8, Refusal> {
    if a == "ctx.x" {
        return Err("compile:paid object filter operand".into());
    }
    a.strip_prefix('r')
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| NUMBER.into())
}

/// A placeholder for `f`'s filter words in [`Compiled::words`], after the ops
/// that compute its right sides into registers (at most two distinct ones; a
/// third keeps `engine:filter number`).
pub(crate) fn filter_ref_regs(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    filter_ref_regs_with(c, f, t, None)
}

/// [`filter_ref_regs`] for a routine whose X is the number in `ctx.x` and not
/// the one on the stack object: a triggered ability's own X (CR 107.3m) is not
/// kept there, so a compare against X reads a register holding it.
pub(crate) fn filter_ref_regs_x(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    filter_ref_regs_in(
        c,
        f,
        t,
        None,
        !crate::toggle::on("trigger-filter-reads-stack-x"),
    )
}

/// [`filter_ref_regs`] with one number already in register `shared.1`: a
/// compare against `shared.0` names that register, so the filter and the
/// op that computed it read one number (CR 608.2h).
pub(crate) fn filter_ref_regs_with(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
    shared: Option<(&Value, u8)>,
) -> Result<String, Refusal> {
    filter_ref_regs_in(c, f, t, shared, false)
}

/// [`filter_ref_regs`] for an `Effect::Meld`'s set, where a name is the partner's.
pub(crate) fn filter_ref_partner(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let pf = filter::compile_partner(f, t.st)?;
    Ok(super::place_filter(c, &pf))
}

fn filter_ref_regs_in(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
    shared: Option<(&Value, u8)>,
    x: bool,
) -> Result<String, Refusal> {
    let mut values = Vec::new();
    dynamic(f, &mut values, x);
    if values.len() > MAX_OPERANDS {
        return Err(NUMBER.into());
    }
    let mut regs = Vec::with_capacity(values.len());
    for v in values {
        let r = match shared {
            Some((s, r)) if *s == v => r,
            _ if x && v == Value::X => {
                c.x = true;
                let r = t.reg()?;
                t.lines.push(format!("ADD r{r}, ctx.x, #0"));
                r
            }
            _ => {
                let a = amount(&v, c, t)?;
                // CR 608.2h: the trigger's event amount (a damage group's
                // sum) is read once, copied into a register the filter names.
                if a == "ctx.event_n" {
                    let r = t.reg()?;
                    t.lines.push(format!("ADD r{r}, ctx.event_n, #0"));
                    r
                } else {
                    register(&a)?
                }
            }
        };
        regs.push((v, r));
    }
    let pf = filter::compile_regs(f, t.st, &regs)?;
    Ok(super::place_filter(c, &pf))
}

/// Packs `(min, max, mode)` into `c.words` and emits `ADD r{k}, {seat}, k@F{off}` for `CHOOSE_OBJS`.
pub(crate) fn emit_choose_objs_word(
    k: u8,
    seat: &str,
    min: u8,
    max: u8,
    mode: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) {
    c.words.push(gx_prog::op::choose_objs::pack(min, max, mode));
    t.lines
        .push(format!("ADD r{k}, {seat}, k@F{}", c.words.len() - 1));
}

/// Packs `(min, max, mode)` into `c.words` and emits `ADD r{k}, {seat}, k@F{off}` for `CHOOSE_HAND`.
pub(crate) fn emit_choose_hand_word(
    k: u8,
    seat: &str,
    min: u8,
    max: u8,
    mode: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) {
    c.words.push(gx_prog::op::choose_hand::pack(min, max, mode));
    t.lines
        .push(format!("ADD r{k}, {seat}, k@F{}", c.words.len() - 1));
}
