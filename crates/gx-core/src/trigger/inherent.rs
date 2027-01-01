//! Inherent triggered abilities of the designations (CR 726.2, 727.2):
//! sourceless, controlled by the seat that held the designation when they
//! triggered (an exception to CR 113.8).
//!
//! Built:
//! - Monarch end-step draw (CR 726.2): "At the beginning of the monarch's end
//!   step, that player draws a card."
//! - Monarch combat-damage steal (CR 726.2): "Whenever a creature deals combat
//!   damage to the monarch, its controller becomes the monarch."
//! - Initiative combat-damage steal (CR 727.2): "Whenever one or more creatures
//!   a player controls deal combat damage to the player who has the initiative,
//!   the controller of those creatures takes the initiative."
//!
//! The initiative's two venture triggers (CR 727.2) are in `initiative`.

use super::*;
use crate::control::combat::require::{any_ring_emblem, is_ring_bearer_obj, ring_level};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::designation;

/// The `ability` word of the monarch's end-step draw: a stub index no card
/// definition uses (`ABILITY_RECORD` clear, so it is never read as a routine),
/// from the engine mark registry.
pub use crate::marks::routine::MONARCH_DRAW;

/// Base `ability` word of the monarch's combat-damage trigger
/// (`0x7F10..=0x7F17`, low 3 bits hold the attacking creature's controller
/// seat), from the engine mark registry.
pub use crate::marks::routine::MONARCH_STEAL_BASE;

/// Base `ability` word of the initiative's combat-damage trigger
/// (`0x7F20..=0x7F27`, low 3 bits hold the attacking creatures' controller
/// seat), from the engine mark registry.
pub use crate::marks::routine::INITIATIVE_STEAL_BASE;

/// Mask for matching `MONARCH_STEAL_BASE` / `INITIATIVE_STEAL_BASE`.
pub const STEAL_MASK: u16 = 0xFFF8;

/// Ring level 2 (CR 701.54c): "Whenever your Ring-bearer attacks, draw a card,
/// then discard a card." From the engine mark registry.
pub use crate::marks::routine::RING_ATTACK_LOOT;

/// The rad counters' inherent triggered ability (CR 122.1i): pended at the
/// beginning of a seat's precombat main phase when it holds rad counters
/// ([`rad_precombat_main`]), and resolved from the store rather than from a
/// stub table (its effect mills, then reads what it milled:
/// `gx_core::control::rad`). From the engine mark registry.
pub use crate::marks::routine::RAD_MILL;

/// Ring level 4 (CR 701.54c): "Whenever your Ring-bearer deals combat damage
/// to a player, each opponent loses 3 life." From the engine mark registry.
pub use crate::marks::routine::RING_DAMAGE_LOSE3;

/// Ring level 3 (CR 701.54c): "Whenever your Ring-bearer becomes blocked by a
/// creature, that creature's controller sacrifices it at end of combat."
/// `stack_source` carries the blocker's exact `ObjRef`. From the engine mark
/// registry.
pub use crate::marks::routine::RING_BLOCKED_SAC;

/// Delayed end-of-combat sacrifice trigger created by [`RING_BLOCKED_SAC`]
/// (CR 701.54c). `stack_source` carries the blocker's exact `ObjRef`. Whoever
/// controls the blocker then sacrifices it, so no control test applies. From
/// the engine mark registry.
pub use crate::marks::routine::RING_EOC_SAC;

/// Delayed end-step exile trigger created by `UNEARTH` (CR 702.84a, 603.7).
/// `stack_source` carries the unearthed permanent's exact `ObjRef`. From the
/// engine mark registry.
pub use crate::marks::routine::UNEARTH_EXILE;

/// Delayed end-step triggers of dash, blitz and warp (CR 702.109a, 702.152a,
/// 702.185a), written by `control::cast::origin::rider`, and decayed's delayed
/// end-of-combat sacrifice (CR 702.147a), written by `resolving`. From the
/// engine mark registry.
pub use crate::marks::routine::{
    BLITZ_SAC, DASH_RETURN, DECAYED_SAC, OWN_FLASH_SAC, SPEED_UP, WARP_EXILE,
};

