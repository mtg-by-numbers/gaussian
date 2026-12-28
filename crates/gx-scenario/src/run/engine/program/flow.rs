//! `gx-scenario::run::engine::program::flow`: the card-table words `if`,
//! `may` and `intervening` compiled for the engine (docs/hld/16-scenarios.md,
//! "Card table"; CR 608.2c, 608.2d, 603.4), in the shapes
//! `gx-compile::routine::flow` emits.
//!
//! A word wraps the routine its def already has (its `does`, or what another
//! group made), whose jumps move by the ops put before it:
//!
//! - `may`: `CHOOSE_MAY r7, ctx.controller`, `JUMP_IF_NOT r7, #end`, the
//!   routine, `end: RET`;
//! - `if count "F" CMP N`: `COUNT r6, #F`, the compare into `r7`,
//!   `JUMP_IF_NOT r7, #end`, the routine (with its `may`), `end: RET`;
//! - `intervening count "F" CMP N`: the same test, `JUMP_IF r7, #next`,
//!   `RET`, then the routine (603.4: false on resolution, nothing), and the
//!   trigger's [`Cond`] (`Program::trigger_cond`) the same count, tested
//!   when the event occurs; `power "F"` sums the objects' power in a loop
//!   and `life you|that-player` reads a life total (`GET ..., #LIFE`), with
//!   the [`Cond`] of that kind.
//!
//! Each filter takes a `MAX_WORDS` slot after the routine's pool. Under the
//! `mutant::flow` engines the shape is wrong: `IfIgnored` drops the jump,
//! `MayForced` the question, `InterveningOnResolveOnly` the trigger's
//! condition and `InterveningOnEventOnly` the routine's test.

use super::super::mutant::Mutation;
use super::words::{self, Ids};
use super::{ScenarioProgram, TRIGGER_ROUTINES};
use crate::dsl::{CountWords, Def, Owner, RoutineFlow, Where};
use gx_prog::filter::{Filter, MAX_WORDS, cmp};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Slot, assemble};
use gx_prog::spell::{Cond, cond};
use gx_view::ce::part::zone_bit;

/// The register a test leaves 1 or 0 in, and the count's.
const TEST: &str = "r7";
const COUNT: &str = "r6";

/// The counted filter of `w`, on the battlefield, or in its own zone
/// (`in-hand`) for a `that-player` count.
fn filter(w: &CountWords, ids: &mut Ids, m: Mutation) -> Result<Filter, String> {
    let ws: Vec<&Where> = w.filter.wheres.iter().collect();
    let zone = if m.cr61_count_any_zone() {
        0
    } else if w.kind == cond::EVENT_COUNT && w.filter.zone != 0 {
        w.filter.zone
    } else {
        zone_bit::BATTLEFIELD
    };
    words::filter(w.filter.types, &ws, zone, ids, m)
}

/// Appends `f` to `pool` in a slot of its own; its first word's index.
fn put(pool: &mut Vec<u32>, f: &Filter) -> usize {
    let at = pool.len();
    pool.resize(at + MAX_WORDS, 0);
    if let Some(tail) = pool.get_mut(at..) {
        f.encode(tail);
    }
    at
}

