//! `gx-core::trigger::program::created`: CR 111.2, 603.2, 603.2c, 608.3f,
//! 707.10f token-creation trigger matching.

use super::{Seen, slot_of};
use crate::act::entering::create_owner;
use gx_prog::spell::On;
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{Cause, status};

#[inline]
fn is_create(ev: &Event) -> bool {
    ev.event_kind() == Some(K::ZoneMove)
        && ev.cause == Cause::Create as u8
        && ev.flags() & CREATE_TOKEN != 0
}

/// Whether `at` is a token creation (`Cause::Create` + `CREATE_TOKEN`,
/// CR 111.2, 603.2); a resolved spell copy is not created (CR 608.3f, 707.10f).
#[cold]
#[inline(never)]
pub(super) fn ok<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> bool {
    if is_create(at.ev) {
        let own = create_owner(at.ev);
        return !(gx_state::mutant::on("creates-token-trigger-once-per-batch")
            && at
                .later()
                .iter()
                .any(|l| is_create(l) && create_owner(l) == own));
    }
    at.ev.event_kind() == Some(K::ZoneMove)
        && at.ev.cause == Cause::Resolve as u8
        && gx_state::mutant::on("creates-token-trigger-hears-spell-copies")
        && slot_of(g, at.subject)
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| {
                s.status & (status::TOKEN | status::COPY) == status::TOKEN | status::COPY
            })
}

/// Creator seat of a token creation row (CR 111.2).
pub(super) fn creator(ev: &Event, ctl_of: u8, ctl: u8) -> u8 {
    if gx_state::mutant::on("creates-token-trigger-any-player") {
        ctl
    } else if ev.cause == Cause::Create as u8 {
        create_owner(ev)
    } else {
        ctl_of
    }
}

/// Engine point (CR 603.2): skips the token filter on `On::CreatesToken`.
pub(super) fn ignores_filter(on: On) -> bool {
    on == On::CreatesToken && gx_state::mutant::on("creates-token-trigger-ignores-filter")
}