/// Whether `ability` is one of this module's inherent ability codes.
#[inline]
pub const fn is_inherent(ability: u16) -> bool {
    matches!(
        ability,
        MONARCH_DRAW
            | RING_ATTACK_LOOT
            | RING_DAMAGE_LOSE3
            | super::suspend::SUSPEND_UPKEEP
            | super::suspend::SUSPEND_CAST
            | RAD_MILL
            | RING_BLOCKED_SAC
            | RING_EOC_SAC
            | UNEARTH_EXILE
            | DASH_RETURN
            | BLITZ_SAC
            | DECAYED_SAC
            | OWN_FLASH_SAC
            | WARP_EXILE
            | SPEED_UP
            | super::siege::SIEGE_DEFEAT
            | super::madness::MADNESS
            | super::miracle::MIRACLE
            | super::repl_reflex::REPL_REFLEX
            | super::initiative::VENTURE
    ) || matches!(
        ability & STEAL_MASK,
        MONARCH_STEAL_BASE | INITIATIVE_STEAL_BASE
    )
}

/// Built-in 3-op routine for [`RING_ATTACK_LOOT`] (`DRAW ctx.controller, #1;
/// DISCARD ctx.controller, #1, #0; RET`, CR 701.54c).
const RING_LOOT_OPS: [Op; 3] = [
    Op::new(
        Opcode::Draw,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2),
        Ctx::Controller as u16,
        1,
        0,
    ),
    Op::new(
        Opcode::Discard,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        Ctx::Controller as u16,
        1,
        0,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The built-in routine of a sourceless inherent ability that runs ops: the
/// Ring loot (CR 701.54c) or the initiative's venture (CR 727.2).
pub fn sourceless_spell(ability: u16) -> Option<Spell<'static>> {
    match ability {
        RING_ATTACK_LOOT => Some(ring_loot_spell()),
        super::initiative::VENTURE => Some(super::initiative::spell()),
        _ => None,
    }
}

/// The `Spell` view for [`RING_ATTACK_LOOT`], resolved through `control::resolve`.
pub fn ring_loot_spell() -> Spell<'static> {
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops: &RING_LOOT_OPS,
        consts: &[],
        regs: 0,
        timing: Timing::Instant,
        routine: RING_ATTACK_LOOT,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    }
}

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2).
const COMBAT_FLAG: u8 = 1;

/// `DeclareAttacker`/`DeclareBlocker` `flags` bit 0: entered attacking/blocking.
const ENTERED_FLAG: u8 = 1;

/// Bit mask of designations with an inherent combat-damage trigger.
const COMBAT_MASK: u8 = (1 << designation::MONARCH) | (1 << designation::INITIATIVE);

/// Whether `seat` holds designation `id` (CR 726.1, 727.1).
pub(super) fn holds<G: EmitStore + ?Sized>(g: &mut G, seat: u8, id: u8) -> bool {
    g.regions()
        .seats
        .get(usize::from(seat))
        .is_some_and(|s| s.designations & (1 << id) != 0)
}

/// Emits one pending inherent trigger for `controller` with `source` and `ability` in `batch`.
pub(super) fn pend_inherent<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    controller: u8,
    source: u32,
    ability: u16,
    batch: u16,
) -> Result<(), TrigError> {
    pend_by::<J, L, G>(g, d, log, (controller, source), (ability, 0), batch)
}

/// [`pend_inherent`] of an ability with an `amount` (08 "Event words": the ability object keeps it in
/// `counters_1`).
pub(super) fn pend_by<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (controller, source): (u8, u32),
    (ability, amount): (u16, u16),
    batch: u16,
) -> Result<(), TrigError> {
    let p = Pending {
        source,
        subject: 0,
        ability,
        amount,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller,
        flags: 0,
        group_at: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(())
}

/// Pends the initiative's venture (`initiative::VENTURE`) for `seat` in `batch`.
pub(super) fn pend_venture<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    batch: u16,
) -> Result<(), TrigError> {
    pend_inherent::<J, L, G>(g, d, log, seat, 0, super::initiative::VENTURE, batch)
}

