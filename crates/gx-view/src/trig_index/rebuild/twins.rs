//! `gx-view::trig_index::rebuild::twins`: the further entries of a trigger row that
//! hears more than one event kind (CR 603.10c, 603.10d, 601.2a).
//!
//! An index entry has one kind, the bucket it is in, so such a row is listed
//! once for each kind; `gx-core::trigger::program` tests the event against
//! the one row all of them name.

use super::super::zone_classes;
use super::Build;
use crate::derive::DeriveError;
use gx_prog::spell::{On, Trigger, seat};
use gx_state::event::EventKind;
use gx_state::store::d08_triggers::TrigEntry;

/// The entry that hears a permanent of a "when you lose control of" row leave
/// the battlefield, and its zone-move classes (CR 603.10d): an object in any
/// other zone has no controller (CR 109.4), so its controller loses control of
/// it as it leaves. `None` for a row that names who gains control, which nobody
/// does here, or one that names no player who loses it.
fn control_loss(t: &Trigger<'_>, e: &TrigEntry) -> Option<(TrigEntry, u16)> {
    if t.on != On::ControlChange
        || t.seat & seat::TO_MASK != 0
        || t.seat & seat::RELATION == seat::ANY
        // Engine point (CR 603.10d): wrong, only a change of controller is heard.
        || gx_state::mutant::on("control-loss-hears-only-changes")
    {
        return None;
    }
    let twin = TrigEntry {
        kind: EventKind::ZoneMove as u8,
        ..*e
    };
    Some((twin, zone_classes(On::Leave)))
}

/// Adds row `t`'s own entry `e`, of classes `zq`, and its [`control_loss`] twin: for a printed or
/// granted row of the slot `at`, or a delayed one (`None`).
pub(super) fn add_row(
    b: &mut Build<'_>,
    t: &Trigger<'_>,
    e: &TrigEntry,
    zq: u16,
    at: Option<usize>,
) -> Result<(), DeriveError> {
    b.add(e, zq, at)?;
    match control_loss(t, e) {
        Some((x, zq)) => b.add(&x, zq, at),
        None => Ok(()),
    }
}

/// Adds the further entries of a printed row `t`, whose own entry is `e`.
pub(super) fn add(
    b: &mut Build<'_>,
    t: &Trigger<'_>,
    e: &TrigEntry,
    si: usize,
) -> Result<(), DeriveError> {
    let kinds: &[EventKind] = match t.on {
        // CR 603.10c: "whenever this becomes unattached" also fires on
        // battlefield unattaching (`Unattach`) and host-change `Attach`.
        // Engine point (CR 603.10c): wrong, only leaving the battlefield is heard.
        On::Unattached if !gx_state::mutant::on("unattach-heard-only-on-leave") => {
            &[EventKind::Unattach, EventKind::Attach]
        }
        // CR 601.2a: a card cast from a graveyard leaves it as it is put on the stack,
        // before a cost is paid, so a source that is then sacrificed for the cast still
        // heard it (603.2). `gx-core`'s subject test keeps only a move out of a graveyard.
        // Engine point (CR 601.2a, 603.2): wrong, it is heard when the cast is finished.
        On::LeaveGraveyard if gx_state::mutant::on("card-cast-leaves-graveyard-at-the-end") => {
            &[EventKind::CastCommitted]
        }
        On::LeaveGraveyard => &[EventKind::PushSpell],
        _ => &[],
    };
    for &k in kinds {
        let x = TrigEntry {
            kind: k as u8,
            ..*e
        };
        b.add(&x, 0, Some(si))?;
    }
    Ok(())
}
