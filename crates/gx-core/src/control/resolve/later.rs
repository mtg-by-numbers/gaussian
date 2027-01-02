//! `gx-core::control::resolve::later`: the text a resolving spell still owes
//! when its stack object is gone (CR 608.2m): a fused spell's right half (CR
//! 702.102d) and the spliced texts not begun (CR 702.47b). Design:
//! [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Splice".
//!
//! While the spell is on the stack its slot tells the right half and its
//! targets run holds every part's targets. Both go with it when its own text
//! moves it. So [`keep`] writes them just before, as link rows of the spell
//! (`LATER_TEXT`, `LATER_SEAT`, `LATER_OBJECT`), which stay when their owner is
//! gone, as the `SPLICE_i` marks do; [`next`] turns the frame to the next part
//! from those rows and frees them. A departure (CR 800.4a) leaves the slot of
//! what resolves until its text has ended ([`departing`]).
//!
//! A target is kept by its place from the end of the run, so a part's place
//! follows from the parts still owed. An illegal or unchosen one is not kept.
//!
//! Cost: a spell with one text pays one compare at first entry and one slot
//! read at its end; the rest is out of line.

use core::mem::offset_of;

use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode, d02_ir_program_filters::Op};
use gx_state::event::{EmitStore, Event, EventKind as K, emit::LINK_BY_VALUE, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_view::derive::Program;

use super::super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, cast};
use super::{FLAGS, HALF_DEAD, OBJ, flag, fused, splice};
use crate::exec::{SEAT_LIMIT, UNCHOSEN};
use crate::marks::{link, used_rows};
use crate::trigger::link::tag;

/// The header's `routine` in a `Resolve` frame.
const ROUTINE: usize = offset_of!(FrameResolve, routine);

/// Engine point (CR 608.2m): wrong, a spell gone from the stack has no later text.
#[inline(always)]
fn lost() -> bool {
    gx_state::mutant::on("later-text-lost")
}

/// The first live link row of `o` with id `id` whose value passes `f`.
fn row<G: EmitStore + ?Sized>(
    g: &mut G,
    o: ObjRef,
    id: u16,
    f: impl Fn(u16) -> bool,
) -> Option<(usize, u16)> {
    let r = g.regions();
    used_rows(r.links_free, r.links.len()).find_map(|j| {
        let rec = r.links.get(j)?;
        (rec.owner == o.to_u32() && rec.link == id && f(rec.value)).then_some((j, rec.value))
    })
}

/// The target kept `e` places from the end of the run (1 the last), with its row.
fn kept<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, e: usize) -> Option<(usize, u32)> {
    if let Some((j, v)) = row(g, o, link::LATER_SEAT, |v| usize::from(v & 0xFF) == e) {
        return Some((j, u32::from(v >> 8)));
    }
    let id = link::LATER_OBJECT.0 + u16::try_from(e.checked_sub(1)?).ok()?;
    if id > link::LATER_OBJECT.1 {
        return None;
    }
    let (j, v) = row(g, o, id, |v| v != 0)?;
    // The tag has the low four bits of the incarnation: the object is the one
    // with those bits the slot held last (CR 400.7, 608.2h).
    let slot = v & 0x0FFF;
    let now = g.regions().slots.get(usize::from(slot))?.incarnation;
    let incarnation = now.wrapping_sub(now.wrapping_sub(v >> 12) & 0x000F);
    Some((j, ObjRef { slot, incarnation }.to_u32()))
}

/// Whether the text `ops` may move its own spell off the stack.
pub(super) fn moves_itself(ops: &[Op]) -> bool {
    ops.iter().filter_map(|w| Instr::decode(*w).ok()).any(|i| {
        i.args.contains(&Arg::Ctx(Slot::Source))
            && (matches!(i.op, Opcode::Load | Opcode::SetAdd)
                || i.op.info().emits & K::ZoneMove.mask() != 0)
    })
}

