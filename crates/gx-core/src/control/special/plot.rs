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
//! - **The top card of the library.** A rule may let its player plot that card, and may give it plot for its
//!   mana cost (`player_rule::kind::PLOTS_TOP`): [`add_top`] puts it beside the hand's cards. The cost given is
//!   an action of its own (`GIVEN_PLOT`, key [`COST_KEY_GIVEN_PLOT`]) beside [`COST_KEY_PLOT`]'s, for a card
//!   with plot is plotted for either cost. An X in it is 0. The card leaves once its cost is paid, so the next
//!   one is seen after that.
//!
//! Cost: nothing unless the program has a plot card; then one test of the
//! hand's cards per listing (the suspend walk's).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::player_rule::plots;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{Afford, affordable, land};
use crate::control::activate::costs::reduce::price;
use crate::control::cast::origin::top_permit;
use crate::control::step::id::{MAIN1, MAIN2};

/// Synthetic cost-ability key of plot's special action, from the engine
/// mark registry.
pub use crate::marks::routine::{COST_KEY_GIVEN_PLOT, COST_KEY_PLOT};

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

/// Whether the special action `kind` plots a card for the cost a rule gives it, or for its own; `None` for any
/// other action.
pub(in crate::control) fn way(kind: u8) -> Option<bool> {
    match u32::from(kind) {
        land::action::PLOT => Some(false),
        land::action::GIVEN_PLOT => Some(true),
        _ => None,
    }
}

/// The key of the cost of [`way`] `given`.
const fn key_of(given: bool) -> u16 {
    if given {
        COST_KEY_GIVEN_PLOT
    } else {
        COST_KEY_PLOT
    }
}

/// The plot cost of `card` and its symbols to announce: its own, or its mana cost when `given` (CR 202.1). `None`
/// with none (CR 118.6, 202.1b).
fn cost_of(prog: &dyn gx_view::derive::Program, card: u16, given: bool) -> Option<(Pips, &[Leg])> {
    if !given {
        return Some((prog.plot_cost(card)?, prog.plot_flex(card)));
    }
    if prog.face(card, 0).no_cost {
        return None;
    }
    // The frame adds the mana cost with its symbols to such an ability (`activate::source_cost`).
    match super::mana_legs(prog, card) {
        [] => Some((prog.spell(card, 0)?.cost, &[])),
        legs => Some(([0; 8], legs)),
    }
}

/// The synthetic cost-only ability of plotting card `card`: its plot cost,
/// then [`ROUTINE`]; `None` when the card has no plot cost.
fn ability_of(prog: &dyn gx_view::derive::Program, card: u16, given: bool) -> Option<Ability<'_>> {
    let (cost, legs) = cost_of(prog, card, given)?;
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
            routine: key_of(given),
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        },
        // CR 107.4e, 602.2b: its hybrid and Phyrexian symbols, announced.
        costs: legs,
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
    key: u16,
) -> Option<Ability<'p>> {
    let src = super::frame_source(cx, f);
    let si = gx_state::store::resolve(cx.g.regions().slots, src)?;
    let card = cx.g.regions().slots.get(usize::from(si))?.card;
    let ab = ability_of(cx.env.derive.prog, card, key == COST_KEY_GIVEN_PLOT)?;
    priced(cx, si, ab).ok()
}

/// `ab`, the cost of plotting the card in `slot`, with what other objects change in it: read for a card in a hand
/// alone, as the changes of it say (CR 601.2f, 702.170a).
fn priced<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: Ability<'p>,
) -> Result<Ability<'p>, StepError> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot));
    let (owner, zone) = s.map_or((0, 0), |s| (s.owner(), s.zone));
    // Engine point (CR 601.2f): wrong, a card plotted from a library costs less too.
    let anywhere = gx_state::mutant::on("plot-cost-less-from-a-library");
    if !prog.has_cost_mods() || zone != zone::hand(usize::from(owner)) && !anywhere {
        return Ok(ab);
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    Ok(price(cx.g, &v, prog, (owner, slot), ab))
}

/// Whether `seat` may plot the card in `slot` now and can pay its plot cost
/// (CR 702.170a): its own main phase with the stack empty, the card in its
/// hand, or on top of its library where a rule says so, with a plot cost: the one given with `given`. `pot` caches the seat's mana potential across a
/// listing.
pub(super) fn now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, given): (u16, bool),
    pot: &mut Option<Afford>,
) -> Result<bool, StepError> {
    let (card, zone, ok) = {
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
        (s.card, s.zone, turn_ok)
    };
    let ok = ok
        && if zone == zone::hand(usize::from(seat)) {
            !given
        } else {
            cx.env.derive.prog.plots_from_top() && from_top(cx, seat, slot, given)?
        };
    let prog = cx.env.derive.prog;
    // Engine point (CR 702.170a): wrong, a card with plot is plotted from there only for the cost given.
    let own_lost = !given
        && zone == zone::library(usize::from(seat))
        && gx_state::mutant::on("top-card-own-plot-lost");
    let ok = ok && !own_lost;
    let Some((cost, legs)) = (if ok { cost_of(prog, card, given) } else { None }) else {
        return Ok(false);
    };
    let key = key_of(given);
    let cost = priced(cx, slot, super::ability_for(cost, key, legs, false))?.cost;
    affordable(cx, (seat, key), (slot, cost, legs), pot)
}

/// Whether `seat` may plot the card in `slot` as the top card of its library (CR 116.2k), and with `given` a rule
/// gives that card plot for its mana cost.
fn from_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    given: bool,
) -> Result<bool, StepError> {
    if top_of(cx, seat) != Some(slot) {
        return Ok(false);
    }
    let says = top_permit::plots(cx, seat, slot)?;
    // Engine point (CR 702.170a): wrong, a card without plot of its own is not plotted from there.
    let has = says & plots::HAS != 0 && !gx_state::mutant::on("top-card-has-no-plot");
    Ok(says & plots::MAY != 0 && (has || !given))
}

/// The top card of `seat`'s library.
fn top_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<u16> {
    let r = cx.g.regions();
    let library = (zone::library(usize::from(seat)), r.n);
    zone::cards(r.order, r.zones, r.index, r.slots, library).next()
}

/// Adds the top card of `seat`'s library to `walk` when a rule lets the seat plot it, in the seat's own turn.
pub(super) fn add_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut crate::control::cast::SlotWalk,
) -> Result<(), StepError> {
    if cx.g.regions().turn_plan.active == seat
        && let Some(slot) = top_of(cx, seat)
        && from_top(cx, seat, slot, false)?
    {
        walk.insert(slot);
    }
    Ok(())
}

/// Plots the card in `slot` for `seat`: pays its plot cost and exiles it
/// face up through a cost-only `Activate` frame (CR 116.2k, 116.3,
/// 702.170a).
pub(in crate::control) fn act<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, given): (u16, bool),
) -> Result<(), StepError> {
    if !now(cx, seat, (slot, given), &mut None)? {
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
    let card = card_of(cx, slot)?;
    let legs = cost_of(cx.env.derive.prog, card, given).map_or(&[][..], |(_, legs)| legs);
    super::push_cost_frame(cx, seat, src, (key_of(given), legs))
}

/// The card in `slot`.
fn card_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u16, StepError> {
    let s = cx.g.regions().slots.get(usize::from(slot));
    s.map(|s| s.card).ok_or(StepError::OutOfRange)
}
