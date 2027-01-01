//! Player subject carried on a pending trigger row (D-M5; CR 603.2, 120.3,
//! 603.10a; [08-triggers.md](../../../../docs/hld/08-triggers.md)).

use super::{Match, event_object, group};
use crate::exec::SEAT_LIMIT;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::trig_index::{filter, flags};

/// Bits 0 to 3 of `Pending.reserve`: the event's player subject as `seat + 1`,
/// or `0` for none (D-M5, `08-pending.toml`).
///
/// A player event names the seat in its own row (`Draw`, `GainLife`,
/// `LoseLife`, a step's `StepBegin`, an `Act`); an object event names the
/// controller the object had at the event (CR 603.10a, 608.2h), which the
/// caller reads as `obj_ctl` ([`event_controller`]); "one or more attack a
/// player" names the player attacked (CR 508.3b). Only a batch entry (but an attack declaration, whose attacker names it) names
/// no player: it fires once for the whole batch (CR 603.2c), so it writes `0`.
#[inline]
pub(super) fn subject_byte(e: &TrigEntry, ev: &Event, x: &Match, obj_ctl: u8) -> u16 {
    // Engine point `batch-attack-names-no-player` (CR 603.2, 508.3a; wrong): a
    // batched attack row names no player, so its body reads seat 0.
    if x.ctl & group::BATCH_CONT != 0
        || (e.flags & flags::BATCH != 0
            && (ev.kind != K::DeclareAttacker as u8
                || gx_state::mutant::on("batch-attack-names-no-player")))
    {
        return 0;
    }
    // CR 508.3b: a per-player attack row's leader names the player attacked
    // (`attack::member_key`); every other attack row carries 0.
    if ev.kind == K::DeclareAttacker as u8 && x.amount != 0 {
        return x.amount;
    }
    // The common row: a `ZoneMove` whose subject no compiled body names (the
    // caller read no controller for it).
    if obj_ctl == SEAT_NONE && ev.kind == K::ZoneMove as u8 {
        return 0;
    }
    subject_byte_slow(ev, obj_ctl)
}

#[cold]
#[inline(never)]
fn subject_byte_slow(ev: &Event, obj_ctl: u8) -> u16 {
    match ev.event_kind() {
        Some(
            K::Draw | K::GainLife | K::LoseLife | K::StepBegin | K::Act | K::Shuffle | K::Chance,
        ) => seat_byte(ev.seat()),
        // CR 726.2, 603.2: a player designation (monarch, initiative) names its seat in `ev.seat()`.
        Some(K::Designate) if ev.seat() != SEAT_NONE => seat_byte(ev.seat()),
        // CR 603.9, 603.2: a player leaving the game is named in `ev.b`'s seat mask.
        Some(K::SeatLeaves) if ev.b != 0 => seat_byte(ev.b.trailing_zeros() as u8),
        // Engine point `damage-event-player-is-source` (CR 702.115a, 603.2;
        // wrong): "that player" is the damage source's controller, not the
        // player dealt the damage.
        Some(K::DamageDealt)
            if ev.b < SEAT_LIMIT && !gx_state::mutant::on("damage-event-player-is-source") =>
        {
            seat_byte(u8::try_from(ev.b).unwrap_or(SEAT_NONE))
        }
        // An object event: the player the event named is its controller then.
        Some(_) => seat_byte(obj_ctl),
        None => 0,
    }
}

/// The seat of the player an object event names, for a row whose body may
/// read it: only a compiled body has a `ctx.event_a` register to read
/// (CR 603.2), so a stub row writes none and pays nothing here.
#[inline]
pub(super) fn event_controller<D: Buffer + ?Sized>(
    d: &D,
    e: &TrigEntry,
    ev: &Event,
    subject: u32,
) -> u8 {
    if e.subject_filter & filter::PROGRAM == 0 {
        return SEAT_NONE;
    }
    object_controller(d, ev, subject)
}

/// The controller the object had at the event (CR 603.10a look-back, 608.2h),
/// read from `chars` — the pre-batch view in phases 2 and 3, the live one in
/// phase 4. [`SEAT_NONE`] for an event that names a player, or an object whose
/// entry is gone.
#[cold]
#[inline(never)]
fn object_controller<D: Buffer + ?Sized>(d: &D, ev: &Event, subject: u32) -> u8 {
    let obj = if ev.kind == K::ZoneMove as u8 && subject != 0 {
        subject
    } else {
        event_object(ev)
    };
    if obj == 0 {
        return SEAT_NONE;
    }
    let si = usize::from(ObjRef::from_u32(obj).slot);
    chars::controller_at(&d.view(), si).unwrap_or(SEAT_NONE)
}

