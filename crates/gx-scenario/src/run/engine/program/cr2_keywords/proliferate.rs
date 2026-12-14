//! `gx-scenario::run::engine::program::cr2_keywords::proliferate`: the
//! hand-written routine of the `proliferate` word (CR 701.34, 701.34a). The
//! compiled routine is `gx_compile::routine::proliferate`; this hand-written one
//! keeps the mutants.
//!
//! 1. One `CHOOSE_OBJS r7, #0, ctx.controller`: the caster picks any number of
//!    the permanents (any controller) and players that have a counter in one
//!    choice. The permanents land in `s0`, the seats as a `1 << seat` mask in
//!    `r7`.
//! 2. In one `BATCH_OPEN`..`BATCH_CLOSE`, add one counter of each kind already
//!    present to each chosen permanent (`s0`) and each chosen seat (`r7`).
//!
//! The mutations (`mutant::cr2_keywords`) add only the first kind found per
//! permanent/player (`ProliferateOnlyOneKind`), add to every one that has a
//! counter whatever was chosen (`ProliferateUnchosenToo`), or skip the chosen
//! players (`ProliferateSkipsPlayers`).

use crate::run::engine::mutant::cr2_keywords::M;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::counter::{ENERGY, POISON, RAD};
use gx_view::sba_cand::counter::{DEFENSE, LORE, LOYALTY, MINUS_ONE, PLUS_ONE};
use std::collections::BTreeMap;

/// The most ops a proliferate routine may hold.
const OPS: usize = 128;

/// Permanent counter kinds checked on each battlefield permanent.
const OBJ_COUNTERS: &[u8] = &[PLUS_ONE, MINUS_ONE, LOYALTY, DEFENSE, LORE];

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

/// Emits the one choice of permanents (into `s0`) and seats (mask `r7`).
fn choose(out: &mut Vec<String>, m: Option<M>, word_idx: usize) {
    out.push("SET_OP s0, s0, #0".into());
    out.push(format!("ADD r6, ctx.controller, k{word_idx}"));
    out.push("CHOOSE_OBJS r7, #0, r6".into());
    if m == Some(M::ProliferateUnchosenToo) {
        // Every seat counts as chosen; `add_objects` walks every permanent.
        out.push("LOAD r7, #255".into());
    }
}

/// Emits the per-kind counter-addition loop over chosen permanents `s0`.
fn add_objects(out: &mut Vec<String>, m: Option<M>) {
    if m == Some(M::ProliferateUnchosenToo) {
        out.push(":ao_loop FOR_EACH_OBJ r0, #0, @ao_end".into());
    } else {
        out.push(":ao_loop FOR_EACH_IN r0, s0, @ao_end".into());
    }
    if m != Some(M::ProliferateOnlyOneKind) {
        // CR 701.34a: id 0 is one counter of every kind the permanent holds.
        out.push("ADD_COUNTERS r0, #0, #1".into());
        out.push(":ao_next NEXT @ao_loop".into());
        out.push(":ao_end".into());
        return;
    }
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
    if m != Some(M::ProliferateOnlyOneKind) {
        out.push("ADD_COUNTERS r0, #0, #1".into());
        out.push(":as_next NEXT @as_loop".into());
        out.push(":as_end".into());
        return;
    }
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
pub(super) fn build(m: Option<M>, word_idx: usize) -> Result<Vec<Op>, String> {
    let mut src = Vec::new();
    choose(&mut src, m, word_idx);
    src.push("BATCH_OPEN".into());
    add_objects(&mut src, m);
    if m != Some(M::ProliferateSkipsPlayers) {
        add_seats(&mut src, m);
    }
    src.push("BATCH_CLOSE".into());
    let text = resolve_labels(&src)?;
    let mut ops = vec![Op::ZERO; OPS];
    let n = assemble(&text, &mut ops).map_err(|e| format!("proliferate: {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}
