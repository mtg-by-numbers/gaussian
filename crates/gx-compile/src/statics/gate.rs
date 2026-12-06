//! `gx-compile::statics::gate`: "as long as you control a [filter]" (CR
//! 611.3a, 109.4), a static gated on a count of permanents its controller
//! controls that pass a whole filter (`StaticCond::ControlsWhere`).
//!
//! The row keeps the `CONTROLS_AT_LEAST` code with an empty type mask, and the
//! compiled filter rides beside it ([`super::StaticRow::cond_filter`]): the
//! layer walk counts the battlefield permanents the static's controller
//! controls that pass it, so every dependency and refresh path the card-type
//! count takes serves this count too.
//!
//! The count is taken as the walk applies the static. That is the final
//! answer only when every characteristic the filter reads is final by then
//! (CR 613.1, 613.8): the gated static's parts must all sit in layer 6 or
//! later, and the filter may read card types, subtypes, colours, the
//! controller, the source ("another") and what the slot's base holds (a
//! token), never abilities, power, toughness, status, counters or a mark. A
//! gated static that writes a layer the filter reads (control, text, types,
//! colours) refuses `engine:static controls where layer`, and a filter past
//! those reads `engine:static controls where reads`.

use super::{Op, PartRow};
use crate::filter::{Refusal, Site, Subtypes};
use gx_ir::filter::Filter;
use gx_prog::op::spec::chars_field::{self as cf, FieldMask};
use gx_prog::op::spec::facet as f;

/// The characteristics a gate filter may read: final after layer 5.
const CHARS: FieldMask =
    cf::CHARS_TYPES | cf::CHARS_SUBTYPES | cf::CHARS_COPY | cf::CHARS_COLORS | cf::CHARS_CONTROLLER;

/// Whether `op` applies in layer 6 or later (CR 613.1f, 613.4).
fn late(op: Op) -> bool {
    !matches!(
        op,
        Op::Control
            | Op::AddTypes(_)
            | Op::SetTypes(_)
            | Op::AddColors(_)
            | Op::SetColors(_)
            | Op::AddSubtypes(_)
            | Op::AddChosenType
            | Op::SetCreatureTypes(_)
            | Op::Copy { .. }
    )
}

/// The compiled gate filter of a `ControlsWhere` static whose parts are
/// `parts`, or its refusal (CR 611.3a, 109.4, 613.8).
pub(super) fn filter(
    filter: &Filter,
    parts: &[PartRow],
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    if !parts.iter().all(|p| late(p.op)) {
        return Err("engine:static controls where layer".into());
    }
    let pf = crate::filter::compile_with(filter, Site::Static, st, 0)?;
    let reads_ok = pf.chars_reads & !CHARS == 0
        && pf.self_reads & !(f::ZONE | f::CHARS_BASE) == 0
        && pf.ctx_reads & !(f::ZONE | f::CONTROLLER) == 0
        && !pf.reads_mark()
        && !pf.reads_chosen()
        && !pf.reads_counters();
    if !reads_ok {
        return Err("engine:static controls where reads".into());
    }
    Ok(pf)
}
