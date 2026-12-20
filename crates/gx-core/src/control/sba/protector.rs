//! Battle protector SBA pass helpers (CR 310.11, 310.12a, 704.5x, 704.5y).
//!
//! When a pass gathers at least one unattacked battle in [`obj::PROTECTOR_NONE`]
//! or [`obj::PROTECTOR_ILLEGAL`], the `Sba` frame carries a small tail past the
//! fixed bitsets: one 4-byte entry `[slot_plus_1: u16, chosen_plus_1: u8, 0]`
//! per battle, keeping choices in the store across forks and blobs (D2).
//! Normal passes with no battle protector candidates add zero bytes to the frame.

use gx_state::event::emit::combat_role;
use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};
use gx_view::sba_cand::{self, obj};

use super::rows::{Rows, word_has};
use super::{H, MAX_WORDS, SETS, bits, has, obj_set, put_bit};
use crate::control::size::frame_size;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, combat, priority};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Summary bitmask of both battle protector SBA checks (704.5x and 704.5y).
pub(super) const MASK: u32 = 1 << obj::PROTECTOR_NONE | 1 << obj::PROTECTOR_ILLEGAL;

/// Most battle protector entries stored in one SBA pass tail.
pub(super) const MAX_TAIL: usize = 32;

/// Reserve bytes in `Sba::check`'s stack buffer for the protector tail.
pub(super) const TAIL_BYTES: usize = MAX_TAIL * 4;

/// Fixed byte size of an `Sba` frame with no protector tail at `s` slots.
#[inline]
pub(super) const fn base(s: usize) -> usize {
    frame_size(FrameKind::Sba, s, 0)
}

/// Whether `Sba` frame `f` carries a battle protector tail.
#[inline]
pub(super) const fn has_tail(f: FrameRef, s: usize) -> bool {
    f.size as usize > base(s)
}

/// Seat mask of legal protectors for a battle controlled by `ctl` (CR 310.9a,
/// 310.12a): any live opponent for a Siege, or `ctl` itself if live otherwise.
#[inline]
pub(super) fn legal_mask(live: u8, ctl: u8, siege: bool) -> u8 {
    // Engine point (CR 310.12a): wrong, a Siege's controller may protect it.
    if gx_state::mutant::on("siege-protected-by-controller") && siege {
        live
    } else if siege {
        live & !(1u8 << ctl)
    } else {
        live & (1u8 << ctl)
    }
}

/// Whether the controller chooses the protector among the seats in `mask`
/// (CR 310.11): only when there are two or more.
fn asks(mask: u8) -> bool {
    // Engine point (CR 310.11): wrong, the first legal seat becomes the new
    // protector; the controller does not choose.
    mask.count_ones() >= 2 && !gx_state::mutant::on("protector-rechosen-unasked")
}

/// Whether a battle whose designation byte is `cmdr` keeps its protector
/// over a new choice (CR 310.9f: never).
fn kept(cmdr: u8) -> bool {
    // Engine point (CR 310.9f): wrong, a battle that has a protector keeps
    // it; the new choice is not written.
    gx_state::mutant::on("protector-kept-oldest")
        && gx_state::event::emit::protector_of(cmdr).is_some()
}

/// Clears any battle currently being attacked from `body`'s 704.5x and 704.5y
/// sets (CR 704.5x, 704.5y: only a battle "that isn't being attacked").
///
/// Exempts a battle only when some live `ATTACKER` row targets it (not by
/// scanning `ATTACKED` rows, which stay in the combat table until end of combat
/// even after every attacker targeting that battle has left combat).
pub(super) fn filter_attacked<G: EmitStore>(g: &mut G, body: &mut [u8], sb: usize) {
    let n = combat::n_rows(g);
    if n == 0 {
        return;
    }
    let r = g.regions();
    for c in r.combatants.iter().take(n) {
        if c.obj == 0 || c.flags & combat_role::MASK != combat_role::ATTACKER {
            continue;
        }
        let Some(atk_slot) = gx_state::store::resolve(r.slots, ObjRef::from_u32(c.obj)) else {
            continue;
        };
        if r.slots
            .get(usize::from(atk_slot))
            .is_none_or(|s| s.status & status::PHASED_OUT != 0)
        {
            continue;
        }
        if (c.target as usize) < r.n {
            continue;
        }
        let Some(slot) = gx_state::store::resolve(r.slots, ObjRef::from_u32(c.target)) else {
            continue;
        };
        let si = usize::from(slot);
        for chk in [obj::PROTECTOR_NONE, obj::PROTECTOR_ILLEGAL] {
            // CR 704.5x: a wrong engine re-chooses a battle that is being attacked.
            if chk == obj::PROTECTOR_NONE && gx_state::mutant::on("protector-chosen-while-attacked")
            {
                continue;
            }
            let at = SETS - H + chk * sb;
            if let Some(set) = body.get_mut(at..at + sb) {
                put_bit(set, si, false);
            }
        }
    }
}