/// The beginning of `seat`'s end step (CR 513.1, 726.2): when the active seat
/// is the monarch, "that player draws a card" pends, sourceless, for it.
/// One `TriggerPend` in a batch of its own; nothing when it is not.
pub fn monarch_end_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
) -> Result<bool, TrigError> {
    // Engine point (CR 726.1): with no monarch, the active seat draws anyway.
    let crownless = gx_state::mutant::on("monarch-draw-with-no-monarch")
        && g.regions()
            .seats
            .iter()
            .all(|s| s.designations & (1 << designation::MONARCH) == 0);
    if !holds(g, seat, designation::MONARCH) && !crownless {
        return Ok(false);
    }
    let batch = next_batch(g)?;
    pend_inherent::<J, L, G>(g, d, log, seat, 0, MONARCH_DRAW, batch)?;
    Ok(true)
}

/// The beginning of `seat`'s precombat main phase (CR 122.1i, 505.1a): a
/// seat with rad counters has an inherent triggered ability that mills one
/// card per rad counter, then loses 1 life and removes a rad counter for each
/// nonland card milled that way (CR 122.1i, 729.1). Sourceless and controlled by the seat whose
/// phase it is (CR 729.1, an exception to CR 113.8); its amount is the rad
/// counters the seat held when it triggered (not read at resolution: CR 608.2h). One `TriggerPend` in a batch of
/// its own; nothing when it holds none.
pub fn rad_precombat_main<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
) -> Result<bool, TrigError> {
    let rad = g
        .regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s| s.rad);
    if rad == 0 {
        return Ok(false);
    }
    let batch = next_batch(g)?;
    pend_by::<J, L, G>(g, d, log, (seat, 0), (RAD_MILL, rad), batch)?;
    Ok(true)
}

/// O(1) pre-gate for CR 702.179d: true when active seat has speed 1..=3, has
/// not yet triggered this turn, and `rows` has a positive opponent `LoseLife`.
#[inline]
pub fn has_speed_loss<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let r = g.regions();
    let active = r.turn_plan.active;
    let speed = r.seats.get(usize::from(active)).map_or(0, |s| s.speed);
    if speed == 0 || speed >= 4 {
        return false;
    }
    has_speed_loss_cold(&r.header.seat_fields, r.n, r.history, active, rows)
}

#[cold]
#[inline(never)]
fn has_speed_loss_cold(
    sf: &[u8],
    n: usize,
    hist: &[[u16; 64]],
    active: u8,
    rows: &[Event],
) -> bool {
    let n_seats = sf.first().map_or(n, |&k| usize::from(k).clamp(1, n));
    let left_off = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    let left = sf.get(left_off).copied().unwrap_or(0);
    let ai = usize::from(active);
    let tid = usize::from(gx_prog::spell::tally::SPEED_TRIGGERED);
    let seen = hist.get(ai).and_then(|h| h.get(tid)).copied().unwrap_or(0);
    if ai >= n_seats || left & (1u8 << (active & 7)) != 0 || seen != 0 {
        return false;
    }
    rows.iter().any(|ev| {
        ev.event_kind() == Some(K::LoseLife)
            && ev.b > 0
            // Engine point (CR 702.179d): the player's own life loss also counts.
            && (ev.seat() != active || gx_state::mutant::on("speed-up-on-own-life-loss"))
            && usize::from(ev.seat()) < n_seats
            && left & (1u8 << (ev.seat() & 7)) == 0
    })
}

