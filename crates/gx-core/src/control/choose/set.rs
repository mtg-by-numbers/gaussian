//! `gx-core::control::choose::set`: the set family's `Choose` kind
//! ([`super::kind::SET`]): the one card of a set register its caster casts
//! (CR 608.2g, 608.2d).
//!
//! `CAST` with `cast_flag::ONE` (`exec::sets`) suspends the `Resolve` frame
//! at the op, leaving set register `reg` holding exactly the castable
//! candidates, and `exec::choice::set_resolve` pushes a frame of this kind
//! above it. Like the library and object kinds it keeps a second slot bitset
//! after the pick set, the **candidates**, which [`begin`] fills from the
//! destination register: the register is the candidate list, so no filter
//! runs here. [`member`] is that marked bit.
//!
//! The one pick replaces the register ([`deliver_picks`]), so the op's re-run
//! over it tests that one card again and casts it; a candidate that changed
//! zone in between is no longer castable and the re-run ends with nothing
//! cast. A chooser that left delivers nothing (CR 800.4a: its cards left with
//! it) and the register empties, so the op ends the same way.
//!
//! `CHOOSE_HAND` in the `AMONG` mode poses the same kind over any set register
//! ("attach this to it" when "it" may be one of several tokens, CR 608.2d);
//! the routine reads the pick from the register. The ops that filled the register are the list's
//! source: when a player leaves while the pick is open they run once more ([`again`], CR 610.3,
//! 800.4a). They only read the game, and they are the ops of the one compiled text.
//!
//! Cost: one 8-byte copy per 64 slots when the choice is posed, and the same
//! on delivery; nothing on a resolution that poses no choice.

use gx_state::event::emit::set_tail;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::zone;
use gx_view::derive::{Buffer, View};

use super::{CKIND, DEST, Pick, REG, SEAT, SET, byte, has, set_bytes};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};

/// `ckind` bit on a `SET` choice: one known card is offered as a pick list
/// (`PICK` that card, `DONE` to decline; CR 608.2d, 702.88a, 702.75a), and
/// delivery writes `1` (picked) or `0` (declined or chooser departed) into
/// register `reg` of the destination `Resolve` frame rather than overwriting
/// a set register.
pub(crate) const BOOL_REG: u8 = 0x10;

/// The kind's picks are objects, not answers.
pub(super) const ANSWERS: bool = false;

/// Unused: the table's slot test has no frame. `choose::open_marked` asks
/// [`member`] for this kind instead.
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// Whether slot `i` is a candidate of the frame at `at`: a bit of the set
/// register [`begin`] copied in, which the `CAST` op had already tested
/// (CR 608.2g), of an object that is still there: a card whose owner left the
/// game while the question was open is nobody's to choose (CR 800.4a). The
/// delivery drops a pick by the same test (`delivery::drop_departed`).
pub(super) fn member<G: EmitStore>(g: &mut G, at: usize, i: usize) -> bool {
    let s = g.regions().slots.len();
    if byte(g, at + SET + set_bytes(s) + i / 8) & (1 << (i % 8)) == 0 {
        return false;
    }
    // Engine point (CR 800.4a): wrong, a card that left with its owner is still offered.
    if gx_state::mutant::on("shown-card-outlives-its-owner") {
        return true;
    }
    let r = g.regions();
    let n = r.n;
    if r.slots
        .get(i)
        .is_some_and(|sl| !matches!(zone::kind(sl.zone, n), zone::ZoneKind::None))
    {
        return true;
    }
    // CR 608.2h: a departed member of a trigger's event group (including a token that ceased to
    // exist) stays pickable while the trigger resolves.
    let Some(dest) = r
        .frames
        .get(at + DEST..at + DEST + 2)
        .and_then(|b| b.try_into().ok())
        .map(u16::from_le_bytes)
        .map(usize::from)
    else {
        return false;
    };
    let obj = r
        .frames
        .get(dest + super::super::resolve::OBJ..dest + super::super::resolve::OBJ + 4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .unwrap_or(0);
    if obj < crate::exec::SEAT_LIMIT {
        return false;
    }
    let ab = usize::from(ObjRef::from_u32(obj).slot);
    let Some((group_at, _)) = gx_state::event::emit::ability_group(r.slots, r.choices, ab) else {
        return false;
    };
    let Some((first, count)) = gx_state::event::stack_word::run(group_at) else {
        return false;
    };
    r.targets.get(first..first + count).is_some_and(|run| {
        run.iter().any(|&t| {
            let slot = if t.incarnation != 0 {
                t.slot
            } else {
                let row = usize::from(t.slot);
                let free = r
                    .lki_free
                    .get(row / 32)
                    .is_none_or(|w| w & (1 << (row % 32)) != 0);
                if free {
                    return false;
                }
                r.lki
                    .get(row)
                    .map_or(u16::MAX, |l| ObjRef::from_u32(l.old).slot)
            };
            usize::from(slot) == i
        })
    })
}

/// The row an object pick of `seat` becomes at a destination of kind
/// `dest`: none, the pick is delivered whole ([`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// Hands `seat`'s answer to the destination: none, the picks are objects.
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// Copies set register `reg` of the destination `Resolve` frame into the
/// frame's candidate bitset, where [`member`] reads it. The register's byte
/// offset is computed as `control::resolve::put_set` computes it; a register
/// past the destination frame's `k` is a bad frame.
pub(crate) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    dest: u16,
    reg: u8,
) -> Result<(), StepError> {
    copy::<false, J, L, G, C>(cx, at, dest, reg)
}

