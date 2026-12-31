//! `gx-core::control::special::foretell`: foretell's special action
//! (CR 116.2h, 702.143a, 702.143b): "Any time a player has priority during
//! their turn, that player may pay {2} and exile a card with foretell from
//! their hand face down."
//!
//! - **Listing.** At a `Priority` decision during the holder's own turn, each
//!   card in its hand whose program has a foretell cost
//!   (`Program::foretell_cost`) is offered while the seat can pay {2}, as
//!   `code(SPECIAL, operand(slot, FORETELL))`, merged with the other special
//!   actions by `special::suspend::list` (canonical code order).
//! - **Action.** [`act`] pushes the cost-only `Activate` frame the
//!   turn-face-up and suspend use, with key [`COST_KEY_FORETELL`]: its
//!   synthetic ability pays {2}, then its routine runs at `COMMIT`:
//!   `LOAD r0, ctx.source; FORETELL r0; RET` (`exec` `FORETELL`: the card goes
//!   to exile face down, marked foretold with the turn). No stack object is
//!   made and the player keeps priority (CR 116.3, 702.143b).
//!
//! Cost: nothing unless the program has a foretell card; then one test of
//! the hand's cards per listing (the suspend walk's).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{Afford, affordable};

/// Synthetic cost-ability key of foretell's special action, from the engine
/// mark registry.
pub use crate::marks::routine::COST_KEY_FORETELL;

/// The action's cost, {2} (CR 702.143a): generic is the last pip.
const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];

/// `LOAD r0, ctx.source; FORETELL r0; RET`.
const ROUTINE: [Op; 3] = [
    Op::new(
        Opcode::Load,
        Mode::Reg as u8 | (Mode::Ctx as u8) << 2,
        0,
        OpCtx::Source as u16,
        0,
    ),
    Op::new(Opcode::Foretell, Mode::Reg as u8, 0, 0, 0),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The synthetic cost-only ability of foretelling a card.
const ABILITY: Ability<'static> = Ability {
    any_player: false,
    cost: TWO,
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
        routine: COST_KEY_FORETELL,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    },
    costs: &[],
    identity: 0,
    zone: 0,
};

/// The synthetic cost ability of the foretell `Activate` frame `f`: its
/// source must still be a card with foretell.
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
    // Engine point (CR 702.143): foretelling costs {1}, not {2}.
    let mut a = ABILITY;
    if gx_state::mutant::on("foretell-costs-one") {
        a.cost = [0, 0, 0, 0, 0, 0, 0, 1];
    }
    cx.env.derive.prog.foretell_cost(card).map(|_| a)
}

/// Whether `seat` may foretell the card in `slot` now and can pay {2}
/// (CR 702.143a): its own turn, the card in its hand with a foretell cost.
/// `pot` caches the seat's mana potential across a listing.
pub(super) fn now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    pot: &mut Option<Afford>,
) -> Result<bool, StepError> {
    let (card, ok) = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return Ok(false);
        };
        // The wrong engine (scoped point `ForetellAnyTurn`) offers it on
        // another seat's turn too.
        let turn_ok = r.turn_plan.active == seat || gx_state::mutant::on("foretell-any-turn");
        (s.card, turn_ok && s.zone == zone::hand(usize::from(seat)))
    };
    if !ok || cx.env.derive.prog.foretell_cost(card).is_none() {
        return Ok(false);
    }
    affordable(cx, (seat, COST_KEY_FORETELL), (slot, TWO, &[]), pot)
}

/// Foretells the card in `slot` for `seat`: pays {2} and exiles it face down
/// through a cost-only `Activate` frame (CR 116.2h, 116.3, 702.143a).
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
    super::push_cost_frame(cx, seat, src, (COST_KEY_FORETELL, &[]))
}
