//! `gx-core::control::step`: Step (CR 500 to 514).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [500 to 505](../../../../docs/rules/500-505-turn-beginning-main.md), [512 to 514](../../../../docs/rules/512-514-ending-phase.md).
//!
//! The `Turn` frame pushes one `Step` frame per step it runs (the step id and
//! phase in the payload). The frame's `pc` walks these stages:
//!
//! | pc | stage | does |
//! |---|---|---|
//! | [`pc::BEGIN`] | begin | `StepBegin` (CR 500.1; 500.4's `CeEnd` probe is not built) |
//! | [`pc::ACTIONS`] | turn-based actions | untap (502.3), draw (504.1), cleanup discard (514.1, a `Choose` frame) |
//! | [`pc::WEAR`] | cleanup only | damage wears off in one batch (514.2), then the 514.3a check |
//! | [`pc::PRIORITY`] | priority | pushes `Priority` with the active seat as holder (117.3a, 500.2) |
//! | [`pc::END`] | end | mana pools empty (500.4), `StepEnd`; pops, or repeats cleanup (514.3a) |
//!
//! The untap and cleanup steps give no priority (502.4, 514.3); a cleanup
//! in which SBAs or triggers happened gives priority and repeats (514.3a).

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FrameStep};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

use super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, choose, priority};

/// Step ids (the `StepBegin` and `StepEnd` operand; CR 500.1), in base
/// turn-plan order. The ids follow 16's `STEP` words.
pub mod id {
    /// Untap step (CR 502).
    pub const UNTAP: u8 = 0;
    /// Upkeep step (CR 503).
    pub const UPKEEP: u8 = 1;
    /// Draw step (CR 504).
    pub const DRAW: u8 = 2;
    /// Precombat main phase (CR 505).
    pub const MAIN1: u8 = 3;
    /// Beginning of combat step (CR 507).
    pub const BEGIN_COMBAT: u8 = 4;
    /// Declare attackers step (CR 508).
    pub const ATTACKERS: u8 = 5;
    /// Declare blockers step (CR 509).
    pub const BLOCKERS: u8 = 6;
    /// Combat damage step (CR 510).
    pub const DAMAGE: u8 = 7;
    /// End of combat step (CR 511).
    pub const END_COMBAT: u8 = 8;
    /// Postcombat main phase (CR 505).
    pub const MAIN2: u8 = 9;
    /// End step (CR 513).
    pub const END: u8 = 10;
    /// Cleanup step (CR 514).
    pub const CLEANUP: u8 = 11;
}

/// Phase ids (CR 500.1). An inserted plan entry with [`PHASE`] set names a
/// whole phase (CR 500.8, 500.10).
pub mod phase {
    /// Beginning phase: untap, upkeep, draw (CR 501).
    pub const BEGINNING: u8 = 0;
    /// Precombat main phase (CR 505).
    pub const MAIN1: u8 = 1;
    /// Combat phase (CR 506).
    pub const COMBAT: u8 = 2;
    /// Postcombat main phase (CR 505).
    pub const MAIN2: u8 = 3;
    /// Ending phase: end, cleanup (CR 512).
    pub const ENDING: u8 = 4;
}

/// Plan-entry bit naming a phase rather than a step.
pub const PHASE: u8 = 0x80;

/// The base turn plan: every step of a turn in CR 500.1 order.
pub const BASE: [u8; 12] = [
    id::UNTAP,
    id::UPKEEP,
    id::DRAW,
    id::MAIN1,
    id::BEGIN_COMBAT,
    id::ATTACKERS,
    id::BLOCKERS,
    id::DAMAGE,
    id::END_COMBAT,
    id::MAIN2,
    id::END,
    id::CLEANUP,
];

/// The phase a step belongs to (CR 500.1).
pub const fn phase_of(step: u8) -> u8 {
    match step {
        0..=2 => phase::BEGINNING,
        3 => phase::MAIN1,
        4..=8 => phase::COMBAT,
        9 => phase::MAIN2,
        _ => phase::ENDING,
    }
}

/// The first and last step of a phase (CR 500.1).
pub const fn steps_of(p: u8) -> (u8, u8) {
    match p {
        phase::BEGINNING => (id::UNTAP, id::DRAW),
        phase::MAIN1 => (id::MAIN1, id::MAIN1),
        phase::COMBAT => (id::BEGIN_COMBAT, id::END_COMBAT),
        phase::MAIN2 => (id::MAIN2, id::MAIN2),
        _ => (id::END, id::CLEANUP),
    }
}

