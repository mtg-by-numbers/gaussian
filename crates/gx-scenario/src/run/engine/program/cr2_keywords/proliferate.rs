//! `gx-scenario::run::engine::program::cr2_keywords::proliferate`: the
//! hand-written routine of the `proliferate` word (CR 701.34, 701.34a). It is
//! not compiled from IR: that waits for a proliferate node in `gx-ir`, a
//! routine in `gx-compile::keyword`, and a multi-pick choice op (`CHOOSE_OBJS`
//! / `CHOOSE_SEAT` or a mixed permanent-and-player pick).
//!
//! 1. Walk every permanent on the battlefield (`FOR_EACH_OBJ` over filter `#0`,
//!    all battlefield permanents); skip any with no counters, ask `CHOOSE_MAY`
//!    for each that has a counter, and collect chosen permanents in `s0`.
//! 2. Walk every live seat (`FOR_EACH_SEAT`); skip any with no counters, ask
//!    `CHOOSE_MAY` for each that has a counter, and record chosen seats in a
//!    bitmask in `r7`.
//! 3. In one `BATCH_OPEN`..`BATCH_CLOSE`, add one counter of each kind already
//!    present to each chosen permanent (`s0`) and each chosen seat (`r7`).
//!
//! The mutations (`mutant::cr2_keywords`) add only the first kind found per
//! permanent/player (`ProliferateOnlyOneKind`) or ignore declining a choice
//! (`ProliferateUnchosenToo`).

use crate::run::engine::mutant::cr2_keywords::M;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::counter::{ENERGY, POISON, RAD};
use gx_view::sba_cand::counter::{DEFENSE, LOYALTY, MINUS_ONE, PLUS_ONE};
use std::collections::BTreeMap;

/// The most ops a proliferate routine may hold.
const OPS: usize = 128;

/// Permanent counter kinds checked on each battlefield permanent.
const OBJ_COUNTERS: &[u8] = &[PLUS_ONE, MINUS_ONE, LOYALTY, DEFENSE];

/// Player counter kinds checked on each live seat.
const SEAT_COUNTERS: &[u8] = &[POISON, RAD, ENERGY];

/// Emits ops computing `r2 = 2 ^ r0` (clobbers `r3`).
fn push_pow2(out: &mut Vec<String>, tag: &str) {
    out.push("LOAD r2, #1".into());
    out.push("LOAD r3, r0".into());
    out.push(format!(":p{tag} JUMP_IF_NOT r3, @pe{tag}"));
    out.push("MUL r2, r2, #2".into());
    out.push("SUB r3, r3, #1".into());
    out.push(format!("JUMP @p{tag}"));
    out.push(format!(":pe{tag}"));
}

/// Emits the permanent-selection loop into set register `s0`.
fn choose_objects(out: &mut Vec<String>, m: Option<M>) {
    out.push("SET_OP s0, s0, #0".into());
    out.push(":o_loop FOR_EACH_OBJ r0, #0, @o_end".into());
    out.push("LOAD r2, #0".into());
    for &id in OBJ_COUNTERS {
        out.push(format!("COUNT_COUNTERS r1, r0, #{id}"));
        out.push("ADD r2, r2, r1".into());
    }
    out.push("JUMP_IF_NOT r2, @o_next".into());
    out.push("CHOOSE_MAY r5, ctx.controller".into());
    if m != Some(M::ProliferateUnchosenToo) {
        out.push("JUMP_IF_NOT r5, @o_next".into());
    }
    out.push("SET_ADD s0, r0, #0".into());
    out.push(":o_next NEXT @o_loop".into());
    out.push(":o_end".into());
}

/// Emits the seat-selection loop into seat bitmask `r7`.
fn choose_seats(out: &mut Vec<String>, m: Option<M>) {
    out.push("LOAD r7, #0".into());
    out.push(":s_loop FOR_EACH_SEAT r0, #0, @s_end".into());
    out.push("LOAD r2, #0".into());
    for &id in SEAT_COUNTERS {
        out.push(format!("COUNT_COUNTERS r1, r0, #{id}"));
        out.push("ADD r2, r2, r1".into());
    }
    out.push("JUMP_IF_NOT r2, @s_next".into());
    out.push("CHOOSE_MAY r5, ctx.controller".into());
    if m != Some(M::ProliferateUnchosenToo) {
        out.push("JUMP_IF_NOT r5, @s_next".into());
    }
    push_pow2(out, "1");
    out.push("ADD r7, r7, r2".into());
    out.push(":s_next NEXT @s_loop".into());
    out.push(":s_end".into());
}

