//! `gx-core::trigger::subject`: which object an event names (08 "Observe":
//! `subject(E)`; CR 603.2, 400.7, 122.1a, 508.3f, 509.3g).

use gx_state::event::EmitStore;
use gx_state::event::emit::act_kind;
use gx_state::event::emit::kind_of;
use gx_state::event::{Event, EventKind as K, SEAT_NONE};
use gx_state::store::ObjRef;

/// The object a row names (`a` of a zone move, a tap, an attack or block
/// declaration, a spell becoming cast (`CastCommitted`, CR 601.2i), a face
/// change, or an attach/unattach): as it was (phase 2) or the object now in
/// the same slot (phase 4, CR 400.7: a moved object is a new one); 0 for a
/// player event.
pub(super) fn subject_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, back: bool) -> u32 {
    if !names_object(ev) {
        return 0;
    }
    // CR 701.50b, 701.44c, 113.7a: a permanent that left still connived or explored, and an ability is still
    // one of what was sacrificed for it.
    let held = kind_of(ev.kind) == Some(K::Act)
        && matches!(
            ev.cause,
            act_kind::CONNIVED | act_kind::EXPLORED | act_kind::ACTIVATED
        );
    if back || held {
        return ev.a;
    }
    let slot = ev.a as u16;
    g.regions().slots.get(slot as usize).map_or(0, |s| {
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}

/// The object a step entry's pending record names for "that creature" (CR 303.4,
/// 603.2): what its source is attached to, as the row about "the upkeep of
/// enchanted creature's controller" reads it; `0` when the source is attached to
/// nothing live. Only a [`gx_view::trig_index::flags::GROUP`] entry pays for it.
#[cold]
#[inline(never)]
pub(super) fn step_host<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &gx_state::store::d08_triggers::TrigEntry,
) -> u32 {
    // Engine point (CR 303.4, 603.2): the group names the Aura itself, not its host.
    if gx_state::mutant::on("step-group-names-source") {
        return e.source;
    }
    super::attached_of(g.regions().slots, e.source)
}

/// The object an event names, from the row alone (CR 603.2): the object that
/// moved, was tapped, attacked, blocked, became cast, changed face, or
/// attached/unattached; `DamageDealt`'s recipient when it is an object, not a
/// player (CR 120.3). `0` for an event that names a player or no player.
pub(super) fn event_object(ev: &Event) -> u32 {
    match kind_of(ev.kind) {
        Some(K::DamageDealt) if ev.b >= crate::exec::SEAT_LIMIT => ev.b,
        _ if names_object(ev) => ev.a,
        _ => 0,
    }
}

/// Whether `ev` writes the plot mark of a card in exile, "becomes plotted" (CR 702.170a, 702.170d).
pub(super) fn plotted(ev: &Event) -> bool {
    kind_of(ev.kind) == Some(K::LinkSet)
        && ev.b as u16 == crate::marks::link::PLOTTED
        && !gx_state::mutant::on("plotted-not-heard")
}

/// Whether an event's row names an object in `a`.
#[inline]
fn names_object(ev: &Event) -> bool {
    // CR 122.1a: counters on an object name it in `a`; counters on a seat
    // name the seat, not an object.
    if matches!(kind_of(ev.kind), Some(K::AddCounters | K::RemoveCounters)) {
        return ev.a != 0;
    }
    // CR 508.3f, 509.3g: the declaration of blockers names the attacker it
    // counts `a`; the other `Act` actions are seat-only (CR 701.54d, 701.62b).
    if kind_of(ev.kind) == Some(K::Act) {
        // CR 701.62a: a manifested dread names the card it put into the graveyard.
        let card = ev.cause == gx_state::event::emit::act_kind::MANIFEST_DREAD;
        return (card || super::program::declared_cause(ev.cause)) && ev.a != 0;
    }
    if kind_of(ev.kind) == Some(K::LinkSet) {
        return plotted(ev);
    }
    if kind_of(ev.kind) == Some(K::Designate) {
        return ev.seat() == SEAT_NONE && ev.a != 0;
    }
    matches!(
        kind_of(ev.kind),
        Some(
            K::ZoneMove
                | K::Tap
                | K::Untap
                | K::DeclareAttacker
                | K::DeclareBlocker
                | K::PushSpell
                | K::CastCommitted
                | K::CopyStack
                | K::SetFace
                | K::TurnFaceUp
                | K::Unattach
                | K::Attach
                | K::PhaseOut
                | K::PhaseIn
                | K::ControlChange
        )
    )
}
