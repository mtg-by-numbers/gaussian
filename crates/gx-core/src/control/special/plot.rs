//! `gx-core::control::special::plot`: plot's special action (CR 116.2k,
//! 702.170a, 702.170b): "Any time you have priority during your main phase
//! while the stack is empty, you may exile this card from your hand and pay
//! [cost]. It becomes a plotted card."
//!
//! - **Listing.** At a `Priority` decision during the holder's own main
//!   phase with the stack empty, each card in its hand whose program has a
//!   plot cost (`Program::plot_cost`) is offered while the seat can pay that
//!   cost, as `code(SPECIAL, operand(slot, PLOT))`, merged with the other
//!   special actions by `special::suspend::list` (canonical code order).
//! - **Action.** [`act`] pushes the cost-only `Activate` frame the
//!   turn-face-up, suspend and foretell use, with key [`COST_KEY_PLOT`]: its
//!   synthetic ability pays the plot cost, then its routine runs at `COMMIT`:
//!   `LOAD r0, ctx.source; PLOT r0; RET` (`exec` `PLOT`: the card goes to
//!   exile face up, marked plotted with the turn). No stack object is made
//!   and the player keeps priority (CR 116.3, 702.170b).
//!
//! Cost: nothing unless the program has a plot card; then one test of the
//! hand's cards per listing (the suspend walk's).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::affordable_legs;
use crate::control::step::id::{MAIN1, MAIN2};

/// Synthetic cost-ability key of plot's special action, from the engine
/// mark registry.
pub use crate::marks::routine::COST_KEY_PLOT;

/// `LOAD r0, ctx.source; PLOT r0; RET`.
const ROUTINE: [Op; 3] = [
    Op::new(
        Opcode::Load,
        Mode::Reg as u8 | (Mode::Ctx as u8) << 2,
        0,
        OpCtx::Source as u16,
        0,
    ),
    Op::new(Opcode::Plot, Mode::Reg as u8, 0, 0, 0),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The synthetic cost-only ability of plotting card `card`: its plot cost,
/// then [`ROUTINE`]; `None` when the card has no plot cost.
fn ability_of<'p>(prog: &'p dyn gx_view::derive::Program, card: u16) -> Option<Ability<'p>> {
    let cost = prog.plot_cost(card)?;
    Some(Ability {
        any_player: false,
        // The wrong engine (scoped point `PlotCostUnpaid`) pays nothing.
        cost: if gx_state::mutant::on("plot-cost-unpaid") {
            [0; 8]
        } else {
            cost
        },
        tap: false,
        mana: false,
        effect: Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            ops: &ROUTINE,
            consts: &[],
            regs: 1,
            timing: Timing::Instant,
            routine: COST_KEY_PLOT,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        },
        // CR 107.4e, 602.2b: its hybrid and Phyrexian symbols, announced.
        costs: prog.plot_flex(card),
        identity: 0,
        zone: 0,
    })
}

/// The synthetic cost ability of the plot `Activate` frame `f`: its source
/// must still be a card with plot.
pub(in crate::control) fn cost_ability<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    let src = super::frame_source(cx, f);
    let si = gx_state::store::resolve(cx.g.regions().slots, src)?;
    let card = cx.g.regions().slots.get(usize::from(si))?.card;
    ability_of(cx.env.derive.prog, card)
}

/// Whether `seat` may plot the card in `slot` now and can pay its plot cost
/// (CR 702.170a): its own main phase with the stack empty, the card in its
/// hand with a plot cost. `pot` caches the seat's mana potential across a
/// listing.
pub(super) fn now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    pot: &mut Option<crate::mana::Supply>,
) -> Result<bool, StepError> {
    let (card, ok) = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return Ok(false);
        };
        let main = matches!(r.turn_plan.cursor, MAIN1 | MAIN2);
        let empty = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty();
        // The wrong engine (scoped point `PlotAnyTime`) offers it whenever
        // its owner has priority during its turn.
        let when = (main && empty) || gx_state::mutant::on("plot-any-time");
        let turn_ok = r.turn_plan.active == seat && when;
        (s.card, turn_ok && s.zone == zone::hand(usize::from(seat)))
    };
    let prog = cx.env.derive.prog;
    let Some(cost) = (if ok { prog.plot_cost(card) } else { None }) else {
        return Ok(false);
    };
    affordable_legs(
        cx,
        (seat, COST_KEY_PLOT),
        (slot, cost, prog.plot_flex(card)),
        pot,
    )
}

/// Plots the card in `slot` for `seat`: pays its plot cost and exiles it
/// face up through a cost-only `Activate` frame (CR 116.2k, 116.3,
/// 702.170a).
pub(in crate::control) fn act<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<(), StepError> {
    if !now(cx, seat, slot, &mut None)? {
        return Err(StepError::OutOfRange);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    let src = ObjRef {
        slot,
        incarnation: inc,
    };
    let legs = cx.env.derive.prog.plot_flex(card_of(cx, slot)?);
    super::push_cost_frame(cx, seat, src, (COST_KEY_PLOT, legs))
}

/// The card in `slot`.
fn card_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u16, StepError> {
    let s = cx.g.regions().slots.get(usize::from(slot));
    s.map(|s| s.card).ok_or(StepError::OutOfRange)
}