/// Populates the protector tail in `body` starting at `tail_off` with one
/// 4-byte entry per distinct slot in `PROTECTOR_NONE | PROTECTOR_ILLEGAL`,
/// ascending by slot, and returns the entry count.
pub(super) fn fill_tail(body: &mut [u8], sb: usize, hi: usize, tail_off: usize) -> usize {
    let mut slots = [0u16; MAX_TAIL];
    let mut k = 0usize;
    let none_at = SETS - H + obj::PROTECTOR_NONE * sb;
    let ill_at = SETS - H + obj::PROTECTOR_ILLEGAL * sb;
    let none_set = body.get(none_at..none_at + sb).unwrap_or(&[]);
    let ill_set = body.get(ill_at..ill_at + sb).unwrap_or(&[]);
    for si in bits(none_set, hi) {
        if let Some(dst) = slots.get_mut(k) {
            *dst = si as u16 + 1;
            k += 1;
        }
    }
    for si in bits(ill_set, hi) {
        if !has(none_set, si)
            && let Some(dst) = slots.get_mut(k)
        {
            *dst = si as u16 + 1;
            k += 1;
        }
    }
    if let Some(used) = slots.get_mut(..k) {
        used.sort_unstable();
    }
    for (i, &sp1) in slots.iter().take(k).enumerate() {
        let at = tail_off + 4 * i;
        if let Some(dst) = body.get_mut(at..at + 4) {
            let [lo, hi_b] = sp1.to_le_bytes();
            dst.copy_from_slice(&[lo, hi_b, 0, 0]);
        }
    }
    k
}

/// One unanswered battle protector choice in an `Sba` pass.
pub(super) struct Open {
    pub seat: u8,
    pub idx: usize,
    pub mask: u8,
    pub chk: usize,
}

/// First open battle protector choice of `Sba` frame `f`, controllers in APNAP
/// order from the active seat, then by slot. Only battles with 2+ legal
/// protectors ask a choice.
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Open>, StepError> {
    let s = cx.g.regions().slots.len();
    let b = base(s);
    if usize::from(f.size) <= b {
        return Ok(None);
    }
    cx.pull(ViewId::Chars)?;
    let live = cx.live_mask();
    let n = cx.seats();
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let sb = s / 8;
    let bf = zone::battlefield(r.n);
    let active = r.turn_plan.active;
    let tail = r
        .frames
        .get(usize::from(f.at) + b..usize::from(f.at) + usize::from(f.size))
        .unwrap_or(&[]);
    let none_set = obj_set(r.frames, f, sb, obj::PROTECTOR_NONE);
    let v = cx.d.view();
    for seat in priority::apnap(active, live, n) {
        for (idx, &[lo, hi_b, chosen, _]) in tail.as_chunks::<4>().0.iter().enumerate() {
            let sp1 = u16::from_le_bytes([lo, hi_b]);
            if sp1 == 0 {
                break;
            }
            let si = usize::from(sp1 - 1);
            let Some(sl) = r
                .slots
                .get(si)
                .filter(|sl| sl.zone == bf && sl.status & status::PHASED_OUT == 0)
            else {
                continue;
            };
            let _ = sl;
            let Some(e) = chars::get(&v, si) else {
                continue;
            };
            let ctl = e.controller();
            if ctl != seat {
                continue;
            }
            let mask = legal_mask(live, ctl, sba_cand::is_siege(prog, &e));
            if !asks(mask) {
                continue;
            }
            if chosen != 0 && chosen <= 8 && mask & (1u8 << (chosen - 1)) != 0 {
                continue;
            }
            let chk = if has(none_set, si) {
                obj::PROTECTOR_NONE
            } else {
                obj::PROTECTOR_ILLEGAL
            };
            return Ok(Some(Open {
                seat,
                idx,
                mask,
                chk,
            }));
        }
    }
    Ok(None)
}