/// Pends CR 702.179d's once-per-turn sourceless speed-up trigger and sets
/// `SPEED_TRIGGERED` in the same batch under its guard.
#[cold]
#[inline(never)]
pub fn pend_speed_up<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    batch: u16,
) -> Result<(), TrigError> {
    let r = g.regions();
    let active = r.turn_plan.active;
    let ai = usize::from(active);
    let speed = r.seats.get(ai).map_or(0, |s| s.speed);
    let tid = usize::from(gx_prog::spell::tally::SPEED_TRIGGERED);
    let seen = r
        .history
        .get(ai)
        .and_then(|h| h.get(tid))
        .copied()
        .unwrap_or(0);
    if speed == 0 || speed >= 4 || seen != 0 {
        return Ok(());
    }
    let mark = Event::new(K::Tally, batch)
        .with_seat(active)
        .with_c(u32::from(gx_prog::spell::tally::SPEED_TRIGGERED) | (1u32 << 8));
    emit::<J, L, G>(g, d, log, &mark, &[])?;
    pend_inherent::<J, L, G>(g, d, log, active, 0, SPEED_UP, batch)
}

/// O(1) pre-gate for Ring combat trigger checks: true when the `ce` pool has
/// at least one live record (a necessary condition for a Ring-bearer, CR
/// 701.54c).
///
/// Cost: one free-mask word fold (`none_used`); never scans records. Callers
/// that need to confirm an actual Ring emblem follow up with
/// [`any_ring_emblem`] (done lazily inside [`has_combat_damage`]).
#[inline]
pub fn ring_active<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    let r = g.regions();
    !crate::control::step::none_used(r.ce_free, r.ce.len())
}

/// Cold path for [`has_combat_damage`]: confirms that `ce` is non-empty and a
/// seat has a Ring level (its emblem exists).
#[cold]
#[inline(never)]
fn ring_combat_active<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    ring_active(g) && any_ring_emblem(g)
}

