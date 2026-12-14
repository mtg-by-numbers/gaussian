//! `gx-core::trigger::program::keyword`: subject matching for keyword-action
//! trigger events (`BecomesMonstrous`, `Connives`; CR 701.37a, 701.50b, 701.50f).

use gx_prog::spell::On;
use gx_state::event::{EmitStore, Event, SEAT_NONE, designation};
use gx_state::store::d06_layers::ChEntry;
use gx_view::chars;
use gx_view::derive::View;

/// Whether a `Designate` row is a permanent becoming monstrous (CR 701.37a).
pub(super) fn monstrous_ok(on: On, ev: &Event) -> bool {
    on == On::BecomesMonstrous
        && ev.seat() == SEAT_NONE
        && (ev.c() & 0xff) as u8 == designation::MONSTROUS
        && !gx_state::mutant::on("becomes-monstrous-dropped")
}

/// The `act_kind` cause a seat-only `Act` trigger row waits for, if any.
pub(super) fn seat_act_cause(on: On) -> Option<u8> {
    use gx_state::event::emit::act_kind;
    match on {
        On::ManifestDread => Some(act_kind::MANIFEST_DREAD),
        On::RingTempts => Some(act_kind::RING_TEMPTS),
        On::CommitsCrime => Some(act_kind::CRIME),
        _ => None,
    }
}

/// Characteristics of a trigger's subject: live `chars`, or held LKI when a
/// permanent left the battlefield before conniving (CR 701.50b).
pub(super) fn subject_chars<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    on: On,
    si: Option<usize>,
    obj: u32,
) -> Option<ChEntry> {
    if let Some(ch) = si.and_then(|si| chars::get(v, si)) {
        return Some(ch);
    }
    if on == On::Connives && !gx_state::mutant::on("connive-trigger-needs-live-permanent") {
        return crate::act::lki::held_lki(g, None, obj);
    }
    None
}