/// Whether the step normally gives priority (CR 502.4, 514.3).
pub const fn has_priority(step: u8) -> bool {
    !matches!(step, id::UNTAP | id::CLEANUP)
}

/// Maximum hand size before modifiers (CR 402.2, 514.1).
pub const HAND_SIZE: i32 = 7;

/// The `Step` frame's stages (its header `pc`).
pub mod pc {
    /// `StepBegin`.
    pub const BEGIN: u16 = 0;
    /// Turn-based actions.
    pub const ACTIONS: u16 = 1;
    /// Cleanup: damage wears off, then the 514.3a check.
    pub const WEAR: u16 = 2;
    /// Push `Priority`.
    pub const PRIORITY: u16 = 3;
    /// Empty pools, `StepEnd`, pop or repeat.
    pub const END: u16 = 4;
}

/// `Step` frame flag bits (04-frame-step.toml `flags`).
pub mod flag {
    /// This step gives no priority.
    pub const NO_PRIORITY: u8 = 1;
    /// The turn-based actions are done.
    pub const ACTIONS_DONE: u8 = 2;
    /// This cleanup gave priority, so another cleanup follows (CR 514.3a).
    pub const REPEAT: u8 = 4;
    /// The cleanup discard's batch is taken (CR 514.1: one batch however
    /// many `Choose` rounds a very large hand needs).
    pub const DISCARDING: u8 = 8;
}

const H: usize = FrameHeader::SIZE;
const STEP: usize = offset_of!(FrameStep, step);
const PHASE_AT: usize = offset_of!(FrameStep, phase);
const REPEAT: usize = offset_of!(FrameStep, repeat);
const FLAGS: usize = offset_of!(FrameStep, flags);
const BATCH: usize = offset_of!(FrameStep, batch);
const ACTIVE: usize = offset_of!(SeatHeader, active);

/// Pushes the `Step` frame for `step` at [`pc::BEGIN`].
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: u8,
) -> Result<u16, StepError> {
    let mut body = [0u8; FrameStep::SIZE - H];
    let fl = if has_priority(step) {
        0
    } else {
        flag::NO_PRIORITY
    };
    if let Some(b) = body.get_mut(STEP - H) {
        *b = step;
    }
    if let Some(b) = body.get_mut(PHASE_AT - H) {
        *b = phase_of(step);
    }
    if let Some(b) = body.get_mut(FLAGS - H) {
        *b = fl;
    }
    cx.push(FrameKind::Step, pc::BEGIN, &body)
}

/// The active seat (the store header's `active`, CR 102.1).
pub fn active<G: EmitStore>(g: &mut G) -> u8 {
    g.regions().seat_fields.get(ACTIVE).copied().unwrap_or(0)
}

/// The `Step` frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let step = cx.read(at + STEP, 1) as u8;
    match f.pc {
        pc::BEGIN => {
            let b = cx.batch()?;
            cx.set(at + BATCH, 4, b as u64)?;
            cx.emit_with(&Event::new(K::StepBegin, b).with_c(step as u32), &[])?;
            cx.set_pc(f.at, pc::ACTIONS)?;
        }
        pc::ACTIONS => {
            if actions(cx, f, step)? {
                let next = if step == id::CLEANUP {
                    pc::WEAR
                } else {
                    pc::PRIORITY
                };
                cx.set_pc(f.at, next)?;
            }
        }
        pc::WEAR => {
            wear_off(cx)?;
            if cleanup_gives_priority(cx) {
                let fl = cx.read(at + FLAGS, 1) as u8;
                cx.set(at + FLAGS, 1, (fl | flag::REPEAT) as u64)?;
                give_priority(cx, f)?;
            } else {
                cx.set_pc(f.at, pc::END)?;
            }
        }
        pc::PRIORITY => {
            if cx.read(at + FLAGS, 1) as u8 & flag::NO_PRIORITY != 0 {
                cx.set_pc(f.at, pc::END)?;
            } else {
                give_priority(cx, f)?;
            }
        }
        pc::END => end(cx, f, step)?,
        _ => return Err(StepError::BadFrame(f.at)),
    }
    Ok(Flow::Continue)
}