/// [`begin`], and with `AGAIN` the copy over a list the frame already holds.
fn copy<const AGAIN: bool, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    dest: u16,
    reg: u8,
) -> Result<(), StepError> {
    let tail = usize::from(dest) + FrameResolve::SIZE;
    if usize::from(reg) >= cx.read(tail + set_tail::K, 1) as usize {
        return Err(StepError::BadFrame(dest));
    }
    let s = cx.g.regions().slots.len();
    let len = s / 8;
    let src = tail + set_tail::SETS + usize::from(reg) * len;
    let dst = usize::from(at) + SET + set_bytes(s);
    for w in (0..len).step_by(8) {
        // The frame was pushed zeroed, so a list posed for the first time has nothing to read.
        let old = if AGAIN { cx.read(dst + w, 8) } else { 0 };
        // A list built again keeps the bit of a card that left the game: nobody is offered it
        // ([`member`]), and what each seat is shown of the question does not move (CR 402.3).
        let v = cx.read(src + w, 8) | departed(cx.g, w * 8, old);
        // Only a word that differs is written.
        if v != old {
            cx.set(dst + w, 8, v)?;
        }
    }
    Ok(())
}

/// Whether the `Choose` frame `f` is a pick among the objects of a set.
pub(in crate::control) fn is_open<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    byte(cx.g, usize::from(f.at) + CKIND) & 0x0f == super::kind::SET
}

/// The list of the open pick at `at` built again after a departure (CR 608.2d, 610.3, 800.4a): the
/// ops that filled its register run once more, so an object that came back is offered and one that
/// no longer passes is not. The picks already made stay while they are offered and legal together
/// ([`keep_offered_picks`]). A text that now jumps past its question asks it no more. No list is
/// built for a register that no filter filled.
pub(super) fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    let i = usize::from(at);
    let dest = cx.read(i + DEST, 2) as u16;
    let reg = byte(cx.g, i + REG);
    let resolve = cx.frame(dest).filter(|f| f.kind == FrameKind::Resolve);
    let Some((f, last)) = resolve.and_then(|f| Some((f, f.pc.checked_sub(1)?))) else {
        return Ok(());
    };
    let Some((start, (min, max), kept)) = crate::exec::choice::set_source(cx, f, last, reg) else {
        return Ok(());
    };
    // Engine point (CR 800.4a, 610.3): wrong, the list of a pick within a set is left as it was.
    if gx_state::mutant::on("set-list-not-built-again") {
        return Ok(());
    }
    let filled = crate::exec::choice::set_filled(cx, f, (start, last)) & !kept;
    for r in (0..32u8).filter(|r| filled >> r & 1 != 0) {
        crate::control::resolve::put_set(cx, dest, r, None)?;
    }
    let past = crate::control::resolve::run_again(cx, f, (start, last))?;
    // Engine point (CR 608.2d): wrong, a question the text now jumps past is still asked.
    if let Some(pc) = past
        && !gx_state::mutant::on("jumped-past-question-is-still-asked")
    {
        cx.set_pc(dest, pc)?;
        return cx.pop();
    }
    super::set_bounds(cx, at, min, max)?;
    copy::<true, J, L, G, C>(cx, at, dest, reg)?;
    let regs = crate::control::resolve::load_regs(cx, usize::from(dest));
    crate::exec::choice::leave_out(cx, f, at, (last, f.pc), reg, &regs)?;
    keep_offered_picks(cx, at)?;
    super::clamp_bounds(cx, at)
}