/// The spell `o` of the `Resolve` frame `f` is about to leave the stack: the
/// parts of its text not begun, with their targets still legal at the recheck
/// (CR 608.2b), are written as link rows, and a fused spell's frame names the
/// half that runs. Nothing for a spell with no later part.
#[cold]
#[inline(never)]
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    if lost() {
        return Ok(());
    }
    let (at, prog) = (f.at as usize, cx.env.derive.prog);
    let fl = cx.read(at + FLAGS, 1) as u8;
    let (whole, card, run) = {
        let r = cx.g.regions();
        let Some(s) = gx_state::store::resolve(r.slots, o)
            .and_then(|si| r.slots.get(usize::from(si)))
            .filter(|s| s.stack_source == 0)
        else {
            return Ok(());
        };
        let run = stack_word::run(s.targets_at).map_or(0, |(_, n)| n);
        (super::effect_of(prog, s), fused::card_of(s), run)
    };
    let Some(whole) = whole else {
        return Ok(());
    };
    // The places of the later parts' targets, and the run place bit 0 of
    // `half_dead` is for: the spliced parts', and a right half's before them.
    let main = whole.targets.len().min(8);
    let owed = splice::owed(cx.g, prog, o);
    let (mut from, mut base) = (run.saturating_sub(owed).max(main), main);
    if let Some(card) = card.filter(|_| fl & flag::SPLICED_PART == 0) {
        let now = fused::half(prog, card, fl, whole);
        if cx.read(at + ROUTINE, 2) != u64::from(now.routine) {
            cx.set(at + ROUTINE, 2, u64::from(now.routine))?;
        }
        if fl & flag::RIGHT_HALF == 0 {
            let right = fused::half(prog, card, fl | flag::RIGHT_HALF, whole);
            let b = cx.batch()?;
            let v = u32::from(link::LATER_TEXT) | u32::from(right.routine) << 16;
            let ev = Event::new(K::LinkSet, b).with_a(o.to_u32()).with_b(v);
            cx.emit_with(&ev, &[])?;
            let n1 = now.targets.len().min(8);
            (from, base) = (n1, n1);
        }
    }
    let (t, half) = (
        cast::targets_of(cx.g, o, 8),
        cx.read(at + HALF_DEAD, 1) as u8,
    );
    for i in from..run.min(t.len()) {
        let v = t.get(i).copied().unwrap_or(UNCHOSEN);
        if v == UNCHOSEN || u32::from(half) >> (i - base) & 1 != 0 {
            continue;
        }
        let e = (run - i) as u32;
        let (id, value, cause) = if v < SEAT_LIMIT {
            (u32::from(link::LATER_SEAT), v << 8 | e, LINK_BY_VALUE)
        } else {
            (
                u32::from(link::LATER_OBJECT.0) + e - 1,
                u32::from(tag(v)),
                0,
            )
        };
        let b = cx.batch()?;
        let ev = Event::new(K::LinkSet, b)
            .with_a(o.to_u32())
            .with_b(id | value << 16)
            .with_cause(cause);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// The next part of `o` begins while the spell is still on the stack: what [`keep`]
/// wrote because the part before might have moved it is freed, so no part is
/// run a second time (CR 702.102d, 702.47b).
#[cold]
#[inline(never)]
pub(super) fn forget<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    // Engine point (CR 702.102d): wrong, a kept part runs again after it has run.
    if gx_state::mutant::on("later-text-twice") {
        return Ok(());
    }
    // One row for the text and one for each of at most eight targets.
    for _ in 0..=8 {
        let r = cx.g.regions();
        let kept = used_rows(r.links_free, r.links.len()).find(|&j| {
            r.links.get(j).is_some_and(|l| {
                l.owner == o.to_u32() && (link::LATER_TEXT..=link::LATER_OBJECT.1).contains(&l.link)
            })
        });
        let Some(j) = kept else {
            break;
        };
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::LinkClear, b).with_c(j as u32), &[])?;
    }
    Ok(())
}

/// The slots of the spells and abilities that [`departing`] leaves: more than one while a routine
/// runs in place of a draw that a resolving spell or another routine makes (CR 614.11).
#[derive(Clone, Copy)]
pub(in crate::control) struct Held([u64; gx_state::store::n8::S.div_ceil(64)]);

impl Held {
    pub(in crate::control) const NONE: Held = Held([0; gx_state::store::n8::S.div_ceil(64)]);