/// The lines that leave in [`COUNT`] what `w` measures (its `kind`): the
/// number of objects passing the filter at `k`, their total power (CR
/// 208.1), a life total (CR 119.1), the controller's or the event's seat's,
/// or the event's own count (CR 509.3e, the pending row's amount).
fn measure(w: &CountWords, k: usize) -> Vec<String> {
    use gx_prog::filter::prop;
    match w.kind {
        cond::LIFE => vec![format!("GET {COUNT}, ctx.controller, #{}", prop::LIFE)],
        cond::EVENT_LIFE => vec![format!("GET {COUNT}, ctx.event_a, #{}", prop::LIFE)],
        // CR 509.3e: the event's count rides in the trigger's amount
        // (`ctx.event_n`), so the resolution-time test reads the same number.
        cond::EVENT_N => vec![format!("LOAD {COUNT}, ctx.event_n")],
        // CR 702.112a, 603.4: the source's designation, read again on resolution.
        cond::RENOWNED => vec![format!("GET {COUNT}, ctx.self, #{}", prop::RENOWNED)],
        // The objects at `k` the event's seat owns: a loop from line 1 to
        // its `NEXT` at line 5 adding 1 for each (CR 108.3).
        cond::EVENT_COUNT => vec![
            format!("LOAD {COUNT}, #0"),
            format!("FOR_EACH_OBJ r5, #{k}, #6"),
            format!("GET r4, r5, #{}", prop::OWNER),
            "EQ r4, r4, ctx.event_a".into(),
            format!("ADD {COUNT}, {COUNT}, r4"),
            "NEXT #1".into(),
        ],
        // A loop from line 1 to its `NEXT` at line 4: it sits first in the
        // routine (an intervening "if" wraps everything else).
        cond::SUM_POWER_AT_LEAST => vec![
            format!("LOAD {COUNT}, #0"),
            format!("FOR_EACH_OBJ r5, #{k}, #5"),
            format!("GET r4, r5, #{}", prop::POWER),
            format!("ADD {COUNT}, {COUNT}, r4"),
            "NEXT #1".into(),
        ],
        _ => vec![format!("COUNT {COUNT}, #{k}")],
    }
}

/// The lines that leave 1 in [`TEST`] when the count of the filter at `k`
/// compares with `n` by `c`.
fn test(k: usize, c: u8, n: i16) -> Result<Vec<String>, String> {
    let n = u16::try_from(n).map_err(|_| "a flow count compares with 0 or more")?;
    let (name, x, y) = match c {
        cmp::LT => ("LT", COUNT.to_owned(), format!("#{n}")),
        cmp::LE => ("LE", COUNT.to_owned(), format!("#{n}")),
        cmp::GT => ("LT", format!("#{n}"), COUNT.to_owned()),
        cmp::GE => ("LE", format!("#{n}"), COUNT.to_owned()),
        cmp::EQ => ("EQ", COUNT.to_owned(), format!("#{n}")),
        _ => ("NE", COUNT.to_owned(), format!("#{n}")),
    };
    Ok(vec![
        format!("COUNT {COUNT}, #{k}"),
        format!("{name} {TEST}, {x}, {y}"),
    ])
}

/// [`test`] of what `w` measures ([`measure`]).
fn test_of(w: &CountWords, k: usize) -> Result<Vec<String>, String> {
    let mut lines = measure(w, k);
    lines.extend(test(k, w.cmp, w.n)?.into_iter().skip(1));
    Ok(lines)
}

/// `lines` assembled, then `body` with each pc operand moved past them,
/// then `tail` assembled at the end.
fn wrap(lines: &[String], body: &[Op], tail: &[&str]) -> Result<Vec<Op>, String> {
    let asm = |t: &str| -> Result<Vec<Op>, String> {
        if t.is_empty() {
            return Ok(Vec::new());
        }
        let mut ops = vec![Op::ZERO; t.lines().count() + 1];
        let n = assemble(t, &mut ops).map_err(|e| format!("flow: {e:?}"))?;
        ops.truncate(n);
        Ok(ops)
    };
    let mut out = asm(&lines.join("\n"))?;
    let by = u16::try_from(out.len()).map_err(|_| "flow: routine too long")?;
    for op in body {
        let mut i = Instr::decode(*op).map_err(|e| format!("flow: {e:?}"))?;
        let slots = i.op.info().slots;
        for (a, s) in i.args.iter_mut().zip(slots) {
            if let (Arg::Imm(v), Slot::Pc | Slot::Other) = (*a, s) {
                *a = Arg::Imm(v + by);
            }
        }
        out.push(i.encode().map_err(|e| format!("flow: {e:?}"))?);
    }
    out.extend(asm(&tail.join("\n"))?);
    Ok(out)
}

