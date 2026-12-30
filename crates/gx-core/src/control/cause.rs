//! `gx-core::control::cause`: the spell or ability that causes what happens now (CR 608.2, 601.2h,
//! 602.2b, 614.6), read of the control stack, so nothing is stored. Every "a spell or ability causes"
//! asks here: a trigger's condition (`gx_prog::spell::cond::CAUSED`) and a discard's replacement.
//!
//! It is the innermost of these: the spell or ability that resolves, the spell being cast or the
//! ability being activated, whose cost is what is paid, and a mana ability, which uses no stack
//! (CR 605.3b). A cost that an instruction makes (`flag::COST_ONLY`) is that instruction's. What a
//! replacement effect puts in the place of an event has the cause of that event (CR 614.6), but for a
//! routine run in place of a draw, which the effect's own permanent causes. A turn-based action, a
//! state-based action and a special action are caused by none.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::{Program, View};

use super::activate::flag;
use super::{FrameKind, frame_at};

/// A spell or ability that causes an event.
#[derive(Clone, Copy)]
pub(crate) struct Cause {
    /// Who controls it.
    pub(crate) seat: u8,
    /// Its object on the stack, 0 for an ability that has none.
    pub(crate) obj: u32,
}

/// What causes the events of now, or `None` when no spell or ability does.
#[cold]
#[inline(never)]
pub(crate) fn now<G: EmitStore + ?Sized>(g: &mut G, v: &View<'_>) -> Option<Cause> {
    let r = g.regions();
    let (frames, used) = (r.frames, r.control.used);
    let mut f = frame_at(frames, used, r.control.top).filter(|_| r.control.depth != 0)?;
    let byte = |at: usize| frames.get(at).copied();
    let word = |at: usize| {
        let b = frames.get(at..at + 4)?;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    };
    // Engine point (CR 601.2h): wrong, a cost has the cause of what is under it.
    let own_cost = || !gx_state::mutant::on("cost-is-caused-by-what-resolves");
    loop {
        let at = usize::from(f.at);
        match f.kind {
            FrameKind::Resolve => {
                let (seat, obj) = (offset_of!(FrameResolve, ctl), offset_of!(FrameResolve, obj));
                let of = Cause {
                    seat: byte(at + seat)?,
                    obj: word(at + obj)?,
                };
                return Some(in_place_of_a_draw(g, v).unwrap_or(of));
            }
            FrameKind::Cast if own_cost() => {
                return Some(Cause {
                    seat: byte(at + offset_of!(CastFrame, seat))?,
                    obj: word(at + offset_of!(CastFrame, obj))?,
                });
            }
            FrameKind::Activate
                if byte(at + super::activate::FLAGS)? & flag::COST_ONLY == 0 && own_cost() =>
            {
                return Some(Cause {
                    seat: byte(at + offset_of!(CastFrame, seat))?,
                    obj: 0,
                });
            }
            FrameKind::Cast
            | FrameKind::Activate
            | FrameKind::Choose
            | FrameKind::Replace
            | FrameKind::TriggerOrder => f = frame_at(frames, used, f.below)?,
            _ => return None,
        }
    }
}

/// Whether the player `seat` is activating a craft ability (CR 602.2, 702.167a): one is open on the control
/// stack, whatever is done for its cost, a mana ability too (CR 602.2b, 605.3a). An ability with a part that
/// exiles materials is one.
#[cold]
#[inline(never)]
pub(crate) fn crafting<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, seat: u8) -> bool {
    let r = g.regions();
    let (frames, used) = (&*r.frames, r.control.used);
    let top = frame_at(frames, used, r.control.top).filter(|_| r.control.depth != 0);
    let craft = |at: usize| {
        let by = frames.get(at + offset_of!(CastFrame, seat)).copied();
        let ab = at + super::activate::ABILITY;
        let routine = frames.get(ab..ab + 2).and_then(|b| b.try_into().ok());
        let ab = routine.and_then(|b| prog.ability_by_routine(u16::from_le_bytes(b)));
        // Engine point (CR 602.2, 702.167a): wrong, any ability is a craft ability.
        ab.is_some_and(|ab| {
            gx_state::mutant::on("crafting-is-any-activation")
                || ab.costs.iter().any(|l| l.kind == spell_legs::CRAFT_EXILE)
        }) && by == Some(seat)
    };
    core::iter::successors(top, |f| frame_at(frames, used, f.below))
        .any(|f| f.kind == FrameKind::Activate && craft(usize::from(f.at)))
}

/// The cause of what a routine does in place of a draw, when that is what resolves: the ability of the
/// permanent whose routine it is, and not of the player who would draw, whose routine it is while it runs
/// (CR 109.5, 614.6).
fn in_place_of_a_draw<G: EmitStore + ?Sized>(g: &mut G, v: &View<'_>) -> Option<Cause> {
    let of = super::replace::cause(g)?;
    // Engine point (CR 614.6; wrong): the player who would draw causes what is done in its place.
    if gx_state::mutant::on("draw-routine-discard-by-the-drawer") {
        return None;
    }
    let seat = crate::replace::source_controller(g, v, of)?;
    Some(Cause { seat, obj: 0 })
}