    /// Whether slot `i` is one of them.
    pub(in crate::control) fn has(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
    }

    fn add(&mut self, i: usize) {
        // Engine point (CR 608.2m): wrong, only the spell whose draw was replaced stays.
        if gx_state::mutant::on("departed-routine-goes-with-its-player") {
            *self = Held::NONE;
        }
        if let Some(w) = self.0.get_mut(i / 64) {
            *w |= 1 << (i % 64);
        }
    }
}

/// Seats `mask` left the game and their objects are about to (CR 800.4a): the
/// slot of each resolving spell or ability that one of them owns or controls.
/// It resolves fully (CR 608.2m): the rest of its text reads its X, kicks,
/// choices and targets, or its source, amount and event objects, from the stack
/// object, so the departure leaves it and the frame removes it when the text
/// has ended (CR 608.2n), before any player gets priority. Until then it has
/// ceased to exist for every other reader (`zone::ceased`). One walk of the
/// control stack, on a departure only.
#[cold]
#[inline(never)]
pub(in crate::control) fn departing<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<Held, StepError> {
    let mut at = cx.top();
    let mut held = Held::NONE;
    for _ in 0..=u8::MAX {
        let Some(f) = at else {
            break;
        };
        let base = f.at as usize;
        if f.kind == FrameKind::Resolve {
            let o = ObjRef::from_u32(cx.read(base + OBJ, 4) as u32);
            let fl = cx.read(base + FLAGS, 1) as u8;
            let r = cx.g.regions();
            let seen = gx_state::store::resolve(r.slots, o)
                .and_then(|si| Some((usize::from(si), r.slots.get(usize::from(si))?)));
            if fl & flag::RECHECKED == 0 || fl & flag::LEAVING != 0 {
                // Nothing of its text is left to do, or it has not begun.
            } else if let Some((si, s)) = seen {
                let ability = s.stack_source != 0;
                let owner = if ability { 0 } else { seat_bit(s.owner()) };
                // Engine points (CR 608.2m): wrong, what resolves goes as its controller leaves: an ability is
                // over, and a spell's text goes on without what was chosen for it as it was cast.
                let lost = gx_state::mutant::on("departed-ability-text-lost")
                    || !ability && gx_state::mutant::on("departed-spell-values-lost");
                if mask & (seat_bit(s.controller()) | owner) != 0 && !lost {
                    held.add(si);
                }
            }
        }
        if f.below == gx_state::event::emit::frame::NONE_BELOW {
            break;
        }
        at = cx.frame(f.below);
    }
    Ok(held)
}

fn seat_bit(s: u8) -> u8 {
    1u8.checked_shl(u32::from(s)).unwrap_or(0)
}

/// The text of `o`, gone from the stack, has ended: the frame turns to the
/// next part [`keep`] kept (CR 608.2m), or `None` when none is left.
#[cold]
#[inline(never)]
pub(super) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<Option<Flow>, StepError> {
    let prog: &dyn Program = cx.env.derive.prog;
    if lost() {
        return Ok(None);
    }
    let right = row(cx.g, o, link::LATER_TEXT, |v| v != 0);
    let found = match right {
        Some((j, routine)) => prog.spell_by_routine(routine).map(|sp| (j, sp)),
        None => splice::first(cx.g, prog, o).map(|(_, j, sp)| (j, sp)),
    };
    let Some((j, sp)) = found else {
        return Ok(None);
    };
    let n = sp.targets.len().min(8);
    // The targets of the spliced parts not begun, after those of a right half before them.
    let owed = splice::owed(cx.g, prog, o) + right.map_or(0, |_| n);
    let (mut regs, mut dead) = ([0u32; 8], 0u8);
    for (r, v) in regs.iter_mut().enumerate().take(n) {
        let Some((j, t)) = kept(cx.g, o, owed.saturating_sub(r)) else {
            dead |= 1 << r;
            continue;
        };
        *v = t;
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::LinkClear, b).with_c(j as u32), &[])?;
    }
    splice::begin(cx, f, (regs, dead), (sp.routine, j)).map(Some)
}
