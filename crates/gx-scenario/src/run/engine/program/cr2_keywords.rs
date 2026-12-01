//! `gx-scenario::run::engine::program::cr2_keywords`: the `keywords` lane's card-table
//! words compiled for the engine. `scales KIND TIMES` becomes the spell's
//! routine: read the quantity, multiply it, then add the difference back
//! (CR 701.10, 701.11): a continuous effect whose part takes its P/T from
//! registers (`from_regs`; 611.2d) for power and toughness, `ADD_COUNTERS` for
//! counters. Mutations (`mutant::cr2_keywords`) set instead of modify, swap
//! the registers, multiply wrongly or clamp negative values.

use super::{Ids, Row, ScenarioProgram, TriggerWord, routine};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_keywords::M;
use gx_state::event::counter::POISON as POISON_ID;
use gx_view::ce::part::{Filter, Op, Part, Rel, layer};
use gx_view::sba_cand::counter::PLUS_ONE;

/// The `keywords` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// `scales` kind codes (`dsl::words::cr2_keywords::kind`).
const POWER: u8 = 0;
const TOUGHNESS: u8 = 1;
const COUNTERS: u8 = 3;
const POISON: u8 = 4;

fn wrong(m: Mutation) -> Option<M> {
    match m {
        Mutation::Cr2Keywords(w) => Some(w),
        _ => None,
    }
}

/// The routine of def `d`'s `scales` word, as `m` reads it.
fn text(kind: u8, times: u8, m: Mutation) -> String {
    let w = wrong(m);
    let by = match w {
        // Doubled quantity, not the difference: the amount is set (7b) or
        // tripled counters added.
        Some(M::PtSetNotModified) | Some(M::CountersAddedTripled) => times,
        Some(M::TripleAsDouble) if times == 3 => 1,
        _ => times - 1,
    };
    if kind >= COUNTERS {
        let (id, tgt) = if kind == POISON {
            (POISON_ID, "r0")
        } else {
            (PLUS_ONE, "r0")
        };
        return format!(
            "COUNT_COUNTERS r1, {tgt}, #{id}; MUL r1, r1, #{by}; \
             ADD_COUNTERS {tgt}, #{id}, r1; RET"
        );
    }
    let zero = match kind {
        POWER => "LOAD r2, #0; ",
        TOUGHNESS => "LOAD r1, #0; ",
        _ => "",
    };
    let clamp = if w == Some(M::ScaledNegativeClamped) {
        "MAX r1, r1, #0; MAX r2, r2, #0; "
    } else {
        ""
    };
    format!(
        "GET r1, r0, #1; GET r2, r0, #2; {zero}{clamp}MUL r1, r1, #{by}; MUL r2, r2, #{by}; \
         ADD_EFFECT #0, r0, #0; RET"
    )
}

/// The `keywords` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    if let Some(s) = d.cr2_keywords.scales.first() {
        row.ops = routine(Some(&text(s.kind, s.times, mutation)))?;
    }
    Ok(())
}

/// The `keywords` lane's links between rows, after every row is built: the
/// continuous effect of each P/T `scales` word.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    let w = wrong(mutation);
    for (i, d) in defs.iter().enumerate() {
        if !d
            .cr2_keywords
            .scales
            .first()
            .is_some_and(|s| s.kind < COUNTERS)
        {
            continue;
        }
        let (lay, op) = if w == Some(M::PtSetNotModified) {
            (layer::L7B, Op::SetPt)
        } else {
            (layer::L7C, Op::ModPt)
        };
        let (pr, tr) = if w == Some(M::PtSwapped) {
            (2, 1)
        } else {
            (1, 2)
        };
        let part = Part {
            layer: lay,
            op,
            arg: 0,
            p: pr,
            t: tr,
            from_regs: true,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: 0,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        };
        p.effects
            .insert((u16::try_from(i + 1).unwrap_or(u16::MAX), 0), part);
    }
    Ok(())
}