/// Whether `rows` holds combat events that may fire a monarch, initiative or
/// Ring-bearer inherent trigger (CR 726.2, 727.2, 701.54c).
///
/// Cost: one pass over `rows`. Non-combat rows read no store pools. A combat
/// `DamageDealt` row to a seat reads that seat's designation byte first; only
/// when a non-entered `DeclareAttacker`/`DeclareBlocker` or an undesignated
/// combat `DamageDealt` needs the Ring check does it evaluate
/// `ring_active(g) && any_ring_emblem(g)` (the O(1) free-mask check plus, if
/// `ce` is non-empty, a read of the seat facts), computed at most once per call
/// and reused for the rest of `rows`.
pub fn has_combat_damage<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let mut ring: Option<bool> = None;
    for ev in rows {
        match ev.event_kind() {
            Some(K::DamageDealt)
                if ev.flags() & COMBAT_FLAG != 0
                    && ev.c() > 0
                    && ev.b < crate::exec::SEAT_LIMIT
                    && (g
                        .regions()
                        .seats
                        .get(ev.b as usize)
                        .is_some_and(|s| s.designations & COMBAT_MASK != 0)
                        || *ring.get_or_insert_with(|| ring_combat_active(g))) =>
            {
                return true;
            }
            Some(K::DeclareAttacker | K::DeclareBlocker)
                if ev.flags() & ENTERED_FLAG == 0
                    && *ring.get_or_insert_with(|| ring_combat_active(g)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Observes combat events in `rows` for the monarch, initiative and Ring
/// emblem inherent triggered abilities (CR 726.2, 727.2, 701.54c). Assumes `d`
/// holds fresh `chars` (pulled by phase 4's `after_write`).
pub fn combat_damage<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let mut init_seen: u8 = 0;
    for ev in rows {
        match ev.event_kind() {
            Some(K::DeclareAttacker) if ev.flags() & ENTERED_FLAG == 0 => {
                // CR 701.54c (level 2): Ring-bearer attacks -> loot.
                let ctl = ev.seat();
                if ctl < 8
                    && is_ring_bearer_obj(g, prog, ev.a, Some(ctl))
                    && ring_level(g, ctl) >= 2
                {
                    pend_inherent::<J, L, G>(g, d, log, ctl, 0, RING_ATTACK_LOOT, batch)?;
                }
            }
            Some(K::DeclareBlocker) if ev.flags() & ENTERED_FLAG == 0 => {
                // CR 701.54c (level 3): Ring-bearer becomes blocked -> sacrifice blocker at EOC.
                let attacker_ctl = {
                    let v = d.view();
                    slot_of(g, ev.b)
                        .and_then(|si| chars::get(&v, si))
                        .map(|c| c.controller())
                };
                if let Some(ctl) = attacker_ctl
                    && ctl < 8
                    && is_ring_bearer_obj(g, prog, ev.b, Some(ctl))
                    && ring_level(g, ctl) >= 3
                {
                    pend_inherent::<J, L, G>(g, d, log, ctl, ev.a, RING_BLOCKED_SAC, batch)?;
                }
            }
            Some(K::DamageDealt)
                if ev.flags() & COMBAT_FLAG != 0
                    && ev.c() > 0
                    && ev.b < crate::exec::SEAT_LIMIT =>
            {
                let victim = ev.b as u8;
                let desig = g
                    .regions()
                    .seats
                    .get(usize::from(victim))
                    .map_or(0, |s| s.designations);
                let attacker_ctl = {
                    let v = d.view();
                    let ch = crate::act::lki::here(g, None, ev.a)
                        .and_then(|si| chars::get(&v, si))
                        .or_else(|| crate::act::held_lki(g, None, ev.a));
                    match ch {
                        Some(c) if chars::types(&c) & trig_index::TYPE_CREATURE != 0 => {
                            c.controller()
                        }
                        _ => continue,
                    }
                };
                if attacker_ctl >= 8 {
                    continue;
                }
                if desig & (1 << designation::MONARCH) != 0 {
                    pend_inherent::<J, L, G>(
                        g,
                        d,
                        log,
                        victim,
                        0,
                        MONARCH_STEAL_BASE | u16::from(attacker_ctl),
                        batch,
                    )?;
                }
                if desig & (1 << designation::INITIATIVE) != 0
                    && init_seen & (1 << attacker_ctl) == 0
                {
                    init_seen |= 1 << attacker_ctl;
                    pend_inherent::<J, L, G>(
                        g,
                        d,
                        log,
                        victim,
                        0,
                        INITIATIVE_STEAL_BASE | u16::from(attacker_ctl),
                        batch,
                    )?;
                }
                // CR 701.54c (level 4): Ring-bearer deals combat damage to a
                // player -> each opponent loses 3 life.
                if is_ring_bearer_obj(g, prog, ev.a, Some(attacker_ctl))
                    && ring_level(g, attacker_ctl) >= 4
                {
                    pend_inherent::<J, L, G>(g, d, log, attacker_ctl, 0, RING_DAMAGE_LOSE3, batch)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Stages the proposed events of an inherent triggered ability on the stack
/// (CR 726.2, 727.2, 701.54c), returning how many events were written to `out`.
/// The level-3 end-of-combat sacrifice skips a phased-out blocker (CR 702.26b).
pub(super) fn resolve_effect(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    seats: &[gx_state::store::d01_store_identity_zones::Seat],
    n: usize,
    left: u8,
    turn_no: u32,
    obj: &gx_state::store::d01_store_identity_zones::Slot,
    out: &mut [Event],
) -> usize {
    let (ctl, source, ability) = (obj.controller(), obj.stack_source, obj.stack_ability);
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(x) = out.get_mut(k) {
            *x = e;
            k += 1;
        }
    };
    if let Some(ev) = seat_inherent_effect(seats, n, left, ctl, ability) {
        put(ev);
        return k;
    }
    if ability == RING_DAMAGE_LOSE3 {
        for s in (0..n as u8).filter(|&s| s != ctl && left & (1 << (s & 7)) == 0) {
            put(Event::new(K::LoseLife, 0).with_seat(s).with_b(3));
        }
        return k;
    }
    if matches!(ability, RING_EOC_SAC | OWN_FLASH_SAC) {
        if let Some(e) = sacrificed(slots, seats.len(), (source, ability), ctl) {
            put(e);
        }
        return k;
    }
    if matches!(ability, DASH_RETURN | BLITZ_SAC | DECAYED_SAC) {
        if let Some(e) = rider_move(slots, seats.len(), (source, ability), ctl) {
            put(e);
        }
        return k;
    }
    if ability == WARP_EXILE {
        return warp_exile(slots, seats.len(), source, turn_no, out);
    }
    if ability == UNEARTH_EXILE {
        if let Some(si) = gx_state::store::resolve(slots, ObjRef::from_u32(source))
            && let Some(s) = slots.get(usize::from(si))
            && s.zone == zone::battlefield(seats.len())
            && s.status & zone::status::PHASED_OUT == 0
        {
            put(Event::zone_move(
                0,
                source,
                zone::pack_dest(zone::exile(seats.len()), zone::Pos::Top),
                Cause::Effect,
            ));
        }
        return k;
    }
    let id = match ability & STEAL_MASK {
        MONARCH_STEAL_BASE => designation::MONARCH,
        INITIATIVE_STEAL_BASE => designation::INITIATIVE,
        _ => return 0,
    };
    let target = (ability & 7) as u8;
    if usize::from(target) >= n || left & (1 << target) != 0 {
        return 0;
    }
    let already = seats
        .get(usize::from(target))
        .is_some_and(|s| s.designations & (1 << id) != 0);
    // CR 727.5: taking the initiative again emits Designate again;
    // CR 726.3: becoming the monarch again does nothing.
    if already
        && id != designation::INITIATIVE
        && !gx_state::mutant::on("monarch-again-designates-again")
    {
        return 0;
    }
    let c = u32::from(id);
    if !already {
        for s in 0..n as u8 {
            if s != target
                && seats
                    .get(usize::from(s))
                    .is_some_and(|x| x.designations & (1 << id) != 0)
            {
                put(Event::new(K::Undesignate, 0).with_seat(s).with_c(c));
            }
        }
    }
    put(Event::new(K::Designate, 0).with_seat(target).with_c(c));
    k
}

/// Single-event seat inherent effects: monarch draw (726.2) and speed-up (702.179d).
fn seat_inherent_effect(
    seats: &[gx_state::store::d01_store_identity_zones::Seat],
    n: usize,
    left: u8,
    ctl: u8,
    ability: u16,
) -> Option<Event> {
    if ability == MONARCH_DRAW {
        return Some(Event::new(K::Draw, 0).with_seat(ctl));
    }
    let cur = seats.get(usize::from(ctl)).map_or(4, |s| s.speed);
    (ability == SPEED_UP && usize::from(ctl) < n && left & (1u8 << (ctl & 7)) == 0 && cur < 4).then(
        || {
            Event::new(K::Designate, 0)
                .with_seat(ctl)
                .with_c(u32::from(designation::SPEED) | (u32::from(cur + 1) << 8))
        },
    )
}

/// The sacrifice of the permanent `source` names, still on the battlefield and phased in (CR 400.7, 702.26b), by whoever
/// controls it now (CR 701.21a): the Ring's (CR 701.54c) and that of a card's own flash (CR 603.7); `None` otherwise.
fn sacrificed(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    n: usize,
    (source, ability): (u32, u16),
    ctl: u8,
) -> Option<Event> {
    let si = gx_state::store::resolve(slots, ObjRef::from_u32(source))?;
    let s = slots.get(usize::from(si))?;
    // Engine points: wrong, only the trigger's own controller sacrifices.
    let own = match ability {
        RING_EOC_SAC => gx_state::mutant::on("ring-sac-by-its-controller"),
        _ => gx_state::mutant::on("own-flash-sac-by-the-caster"),
    };
    let there = s.zone == zone::battlefield(n) && s.status & zone::status::PHASED_OUT == 0;
    if !there || own && s.controller() != ctl {
        return None;
    }
    let gy = zone::graveyard(usize::from(s.owner()));
    let to = zone::pack_dest(gy, zone::Pos::Top);
    Some(Event::zone_move(0, source, to, Cause::Sacrifice))
}

/// The move of dash's return or of blitz's or decayed's sacrifice
/// (CR 702.109a, 702.152a, 702.147a): the permanent `source` names, still on the battlefield and phased in
/// (CR 400.7, 702.26b), to its owner's hand or, sacrificed, to its owner's
/// graveyard; `None` otherwise.
fn rider_move(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    n: usize,
    (source, ability): (u32, u16),
    ctl: u8,
) -> Option<Event> {
    let si = gx_state::store::resolve(slots, ObjRef::from_u32(source))?;
    let s = slots
        .get(usize::from(si))
        .filter(|s| s.zone == zone::battlefield(n) && s.status & zone::status::PHASED_OUT == 0)?;
    // CR 701.21a, 702.152a, 702.147a: a seat sacrifices only a permanent it
    // controls, so blitz's and decayed's triggers do nothing once another seat
    // controls the permanent (the scoped points `BlitzSacksStolen` and
    // `SacksStolen` skip the test). Dash's return to its owner's hand needs no
    // control (CR 702.109a).
    let sacks_stolen = match ability {
        BLITZ_SAC => gx_state::mutant::on("blitz-sacks-stolen"),
        DECAYED_SAC => gx_state::mutant::on("decayed-sacks-stolen"),
        _ => true,
    };
    if s.controller() != ctl && !sacks_stolen {
        return None;
    }
    let owner = usize::from(s.owner());
    // The wrong engine (scoped point `DashReturnSacrifices`) sacrifices a
    // dashed permanent instead of returning it.
    let (to, cause) = if ability == DASH_RETURN && !gx_state::mutant::on("dash-return-sacrifices") {
        (zone::hand(owner), Cause::Effect)
    } else {
        (zone::graveyard(owner), Cause::Sacrifice)
    };
    Some(Event::zone_move(
        0,
        source,
        zone::pack_dest(to, zone::Pos::Top),
        cause,
    ))
}

/// Warp's end-step exile (CR 702.185a, 702.185b): exiles the permanent
/// `source` names while it is still on the battlefield and phased in
/// (CR 400.7, 702.26b), and marks the exiled card with `WARPED` (its owner
/// and `turn_no`) so its owner may cast it from exile on a later turn.
fn warp_exile(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    n: usize,
    source: u32,
    turn_no: u32,
    out: &mut [Event],
) -> usize {
    let r = ObjRef::from_u32(source);
    let Some(si) = gx_state::store::resolve(slots, r) else {
        return 0;
    };
    let Some(s) = slots
        .get(usize::from(si))
        .filter(|s| s.zone == zone::battlefield(n) && s.status & zone::status::PHASED_OUT == 0)
    else {
        return 0;
    };
    let mut k = 0;
    if let Some(x) = out.get_mut(k) {
        *x = Event::zone_move(
            0,
            source,
            zone::pack_dest(zone::exile(n), zone::Pos::Top),
            Cause::Exile,
        );
        k += 1;
    }
    // Engine point `warp-exile-unmarked` (CR 702.185): wrong, the exiled card
    // carries no mark, so it is just an exiled card.
    if s.status & (zone::status::TOKEN | zone::status::COPY) == 0
        && !gx_state::mutant::on("warp-exile-unmarked")
    {
        let after = ObjRef {
            slot: r.slot,
            incarnation: zone::next_incarnation(r.incarnation),
        };
        let v = crate::control::cast::origin::foretell::value(s.owner(), turn_no);
        if let Some(x) = out.get_mut(k) {
            *x = Event::new(K::LinkSet, 0)
                .with_a(after.to_u32())
                .with_b(u32::from(crate::marks::link::WARPED) | u32::from(v) << 16);
            k += 1;
        }
    }
    k
}
