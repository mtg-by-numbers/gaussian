//! `gx-scenario::run::engine::mutant::cr2_choose`: the wrong engines of the
//! wave-2 `choose` lane. Each reads a card's routine wrongly in
//! `program::cr2_choose` (a fixture, never a game); only this group's
//! mutations are active while one of them is.

use super::super::{Counts, Game, Layout, ScenarioTape};
use super::Before;
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control::{Ctx, FrameKind, game};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::journal::Full;
use gx_state::store::d04_control_stack::FrameGame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use std::any::Any;

group! {
    Cr2Choose;
    /// `CHOOSE_OBJ` asks the first seat alone: the other seats never choose
    /// (CR 101.4: every player chooses, the active player first).
    ApnapOneSeat,
    /// An optional step runs without asking its controller (CR 121.3, 608.2d).
    OptionalForced,
    /// A vote leaves out the player who started it: every other seat votes
    /// (CR 701.38a: each player votes, starting with a specified player).
    VoteSkipsStarter,
    /// A choice between two options is ignored: the first is always
    /// performed (CR 701.55a: the chosen option is performed).
    ChoiceIgnored,
    /// A spell's choices and draws start one seat after the active seat, as
    /// if the next seat in turn order were the active player (CR 121.2c, 101.4).
    ApnapStartsLate,
    /// A starting-game choice (the mulligan bottoms) is asked of the seat
    /// after the one whose turn it is (CR 101.4e).
    StartChoiceAskedLate,
    /// A seat's two choices at one time land in each other's place: the
    /// first pick is used as the second (CR 101.4c).
    ChoicesSwapped,
    /// Moving the top card of a library into a hand is treated as drawing it,
    /// emitting `Draw` and firing draw triggers (CR 121.5).
    MoveToHandIsDraw,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ApnapOneSeat, &["101.4a"]),
    (M::ApnapStartsLate, &["121.2c"]),
    (M::StartChoiceAskedLate, &["101.4e"]),
    (M::ChoicesSwapped, &["101.4c"]),
    (M::OptionalForced, &["121.3", "121.3a"]),
    (M::MoveToHandIsDraw, &["121.5"]),
    (M::VoteSkipsStarter, &["701.38", "701.38a"]),
    (M::ChoiceIgnored, &["701.55", "701.55a"]),
];

impl super::hooks::Hooks for M {
    /// [`M::OptionalForced`]: `op DRAW ... may` draws without asking its
    /// seat (the card-table routines are rewritten in `program::cr2_choose`).
    /// [`M::MoveToHandIsDraw`]: `op MOVE` on the top card of its owner's
    /// library runs `DRAW` for that seat instead (CR 121.5).
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::OptionalForced if code == Opcode::Draw => {
                let op = Instr::new(code, Arg::Reg(0), Arg::Reg(1), Arg::None)
                    .encode()
                    .ok()?;
                g.exec(regs[0] as u8, *regs, &[op, Op::ZERO]).ok()?.ok()?;
                Some(1)
            }
            M::MoveToHandIsDraw if code == Opcode::Move => {
                let obj = ObjRef::from_u32(regs[0]);
                let owner = {
                    let r = g.g.regions();
                    let si = store::resolve(r.slots, obj)?;
                    let owner = usize::from(r.slots.get(usize::from(si))?.owner());
                    let top = zone::segment(r.order, r.zones, r.index, zone::library(owner))
                        .first()
                        .copied();
                    (top == Some(si)).then_some(owner)?
                };
                let draw = Instr::new(Opcode::Draw, Arg::Reg(0), Arg::Reg(1), Arg::None)
                    .encode()
                    .ok()?;
                let mut draw_regs = [0u32; 8];
                draw_regs[0] = owner as u32;
                draw_regs[1] = 1;
                g.exec(owner as u8, draw_regs, &[draw, Op::ZERO]).ok()?.ok()?;
                Some(1)
            }
            _ => None,
        }
    }

    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        if self == M::StartChoiceAskedLate {
            let _ = start_late(g);
        }
        let z = gx_state::zone::stack(g.n());
        let r = g.g.regions();
        let stack = gx_state::zone::header_of(r.index, z).map_or(0, |h| r.zones[h].len as usize);
        Some(Box::new(stack))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let was = saved.and_then(|s| s.downcast_ref::<usize>()).copied();
        let seats = g.n().max(1) as u8;
        // Once, in the action that puts the first object on the stack.
        if self == M::ApnapStartsLate {
                let z = gx_state::zone::stack(g.n());
                let p = g.g.regions();
                let now = gx_state::zone::header_of(p.index, z).map_or(0, |h| p.zones[h].len as usize);
                if was == Some(0) && now > 0 {
                    p.turn_plan.active = (p.turn_plan.active + 1) % seats;
                    if let Some(a) = p.header.seat_fields.get_mut(offset_of!(SeatHeader, active)) {
                        *a = (*a + 1) % seats;
                    }
                }
            }
        Ok(())
    }
}

/// Before the last seat's keep ends the mulligans: the starting seat moves
/// on one seat, so the bottoms are asked from the wrong seat (CR 101.4e).
fn start_late<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let n = g.n().max(1) as u64;
    g.control(|g, d, log, env| {
        let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
        let Some(f) = cx.top() else { return Ok(()) };
        if f.kind != FrameKind::Game || f.pc != game::pc::MULLIGAN {
            return Ok(());
        }
        let at = f.at as usize;
        let live = cx.live_mask();
        let kept = cx.read(at + offset_of!(FrameGame, reserve), 1) as u8 & live;
        if kept.count_ones() + 1 == live.count_ones() {
            let start = cx.read(at + offset_of!(FrameGame, start), 1);
            cx.set(at + offset_of!(FrameGame, start), 1, (start + 1) % n)?;
        }
        Ok(())
    })
}