/// Legal list for a 704.5x / 704.5y protector choice: `CHOOSE | seat` for each
/// legal seat in `legal_mask`. A view-pool capacity stall is returned, so
/// `step` and `apply` count it (D5).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some(o) = open(cx, f)? else {
        return Ok(());
    };
    let n = cx.seats().min(8) as u8;
    for s in 0..n {
        if o.mask & (1u8 << s) != 0 && !sink.push(code(class::CHOOSE, u32::from(s))) {
            return Ok(());
        }
    }
    Ok(())
}

/// Answers a 704.5x / 704.5y protector choice: writes `seat + 1` into the
/// battle's tail entry.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let seat = u8::try_from(arg_of(action)).map_err(|_| StepError::OutOfRange)?;
    let Some(o) = open(cx, f)? else {
        return Err(StepError::OutOfRange);
    };
    if seat >= 8 || o.mask & (1u8 << seat) == 0 {
        return Err(StepError::OutOfRange);
    }
    let s = cx.g.regions().slots.len();
    let off = usize::from(f.at) + base(s) + 4 * o.idx + 2;
    cx.set(off, 1, u64::from(seat + 1))
}

/// Stages 704.5x / 704.5y actions for all battles in the frame's protector
/// tail: `Designate(PROTECTOR)` when `!leaving` (a legal protector exists), or
/// `ZoneMove` to owner's graveyard (`Cause::Sba`) when `leaving` (none exists).
pub(super) fn stage(
    (slots, frames, n): (&[Slot], &[u8], usize),
    (v, prog): (&View<'_>, &dyn Program),
    (f, live, leaving): (FrameRef, u8, bool),
    moved: &mut [u64; MAX_WORDS],
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let s = slots.len();
    let b = base(s);
    if usize::from(f.size) <= b {
        return Ok(());
    }
    let bf = zone::battlefield(n);
    let tail = frames
        .get(usize::from(f.at) + b..usize::from(f.at) + usize::from(f.size))
        .unwrap_or(&[]);
    for &[lo, hi_b, chosen, _] in tail.as_chunks::<4>().0 {
        let sp1 = u16::from_le_bytes([lo, hi_b]);
        if sp1 == 0 {
            break;
        }
        let si = usize::from(sp1 - 1);
        if word_has(moved, si) {
            continue;
        }
        let Some(sl) = slots
            .get(si)
            .filter(|sl| sl.zone == bf && sl.status & status::PHASED_OUT == 0)
        else {
            continue;
        };
        let Some(e) = chars::get(v, si) else {
            continue;
        };
        let mask = legal_mask(live, e.controller(), sba_cand::is_siege(prog, &e));
        let o = ObjRef {
            slot: si as u16,
            incarnation: sl.incarnation,
        }
        .to_u32();
        if !leaving {
            let pick = if chosen != 0 && chosen <= 8 && mask & (1u8 << (chosen - 1)) != 0 {
                Some(chosen - 1)
            } else if mask != 0 && !asks(mask) {
                Some(mask.trailing_zeros() as u8)
            } else {
                None
            };
            if let Some(p) = pick.filter(|_| !kept(sl.cmdr)) {
                rows.push(
                    Event::new(K::Designate, 0)
                        .with_a(o)
                        .with_c(u32::from(designation::PROTECTOR) | (u32::from(p) + 1) << 8),
                )?;
            }
        } else if mask == 0 {
            let grave = pack_dest(zone::graveyard(usize::from(sl.owner())), Pos::Top);
            rows.push(Event::zone_move(0, o, grave, Cause::Sba))?;
            if let Some(w) = moved.get_mut(si / 64) {
                *w |= 1 << (si % 64);
            }
        }
    }
    Ok(())
}