/// CR 117.3a: the active seat (or, if it has left, the next live seat,
/// 800.4j) receives priority; the step resumes at [`pc::END`] when the
/// `Priority` frame pops (500.2).
fn give_priority<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    cx.set_pc(f.at, pc::END)?;
    let a = active(cx.g);
    let live = cx.live_mask();
    let n = cx.seats();
    let holder = priority::first_live(a, live, n);
    priority::push(cx, holder)?;
    Ok(())
}

/// The step's turn-based actions (CR 117.2c, 502.3, 504.1, 514.1); `true`
/// once they are done. The active seat's actions are skipped once it has
/// left the game: its turn goes on without it (CR 800.4j; REVIEW-224 F7).
/// The cleanup discard returns `false` while its `Choose` is open: the
/// frame stays at [`pc::ACTIONS`] and checks the hand again when the
/// `Choose` pops, so a hand over 255 cards above the maximum discards in
/// further rounds of the same batch, and [`flag::ACTIONS_DONE`] is set only
/// after the discard (REVIEW-224 F9).
fn actions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<bool, StepError> {
    let a = active(cx.g);
    let here = super::choose::has(cx.live_mask(), a);
    let a = a as usize;
    match step {
        id::UNTAP => {
            phasing(cx)?;
            if here {
                untap(cx, a)?;
            }
        }
        id::DRAW if here => draw(cx, a)?,
        id::CLEANUP if here => {
            if discard_to_hand_size(cx, f, a)? {
                return Ok(false);
            }
        }
        id::ATTACKERS => declare_attackers(cx)?,
        _ => {}
    }
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    cx.set(at + FLAGS, 1, (fl | flag::ACTIONS_DONE) as u64)?;
    Ok(true)
}

/// Sets the `Step` frame at `at`'s turn-based-actions-done flag (a host
/// entering mid-step, [`super::turn::enter`]).
pub fn mark_actions_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    let a = at as usize + FLAGS;
    let fl = cx.read(a, 1) as u8;
    cx.set(a, 1, (fl | flag::ACTIONS_DONE) as u64)
}

/// CR 502.1 phasing: **not built** (no `PhaseOut` or `PhaseIn` fold yet);
/// nothing phases.
fn phasing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    Ok(())
}

/// CR 508.1 declaring attackers: **not built** (10's `DeclareAttackers`
/// frame); no creature attacks, so the declare blockers and combat damage
/// steps are skipped (508.8, [`crate::control::turn`]).
fn declare_attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    Ok(())
}

/// Whether any creature attacks this combat (CR 508.8). Stub: no attack is
/// ever declared yet.
pub fn attackers_declared<G: EmitStore>(_g: &mut G) -> bool {
    false
}

/// CR 514.3a: whether SBAs were performed or abilities triggered during this
/// cleanup. Stub: the `Sba` and `TriggerOrder` frames are not built.
fn cleanup_gives_priority<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    false
}

/// The slot at entry `i` of zone `z` with its status, controller, damage
/// and current ObjRef.
fn entry<G: EmitStore>(g: &mut G, z: u8, i: usize) -> Option<(ObjRef, u16, u8, u16)> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, z).get(i)?;
    let s = r.slots.get(slot as usize)?;
    Some((
        ObjRef {
            slot,
            incarnation: s.incarnation,
        },
        s.status,
        s.controller(),
        s.damage,
    ))
}

/// CR 502.3: the active seat's tapped permanents untap, simultaneously (one
/// event batch). Phased-out permanents are treated as though they do not
/// exist (702.26b). Untap restrictions (chars) are not built.
fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: usize,
) -> Result<(), StepError> {
    let bf = zone::battlefield(cx.layout_seats());
    let mut b = None;
    let mut i = 0;
    while let Some((o, st, ctl, _)) = entry(cx.g, bf, i) {
        i += 1;
        if ctl as usize != a || st & status::TAPPED == 0 || st & status::PHASED_OUT != 0 {
            continue;
        }
        let batch = match b {
            Some(x) => x,
            None => *b.insert(cx.batch()?),
        };
        cx.emit_with(&Event::untap(batch, o.to_u32()), &[])?;
    }
    Ok(())
}