/// The routine `ops` (with its pool `pool`) under `f`'s words, as `m`
/// reads them, and the trigger-time condition of its `intervening`.
fn compile(
    f: &RoutineFlow,
    ops: &[Op],
    pool: &mut Vec<u32>,
    ids: &mut Ids,
    m: Mutation,
) -> Result<(Vec<Op>, Cond), String> {
    // The body without its zero terminator; `end` is the op after it.
    let body = ops.strip_suffix(&[Op::ZERO]).unwrap_or(ops);
    let mut cur = body.to_vec();
    let len = |v: &[Op], k: usize| u16::try_from(v.len() + k).unwrap_or(u16::MAX);
    if f.may && m != Mutation::MayForced {
        let end = len(&cur, 2);
        let head = [
            format!("CHOOSE_MAY {TEST}, ctx.controller"),
            format!("JUMP_IF_NOT {TEST}, #{end}"),
        ];
        cur = wrap(&head, &cur, &["RET"])?;
    }
    if let Some(w) = &f.cond {
        let k = put(pool, &filter(w, ids, m)?);
        let mut head = test(k, w.cmp, w.n)?;
        if m != Mutation::IfIgnored {
            let end = len(&cur, head.len() + 1);
            head.push(format!("JUMP_IF_NOT {TEST}, #{end}"));
        }
        cur = wrap(&head, &cur, &["RET"])?;
    }
    let mut at_event = Cond::NONE;
    if let Some(w) = &f.intervening {
        let fl = filter(w, ids, m)?;
        let k = put(pool, &fl);
        // A step window, attacked-player count, or cast-event zone is a fact of
        // the event, never tested again (CR 601.2a, 603.4, 508.3a).
        if m != Mutation::InterveningOnEventOnly
            && !matches!(
                w.kind,
                cond::STEP | cond::DEFENDER_COUNT | cond::EVENT_CAST_FROM
            )
        {
            let mut head = test_of(w, k)?;
            let next = head.len() + 2;
            head.push(format!("JUMP_IF {TEST}, #{next}"));
            head.push("RET".into());
            cur = wrap(&head, &cur, &[])?;
        }
        if m != Mutation::InterveningOnResolveOnly {
            // At the event the seat is the filter's "you": the count of
            // `that-player` keeps only what it owns (CR 603.4).
            let fl = if w.kind == cond::EVENT_COUNT {
                let mut own = w.clone();
                own.filter.wheres.push(Where::YouOwn);
                filter(&own, ids, m)?
            } else {
                fl
            };
            at_event = Cond {
                kind: m.intervening_kind(w.kind),
                filter: fl,
                cmp: w.cmp,
                value: w.n,
            };
        }
    }
    cur.push(Op::ZERO);
    Ok((cur, at_event))
}

/// Compiles every def's flow words into its rows, and records each
/// trigger's condition by routine.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    m: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        for (owner, f) in &d.flow.list {
            let Some(row) = p.rows.get_mut(i) else {
                continue;
            };
            let e = |e: String| (i, e);
            match *owner {
                Owner::Spell => {
                    let (ops, _) = compile(f, &row.ops, &mut row.consts, ids, m).map_err(e)?;
                    row.ops = ops;
                    row.regs = row.regs & 0xf0 | 8;
                }
                Owner::Triggered(j) => {
                    let t = row
                        .triggers
                        .get_mut(j)
                        .ok_or((i, format!("no triggered ability {j}")))?;
                    let (ops, c) = compile(f, &t.ops, &mut t.consts, ids, m).map_err(e)?;
                    t.ops = ops;
                    t.regs = t.regs & 0xf0 | 8;
                    let r = u16::try_from(i * super::ABILITIES + j)
                        .ok()
                        .and_then(|k| TRIGGER_ROUTINES.checked_add(k))
                        .ok_or((i, "too many triggered abilities".to_owned()))?;
                    if c.kind != cond::NONE {
                        p.conds.insert(r, c);
                    }
                }
                Owner::Activated(_) => {
                    return Err((i, "flow words on an activated ability are not built".into()));
                }
            }
        }
    }
    Ok(())
}
