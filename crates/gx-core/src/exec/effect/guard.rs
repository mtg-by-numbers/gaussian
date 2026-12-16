//! What `end_superseded` reads of the other effects on the board before it
//! lets a repeated record replace its older twin (CR 613.7, 613.8c; 06
//! "Layers").
//!
//! Two records of one effect apply in order: the older one, then whatever was
//! stamped after it (a record, or a static whose source came in later), then
//! the newer one. One record applies at the newer place only. The two agree
//! when nothing in a layer the record writes sits between them and nothing
//! older reads what the record adds (a dependency, CR 613.8a, moves the
//! reader after the writer; 613.8c puts it between the two). So the older
//! record stays when another live effect has a part in one of the record's
//! layers and either is newer than the older record or has a scope that may
//! read a characteristic (a filter that is not the source alone).
//!
//! Known gap: a static that is off now (its ability lost, its source in a
//! zone it does not work in, a control change) and comes back later with its
//! older timestamp is not seen here; the replacement is then one a later
//! layer walk could have ordered another way.

use gx_state::event::emit::ce_scope;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone;
use gx_view::ce::part::{Op, Part, Program, layer};

/// Duration `(dur_kind, until)` for a "for as long as" continuous effect on
/// its source (CR 611.2b); `None` when the source's status prevents the
/// duration from starting (gone from the battlefield, or already untapped for
/// `WHILE_TAPPED`).
///
/// `WHILE_COUNTER` needs one scoped object (`lone` is the counter id then):
/// its `until` is the id, and with no counter on the object the record ends at
/// the first check (CR 611.2b, 122.1).
pub(super) fn while_until(
    dur_kind: u8,
    (src, lone): (u32, Option<u8>),
    status: Option<u16>,
) -> Option<(u8, u32)> {
    use gx_state::event::emit::dur;
    if dur_kind == dur::WHILE_COUNTER {
        return lone.map(|id| (dur_kind, u32::from(id)));
    }
    let st = status?;
    if dur_kind == dur::WHILE_TAPPED && st & zone::status::TAPPED == 0 {
        if !gx_state::mutant::on("while-tapped-begins-untapped") {
            return None;
        }
        return Some((dur::INDEFINITE, src));
    }
    Some((dur_kind, src))
}

/// Whether `p` sets a characteristic state independently of prior identical
/// applications (CR 613.7, 613.8c), so a later identical record supersedes it.
pub(super) fn sets_state(p: &Part) -> bool {
    matches!(
        p.op,
        Op::AddTypes
            | Op::SetTypes
            | Op::RemoveTypes
            | Op::AddSubtypes
            | Op::RemoveSubtypes
            | Op::SetSubtypes
            | Op::SetCreatureSubtypes
            | Op::AddColors
            | Op::SetColors
            | Op::AddKeywords
            | Op::RemoveKeywords
            | Op::SetPt
            | Op::SetPower
            | Op::SetToughness
    ) && !p.cda
        && !p.from_regs
}

/// Whether record `o`, newer than the older twin when `newer`, has a part
/// that stands in the way of a replacement: in a layer of `written` (bit
/// `layer`), and either newer or not limited to its own object.
pub(super) fn in_the_way(prog: &dyn Program, o: &CeRecord, newer: bool, written: u16) -> bool {
    (0..gx_view::ce::RECORD_PARTS)
        .map_while(|i| gx_view::ce::part_of(prog, o.routine, o.part.wrapping_add(i)))
        .any(|p| written >> p.layer & 1 != 0 && (newer || !p.filter.self_only))
}

/// Whether record `o` makes an object a copy (layer 1a), whatever object that
/// is: the copy has the copied card's statics (CR 707.2), which
/// [`static_in_the_way`] does not see, as it reads each slot's own card.
pub(super) fn copies(prog: &dyn Program, o: &CeRecord) -> bool {
    (0..gx_view::ce::RECORD_PARTS)
        .map_while(|i| gx_view::ce::part_of(prog, o.routine, o.part.wrapping_add(i)))
        .any(|p| p.layer == layer::L1A)
}

/// Whether a static ability that functions now has a part in a layer of
/// `written` that could read the record's object, `scope` (a slot's object,
/// or a locked set or no scope: any object). A static limited to its own
/// source counts only when the source is that object. Costs one pass over the
/// slots, only when an older twin exists and `has_statics` holds.
pub(super) fn static_in_the_way(
    slots: &[Slot],
    n: usize,
    prog: &dyn Program,
    scope: u32,
    written: u16,
) -> bool {
    if !prog.has_statics() {
        return false;
    }
    let field = zone::battlefield(n);
    let single = scope >= ce_scope::SET + ce_scope::SETS;
    slots.iter().enumerate().any(|(si, s)| {
        s.zone != zone::NONE
            && prog.statics(s.card, s.face).iter().any(|st| {
                // Zones 0 mean the battlefield only (CR 604.5, 604.6); any
                // other statics are taken to work wherever the card is.
                (st.zones != 0 || s.zone == field)
                    && (0..st.parts).any(|i| {
                        gx_view::ce::part_of(prog, st.routine, i).is_some_and(|p| {
                            written >> p.layer & 1 != 0
                                && (!p.filter.self_only || !single || si == scope as u16 as usize)
                        })
                    })
            })
    })
}
