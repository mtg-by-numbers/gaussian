//! `gx-core::trigger::host`: step, draw and life rows about the object a
//! source is attached to: "the upkeep of enchanted creature's controller" (CR
//! 303.4, 301.5, 603.2) and "enchanted player" (CR 303.4, 701.3a), a player
//! host (`gx_state::event::emit::host_seat`).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::event_seat;
use gx_prog::spell::seat;
use gx_state::event::EmitStore;
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

/// The controller of the object `source` is attached to now (CR 303.4,
/// 301.5): its layer-2 controller from `chars` (CR 613.1b); `None` when
/// `source` is attached to nothing live.
#[cold]
#[inline(never)]
pub(super) fn host_controller<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    source: u32,
) -> Option<u8> {
    let slots = &*g.regions().slots;
    let host = super::attached_of(slots, source);
    let si = (host != 0)
        .then(|| gx_state::store::resolve(slots, gx_state::store::ObjRef::from_u32(host)))
        .flatten()?;
    chars::get(&d.view(), usize::from(si)).map(|c| c.controller())
}

/// Whether a step row's `seat` names a player by the source: the object it is attached to
/// ([`seat::HOST_CONTROLLER`], [`seat::HOST_PLAYER`]) or its choice ([`seat::CHOSEN_PLAYER`]).
pub(super) fn hosted(seat: u8) -> bool {
    seat == seat::HOST_CONTROLLER || seat == seat::HOST_PLAYER || seat == seat::CHOSEN_PLAYER
}

/// Whether the event `ev` is about the player a hosted row names: the
/// controller of the object the source is attached to (CR 303.4, 301.5), or
/// the player it is attached to (CR 303.4, 701.3a), or the player it chose (CR 607.2d).
pub(super) fn ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    e: &TrigEntry,
    ev: &gx_state::event::Event,
    (seat, ctl): (u8, u8),
) -> bool {
    let at = event_seat(g, ev);
    if seat == seat::HOST_CONTROLLER {
        return host_controller(g, d, e.source) == Some(at);
    }
    if seat == seat::CHOSEN_PLAYER {
        return crate::chosen::seat_of(g, 0, e.source) == Some(at);
    }
    enchanted(g, e.source, (at, ctl))
}

/// Whether the Aura `source`, controlled by `ctl`, is attached to player `s` (CR 303.4, 701.3a).
pub(crate) fn enchanted<G: EmitStore + ?Sized>(g: &mut G, source: u32, (s, ctl): (u8, u8)) -> bool {
    // Engine point (CR 303.4): wrong, the Aura's controller.
    if gx_state::mutant::on("enchanted-player-is-controller") {
        return s == ctl;
    }
    enchanted_seat(g, source) == Some(s)
}

/// The seat the Aura `source` is attached to now (CR 303.4, 701.3a); `None`
/// when `source` is gone or attached to no player.
#[cold]
#[inline(never)]
pub(super) fn enchanted_seat<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> Option<u8> {
    let slots = &*g.regions().slots;
    let si = gx_state::store::resolve(slots, gx_state::store::ObjRef::from_u32(source))?;
    gx_state::event::emit::host_seat(slots.get(usize::from(si))?.attached)
}

/// Whether the `DeclareAttacker` event at `at` attacks the player `e`'s source
/// is attached to (CR 508.3b, 303.4, 701.3a): a seat target, never a planeswalker
/// or a battle (CR 508.1b).
pub(super) fn attacked_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    e: &TrigEntry,
    at: &super::Seen<'_>,
) -> bool {
    // Engine point (CR 508.3b): wrong, an attack on any player.
    if gx_state::mutant::on("curse-attack-any-player") {
        return true;
    }
    let Some(super::attack::Defender::Seat(s)) = super::attack::defender_of(g, d, at) else {
        return false;
    };
    enchanted_seat(g, e.source) == Some(s)
}