/// The seat of the player a departed subject's event named (CR 603.10a,
/// 608.2h): the trigger's subject LKI row (`cast_x`, D17) carries the
/// controller the object had when it left. `None` for a live or absent
/// subject, whose seat rides in `REF_SEAT`, or a spell or activated
/// ability, whose `cast_x` is an X.
pub(crate) fn departed_seat<G: EmitStore + ?Sized>(g: &mut G, si: Option<usize>) -> Option<u32> {
    use gx_state::event::push_ability::ACTIVATED;

    let s = g.regions().slots.get(si?)?;
    let host_row = gx_state::event::emit::ability_host_row(s).is_some();
    if s.stack_source == 0 || s.cast_flags & ACTIVATED != 0 || host_row {
        return None;
    }
    let row = usize::from(s.cast_x.checked_sub(1)?);
    let r = g.regions();
    if gx_state::zone::bit(r.lki_free, row) {
        return None;
    }
    r.lki.get(row).map(|l| u32::from(l.controller()))
}

/// The seat the stack object at slot `si` refers to (`REF_SEAT`, D-ARCH1): the
/// player its triggering event named, `None` when the facts word holds none.
pub(crate) fn ref_seat<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<u32> {
    let w = *g.regions().facts.get(si)?;
    let v = gx_state::facts::get(w, gx_state::facts::REF_SEAT) as u32;
    v.checked_sub(1)
}

/// The player seat a resolving triggered ability reads into `ctx.event_a`
/// (D-M5; CR 603.2, 603.10a): `REF_SEAT`, else the controller of its departed
/// subject's LKI row.
pub(crate) fn resolving_seat<G: EmitStore + ?Sized>(g: &mut G, si: Option<usize>) -> Option<u32> {
    // Engine point (CR 603.2): leave `ctx.event_a` unset so "that player"
    // silently reads seat 0 instead of the triggering player.
    if gx_state::mutant::on("event-subject-player-unfilled") {
        return None;
    }
    si.and_then(|i| ref_seat(g, i))
        .or_else(|| departed_seat(g, si))
}

/// The player the triggering event of stack object `q` names (CR 603.2,
/// 603.2: "that player"), as its target filters read it before it resolves:
/// the seat its facts word's `REF_SEAT` holds (D-M5), or the controller its
/// departed subject had ([`departed_seat`]); [`gx_prog::filter::NO_EVENT_PLAYER`]
/// for no triggered ability or no such player.
pub(crate) fn event_seat<G: EmitStore + ?Sized>(g: &mut G, q: u32) -> u8 {
    use gx_state::event::push_ability::ACTIVATED;

    const NONE: u8 = gx_prog::filter::NO_EVENT_PLAYER;
    let slots = g.regions().slots;
    let Some(si) = gx_state::store::resolve(slots, ObjRef::from_u32(q)).map(usize::from) else {
        return NONE;
    };
    let Some(s) = slots.get(si) else {
        return NONE;
    };
    if s.stack_source == 0 || s.cast_flags & ACTIVATED != 0 {
        // CR 601.2c: of a spell or an activated ability, the opponent its controller named.
        return crate::control::cast::chooser::named(g, si).unwrap_or(NONE);
    }
    // Scoped wrong engine (CR 603.2): the filter reads the ability's
    // controller instead of the event's player.
    if gx_state::mutant::on("event-player-is-controller") {
        return s.controller();
    }
    if let Some(seat) = ref_seat(g, si) {
        return u8::try_from(seat).ok().filter(|&p| p < 8).unwrap_or(NONE);
    }
    departed_seat(g, Some(si))
        .and_then(|p| u8::try_from(p).ok())
        .unwrap_or(NONE)
}

/// `seat + 1`, or `0` for [`SEAT_NONE`].
#[inline]
const fn seat_byte(seat: u8) -> u16 {
    if seat == SEAT_NONE {
        0
    } else {
        seat as u16 + 1
    }
}
