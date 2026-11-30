//! The subject test of a program trigger row for damage dealt (CR 603.2, 120.1, 510.2).
//!
//! A stub: [`matches`] is false, so no row listens to damage. The w11-dmgtrig
//! brief fills this file alone: it reads the `DamageDealt` row's source,
//! recipient and amount from `at`, and the row's filter and relations.
//! No program row has `On::Damage` yet, so nothing reaches it.
//!
//! Cost: none; it runs only for an entry in the damage bucket.

use super::Seen;
use gx_state::event::EmitStore;
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::derive::{Buffer, Program, Source};

/// Whether program row `t` of entry `e` matches the damage event at `at`,
/// for a trigger controlled by `ctl`: false yet.
pub(super) fn matches<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let _ = (g, d, prog, t, e, at, ctl);
    false
}