/// Takes back each pick of the frame at `at` whose object is not offered any more, and then every
/// pick when those left do not keep the pick's rule together: a value may have risen with the
/// departure, and no one of them is the one to drop (CR 608.2d, 800.4a).
fn keep_offered_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    let i = usize::from(at);
    take_back(cx, i, |cx, slot| !member(cx.g, i, slot))?;
    super::pull_chars(cx)?;
    // Engine point (CR 608.2d): wrong, picks that no longer keep the rule together are kept.
    let broken = !gx_state::mutant::on("picks-kept-past-their-rule")
        && (0..super::slots(cx.g)).any(|slot| {
            super::picked_slot(cx.g, i, slot) && !super::rule::fits(cx.g, &cx.d.view(), i, slot)
        });
    if broken {
        take_back(cx, i, |_, _| true)?;
    }
    Ok(())
}

/// Takes back each pick of the frame at `i` that `goes` names.
fn take_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
    mut goes: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, usize) -> bool,
) -> Result<(), StepError> {
    let mut gone = 0u8;
    for slot in 0..super::slots(cx.g) {
        if !super::picked_slot(cx.g, i, slot) || !goes(cx, slot) {
            continue;
        }
        let off = i + SET + slot / 8;
        let b = byte(cx.g, off);
        cx.set(off, 1, u64::from(b & !(1 << (slot % 8))))?;
        gone += 1;
    }
    if gone != 0 {
        let p = byte(cx.g, i + super::PICKED);
        cx.set(i + super::PICKED, 1, u64::from(p.saturating_sub(gone)))?;
    }
    Ok(())
}

/// The bits of `word`, the candidates from slot `first` on, whose object has left the game.
fn departed<G: EmitStore>(g: &mut G, first: usize, word: u64) -> u64 {
    if word == 0 {
        return 0;
    }
    let r = g.regions();
    (0..64).fold(0, |m, b| {
        let gone = (r.slots.get(first + b))
            .is_some_and(|s| matches!(zone::kind(s.zone, r.n), zone::ZoneKind::None));
        m | word & u64::from(gone) << b
    })
}

/// Marks the single candidate slot `slot` in the frame's candidate bitset
/// (for a [`BOOL_REG`] pick of one known card, CR 608.2d).
pub(crate) fn begin_one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    slot: u16,
) -> Result<(), StepError> {
    let s = cx.g.regions().slots.len();
    let i = usize::from(slot);
    if i >= s {
        return Err(StepError::BadSetup);
    }
    let dst = usize::from(at) + SET + set_bytes(s) + i / 8;
    let b = byte(cx.g, dst);
    cx.set(dst, 1, u64::from(b | (1 << (i % 8))))
}

/// Delivers the pick into set register `reg` of the destination `Resolve`
/// frame: one member, or the empty set when the chooser has left (CR 800.4a)
/// so the `CAST` op's re-run ends; with [`BOOL_REG`], writes `1` (picked) or
/// `0` (declined or departed) into register `reg`. Any other destination is
/// `Unbuilt`.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let dest = cx.read(at + DEST, 2) as u16;
    let reg = byte(cx.g, at + REG);
    let seat = byte(cx.g, at + SEAT);
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if kind != FrameKind::Resolve {
        return Err(StepError::Unbuilt(kind));
    }
    if byte(cx.g, at + CKIND) & BOOL_REG != 0 {
        let picked = has(cx.live_mask(), seat)
            && (0..super::slots(cx.g)).any(|i| super::picked_slot(cx.g, at, i));
        return crate::control::resolve::put_reg(cx, dest, reg, u32::from(picked));
    }
    let src = has(cx.live_mask(), seat).then_some(at + SET);
    crate::control::resolve::put_set(cx, dest, reg, src)
}