/// Emits the per-kind counter-addition loop over chosen permanents `s0`.
fn add_objects(out: &mut Vec<String>, m: Option<M>) {
    out.push(":ao_loop FOR_EACH_IN r0, s0, @ao_end".into());
    for (i, &id) in OBJ_COUNTERS.iter().enumerate() {
        out.push(format!("COUNT_COUNTERS r1, r0, #{id}"));
        out.push(format!("JUMP_IF_NOT r1, @ao_k{i}"));
        out.push(format!("ADD_COUNTERS r0, #{id}, #1"));
        if m == Some(M::ProliferateOnlyOneKind) {
            out.push("JUMP @ao_next".into());
        }
        out.push(format!(":ao_k{i}"));
    }
    out.push(":ao_next NEXT @ao_loop".into());
    out.push(":ao_end".into());
}

/// Emits the per-kind counter-addition loop over chosen seats in `r7`.
fn add_seats(out: &mut Vec<String>, m: Option<M>) {
    out.push(":as_loop FOR_EACH_SEAT r0, #0, @as_end".into());
    push_pow2(out, "2");
    out.push("DIV r4, r7, r2".into());
    out.push("DIV r5, r4, #2".into());
    out.push("MUL r5, r5, #2".into());
    out.push("SUB r4, r4, r5".into());
    out.push("JUMP_IF_NOT r4, @as_next".into());
    for (i, &id) in SEAT_COUNTERS.iter().enumerate() {
        out.push(format!("COUNT_COUNTERS r1, r0, #{id}"));
        out.push(format!("JUMP_IF_NOT r1, @as_k{i}"));
        out.push(format!("ADD_COUNTERS r0, #{id}, #1"));
        if m == Some(M::ProliferateOnlyOneKind) {
            out.push("JUMP @as_next".into());
        }
        out.push(format!(":as_k{i}"));
    }
    out.push(":as_next NEXT @as_loop".into());
    out.push(":as_end".into());
}

/// Resolves `:label` definitions and `@label` operands into numeric op indices.
fn resolve_labels(src: &[String]) -> Result<String, String> {
    let mut at = BTreeMap::new();
    let mut n = 0usize;
    for l in src {
        if let Some(rest) = l.strip_prefix(':') {
            let name = rest.split_whitespace().next().unwrap_or("");
            at.insert(name.to_string(), n);
            if rest.split_once(' ').is_some() {
                n += 1;
            }
        } else {
            n += 1;
        }
    }
    let mut text = String::new();
    for l in src {
        let l = l
            .strip_prefix(':')
            .map_or(l.as_str(), |r| r.split_once(' ').map_or("", |(_, op)| op));
        if l.is_empty() {
            continue;
        }
        for (i, w) in l.split(' ').enumerate() {
            if i > 0 {
                text.push(' ');
            }
            match w.trim_end_matches(',').strip_prefix('@') {
                Some(name) => {
                    let to = at
                        .get(name)
                        .ok_or_else(|| format!("proliferate: label {name:?}"))?;
                    text.push_str(&format!("#{to}"));
                }
                None => text.push_str(w),
            }
        }
        text.push('\n');
    }
    Ok(text)
}

/// Builds and assembles the proliferate routine under mutation `m`.
pub(super) fn build(m: Option<M>) -> Result<Vec<Op>, String> {
    let mut src = Vec::new();
    choose_objects(&mut src, m);
    choose_seats(&mut src, m);
    src.push("BATCH_OPEN".into());
    add_objects(&mut src, m);
    add_seats(&mut src, m);
    src.push("BATCH_CLOSE".into());
    let text = resolve_labels(&src)?;
    let mut ops = vec![Op::ZERO; OPS];
    let n = assemble(&text, &mut ops).map_err(|e| format!("proliferate: {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}
