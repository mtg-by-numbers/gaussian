//! `gx-compile::routine::operand`: a routine filter's computed right sides
//! (CR 608.2h: "the answer is determined only once, when the effect is
//! applied"). Each compare against a value that is not a constant is
//! computed into a register before the op, with the routine's own `arith::compared`,
//! and the filter's operand names that register
//! ([`crate::filter::compile_regs`]); the engine copies the registers into
//! the filter context when the op runs.

use gx_ir::filter::{Filter, Prop};
use gx_ir::value::Value;
use gx_prog::filter::MAX_OPERANDS;

use super::{Compiled, Text};
use crate::filter::{self, Refusal};

const NUMBER: &str = "engine:filter number";

/// The distinct values `f` compares against that are neither constants nor
/// the announced X, in first-seen order, each with the characteristic it is compared with.
fn dynamic(f: &Filter, out: &mut Vec<(Prop, Value)>, x: bool) {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().for_each(|f| dynamic(f, out, x)),
        Filter::Not(f) => dynamic(f, out, x),
        Filter::Compare(p, _, v)
            if !matches!(v, Value::Fixed(_))
                && (x || *v != Value::X)
                && !out.iter().any(|(_, o)| o == v) =>
        {
            out.push((*p, v.clone()));
        }
        _ => {}
    }
}

/// The register an [`super::amount`] result names. Only a number a routine register
/// holds can be copied into the filter context: anything else (a constant) is refused by name.
fn register(a: &str) -> Result<u8, Refusal> {
    a.strip_prefix('r')
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| NUMBER.into())
}

/// The one way a routine names a filter: a placeholder for `f`'s words in
/// [`Compiled::words`], after the ops that compute its right sides into registers
/// (at most two distinct ones; a third keeps `engine:filter number`).
pub(crate) fn filter_ref(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    filter_ref_regs_with(c, f, t, None)
}

/// [`filter_ref`] with one number already in register `shared.1`: a
/// compare against `shared.0` names that register, so the filter and the
/// op that computed it read one number (CR 608.2h).
pub(crate) fn filter_ref_regs_with(
    c: &mut Compiled,
    f: &Filter,
    t: &mut Text<'_>,
    shared: Option<(&Value, u8)>,
) -> Result<String, Refusal> {
    filter_ref_regs_in(
        c,
        f,
        t,
        shared,
        t.trigger && !crate::toggle::on("trigger-filter-reads-stack-x"),
    )
}

/// [`filter_ref`] for an `Effect::Meld`'s set, where a name is the partner's.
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
    for (p, v) in values {
        let r = match shared {
            Some((s, r)) if *s == v => r,
            _ if x && v == Value::X => {
                c.x = true;
                let r = t.reg()?;
                t.lines.push(format!("ADD r{r}, ctx.x, #0"));
                r
            }
            _ => {
                let a = super::arith::compared(p, &v, c, t)?;
                // CR 608.2h: the trigger's event amount (a damage group's sum) is read once, copied
                // into a register the filter names; so is the number of an object a cost took
                // (CR 400.7j), which the payment wrote.
                if a.starts_with("ctx.") {
                    let r = t.reg()?;
                    // Test-only wrong compile (CR 400.7j): the object the cost took had 0 of it.
                    let paid = a != "ctx.event_n" && crate::toggle::on("paid-operand-is-none");
                    t.lines.push(if paid {
                        format!("LOAD r{r}, #0")
                    } else {
                        format!("ADD r{r}, {a}, #0")
                    });
                    r
                } else {
                    register(&a)?
                }
            }
        };
        regs.push((v, r));
    }
    let held = match filter::held(f)? {
        Some(o @ gx_ir::filter::ObjRef::Paid(_)) if !t.trigger => {
            let r = t.reg()?;
            t.lines.push(format!("ADD r{r}, ctx.event_a, #0"));
            c.regs = c.regs.max(t.next);
            Some((o, r))
        }
        Some(o) => Some((o, register(&super::resolve_obj(o, t)?)?)),
        None => None,
    };
    let pf = filter::compile_regs(f, t.st, &regs, held)?;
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

/// Loads a `SEARCH` look-choice counts word into `r{k}`: an immediate when it fits in 16 bits,
/// else a 32-bit constant word (`search_look::ENTER` / `KEEP_IF_EMPTY`).
pub(in crate::routine) fn emit_search_look_counts(
    k: u8,
    word: u32,
    c: &mut Compiled,
    t: &mut Text<'_>,
) {
    if let Ok(imm) = u16::try_from(word) {
        t.lines.push(format!("LOAD r{k}, #{imm}"));
    } else {
        c.words.push(word);
        t.lines.push(format!("LOAD r{k}, k@F{}", c.words.len() - 1));
    }
}