/// CR 504.1: the active seat draws a card (an empty library sets the
/// drew-from-empty flag, 704.5b).
fn draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: usize,
) -> Result<(), StepError> {
    let top = entry(cx.g, zone::library(a), 0).map_or(0, |e| e.0.to_u32());
    let b = cx.batch()?;
    cx.emit_with(&Event::draw(b, a as u8, top), &[])?;
    Ok(())
}

/// The seat's maximum hand size (CR 402.2): seven plus its hand modifier
/// (902.3). "No maximum hand size" (chars) is not built.
pub fn max_hand<G: EmitStore>(g: &mut G, s: usize) -> u32 {
    let m = g.regions().seats.get(s).map_or(0, |x| x.hand_mod);
    (HAND_SIZE + m as i32).max(0) as u32
}

fn hand_count<G: EmitStore>(g: &mut G, s: usize) -> u32 {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::hand(s)).len() as u32
}

/// CR 514.1: with more cards than the maximum hand size, the active seat
/// chooses that many to discard: a `Choose` frame over its hand, whose
/// picks are delivered to [`receive`] together when it pops. The discards
/// share one batch, taken at the first round ([`flag::DISCARDING`]).
/// Returns whether a `Choose` was pushed.
fn discard_to_hand_size<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    a: usize,
) -> Result<bool, StepError> {
    let over = hand_count(cx.g, a).saturating_sub(max_hand(cx.g, a));
    if over == 0 {
        return Ok(false);
    }
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::DISCARDING == 0 {
        let b = cx.batch()?;
        cx.set(at + BATCH, 4, b as u64)?;
        cx.set(at + FLAGS, 1, (fl | flag::DISCARDING) as u64)?;
    }
    let n = over.min(u8::MAX as u32) as u8;
    choose::push(
        cx,
        &choose::Spec {
            kind: choose::kind::HAND,
            seat: a as u8,
            min: n,
            max: n,
            apnap: false,
            dest: f.at,
            reg: 0,
        },
    )?;
    Ok(true)
}

/// A `Choose` pick delivered to a `Step` frame: the cleanup discard (CR
/// 514.1, 701.9) moves the card to its owner's graveyard in the step's batch.
pub fn receive<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: FrameRef,
    seat: u8,
    pick: ObjRef,
) -> Result<(), StepError> {
    let b = cx.read(dest.at as usize + BATCH, 4) as u16;
    let ev = Event::zone_move(
        b,
        pick.to_u32(),
        pack_dest(zone::graveyard(seat as usize), Pos::Top),
        Cause::Discard,
    );
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// CR 514.2: all damage marked on permanents (phased-out ones included) is
/// removed, in one batch. "Until end of turn" effects (`CeEnd`) are not built.
fn wear_off<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let bf = zone::battlefield(cx.layout_seats());
    let mut b = None;
    let mut i = 0;
    while let Some((o, st, _, dmg)) = entry(cx.g, bf, i) {
        i += 1;
        if dmg == 0 && st & status::DEATHTOUCHED == 0 {
            continue;
        }
        let batch = match b {
            Some(x) => x,
            None => *b.insert(cx.batch()?),
        };
        cx.emit_with(&Event::new(K::ClearDamage, batch).with_a(o.to_u32()), &[])?;
    }
    Ok(())
}

/// CR 500.4: unspent mana empties from each seat's pool as the step ends;
/// `EmptyPool` is emitted only for a pool that holds something.
fn empty_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
) -> Result<(), StepError> {
    let n = cx.seats();
    for s in 0..n {
        let full =
            cx.g.regions()
                .seats
                .get(s)
                .is_some_and(|x| x.mana_pool.iter().any(|&v| v != 0));
        if full {
            cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(s as u8), &[])?;
        }
    }
    Ok(())
}

/// The end of the step: pools empty, `StepEnd` (CR 500.2, 500.4); then the
/// frame pops, or a cleanup that gave priority begins again (514.3a).
fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let b = cx.batch()?;
    empty_pools(cx, b)?;
    cx.emit_with(&Event::new(K::StepEnd, b).with_c(step as u32), &[])?;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if step == id::CLEANUP && fl & flag::REPEAT != 0 {
        let rep = cx.read(at + REPEAT, 1) as u8;
        cx.set(at + REPEAT, 1, rep.saturating_add(1) as u64)?;
        cx.set(at + FLAGS, 1, (fl & flag::NO_PRIORITY) as u64)?;
        cx.set_pc(f.at, pc::BEGIN)?;
        return Ok(());
    }
    cx.pop()
}
