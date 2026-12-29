//! `gx-core::control::special::suspend`: suspend's special action (CR 116.2f,
//! 702.62a): "If you could begin to cast this card by putting it onto the
//! stack from your hand, you may pay [cost] and exile it with N time counters
//! on it. This action doesn't use the stack."
//!
//! - **Listing.** At a `Priority` decision the holder may suspend each card
//!   in its hand with suspend that it could begin to cast now
//!   (`cast::suspend::could_begin`: its timing, split second, CR 702.62c) and
//!   whose suspend cost it can pay, as `code(SPECIAL, operand(slot,
//!   SUSPEND))`. A program with no suspend card lists the special actions as
//!   before ([`list`]); with one, the hand's suspend codes are merged with
//!   the play-land and turn-face-up codes in ascending code order (canonical
//!   legal order).
//! - **Action.** [`act`] pushes the cost-only `Activate` frame the
//!   turn-face-up uses (`flag::NO_STACK | MARKED | COST_ONLY`, stage
//!   `TOTAL`, under an undo mark) with key [`COST_KEY_SUSPEND`]: its
//!   synthetic ability pays the suspend cost, then its routine runs at
//!   `COMMIT`: `LOAD r0, ctx.source; EXILE r0; ADD_COUNTERS r0, #TIME, #N;
//!   RET`. The card is exiled from its owner's hand, then the time counters
//!   go on the card in exile (the `EXILE` op follows it there, CR 400.7). No
//!   stack object is made and the player keeps priority (CR 116.3).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::sba_cand::counter;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{affordable_legs, land};
use crate::legal::{Sink, class, code};

/// Synthetic cost-ability key of suspend's special action, from the engine
/// mark registry.
pub use crate::marks::routine::COST_KEY_SUSPEND;

/// The most time counters the routine table puts on a card (`gx-compile`'s
/// `mech::suspend::MAX` refuses more).
pub const MAX: usize = 15;

/// Codes the merged listing holds of each kind; more is a counted stall.
const HELD: usize = 128;

const fn op(opcode: Opcode, modes: u8, a: u16, b: u16, c: u16) -> Op {
    Op::new(opcode, modes, a, b, c)
}

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// The 4-op routine that exiles `ctx.source` with `n` time counters.
const fn routine(n: u16) -> [Op; 4] {
    [
        op(
            Opcode::Load,
            REG | (Mode::Ctx as u8) << 2,
            0,
            OpCtx::Source as u16,
            0,
        ),
        op(Opcode::Exile, REG, 0, 0, 0),
        op(
            Opcode::AddCounters,
            REG | IMM << 2 | IMM << 4,
            0,
            counter::TIME as u16,
            n,
        ),
        op(Opcode::Ret, 0, 0, 0, 0),
    ]
}

/// [`routine`] for every count up to [`MAX`], by count.
static ROUTINES: [[Op; 4]; MAX + 1] = [
    routine(0),
    routine(1),
    routine(2),
    routine(3),
    routine(4),
    routine(5),
    routine(6),
    routine(7),
    routine(8),
    routine(9),
    routine(10),
    routine(11),
    routine(12),
    routine(13),
    routine(14),
    routine(15),
];

/// The synthetic cost-only ability of suspending card `card`: its cost, and
/// the routine with its time counters.
fn ability_of<'p>(prog: &'p dyn gx_view::derive::Program, card: u16) -> Option<Ability<'p>> {
    let (n, cost) = prog.suspend(card)?;
    // The wrong engine (scoped point `SuspendNoCounters`) exiles it bare.
    let n = if gx_state::mutant::on("suspend-no-counters") {
        0
    } else {
        usize::from(n)
    };
    Some(Ability {
        any_player: false,
        cost,
        tap: false,
        mana: false,
        effect: Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            ops: ROUTINES.get(n)?,
            consts: &[],
            regs: 1,
            timing: Timing::Instant,
            routine: COST_KEY_SUSPEND,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        },
        // CR 107.4e, 602.2b: its hybrid and Phyrexian symbols, announced.
        costs: prog.suspend_flex(card),
        identity: 0,
        zone: 0,
    })
}

/// The synthetic cost ability of the suspend `Activate` frame `f`.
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

/// The suspend cost of the card in `slot` when `seat` may suspend it now and
/// can pay it (the listing's and the action's one test).
fn cost_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    pot: &mut Option<crate::mana::Supply>,
) -> Result<Option<Pips>, StepError> {
    let Some(cost) = crate::control::cast::suspend::could_begin(cx, seat, slot)? else {
        return Ok(None);
    };
    let card = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card);
    let legs = card.map_or(&[][..], |c| cx.env.derive.prog.suspend_flex(c));
    Ok(affordable_legs(cx, (seat, COST_KEY_SUSPEND), (slot, cost, legs), pot)?.then_some(cost))
}

/// Collects the hand slots that may hold a suspend, foretell, or plot card in
/// one pass over `seat`'s hand segment (empty when none match `special_hand`).
fn collect_hand_special<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> crate::control::cast::SlotWalk {
    let mut walk = crate::control::cast::SlotWalk::empty();
    let r = cx.g.regions();
    let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
    if hand.is_empty() {
        return walk;
    }
    let bits = cx.env.derive.prog.card_masks().map(|m| m.special_hand);
    for &si in hand {
        let ok = match bits {
            Some(b) => r
                .slots
                .get(usize::from(si))
                .is_some_and(|s| gx_view::ce::part::CardMasks::has(b, s.card)),
            None => true,
        };
        if ok {
            walk.insert(si);
        }
    }
    walk
}

/// Appends `seat`'s special actions at a `Priority` decision, on an empty
/// stack or not, in canonical order: with no suspend, foretell or plot card
/// in the program the play-land and turn-face-up actions as before;
/// otherwise those merged with the hand's suspend, foretell and plot actions
/// by code (a slot's suspend code, action 4, sorts before its foretell code,
/// action 5, and its plot codes, actions 6 and 10).
pub(in crate::control) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    stack_empty: bool,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (suspend, foretell, plot) = (prog.has_suspend(), prog.has_foretell(), prog.has_plot());
    let rooms = prog.has_rooms();
    let paid = super::end_effect::any(prog, cx.g);
    if !suspend && !foretell && !plot && !rooms && !paid {
        return plain(cx, seat, stack_empty, sink);
    }
    list_special(
        cx,
        seat,
        stack_empty,
        (suspend, foretell, plot, rooms, paid),
        sink,
    )
}

fn list_special<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    stack_empty: bool,
    (suspend, foretell, plot, rooms, paid): (bool, bool, bool, bool, bool),
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mut walk = if suspend || foretell || plot {
        collect_hand_special(cx, seat)
    } else {
        crate::control::cast::SlotWalk::empty()
    };
    if cx.env.derive.prog.plots_from_top() {
        super::plot::add_top(cx, seat, &mut walk)?;
    }
    let rooms = rooms && super::room::timed(cx, seat) && super::room::has_candidate(cx, seat);
    if walk.is_empty() && !rooms && !paid {
        return plain(cx, seat, stack_empty, sink);
    }
    list_special_nonempty(
        cx,
        seat,
        stack_empty,
        (suspend, foretell, plot, rooms, paid),
        walk,
        sink,
    )
}

#[cold]
#[inline(never)]
fn list_special_nonempty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    stack_empty: bool,
    (suspend, foretell, plot, rooms, paid): (bool, bool, bool, bool, bool),
    mut walk: crate::control::cast::SlotWalk,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mut mine = [0u32; HELD];
    let mut n = 0;
    let mut pot = None;
    let given = cx.env.derive.prog.plots_from_top();
    while let Some(slot) = walk.pop() {
        for (on, action) in [
            (suspend, land::action::SUSPEND),
            (foretell, land::action::FORETELL),
            (plot, land::action::PLOT),
            (given, land::action::GIVEN_PLOT),
        ] {
            let ok = on
                && match action {
                    land::action::SUSPEND => cost_now(cx, seat, slot, &mut pot)?.is_some(),
                    land::action::FORETELL => super::foretell::now(cx, seat, slot, &mut pot)?,
                    _ => {
                        let given = action == land::action::GIVEN_PLOT;
                        super::plot::now(cx, seat, (slot, given), &mut pot)?
                    }
                };
            if ok {
                let at = mine.get_mut(n).ok_or_else(full)?;
                *at = code(class::SPECIAL, land::operand(slot, action as u8));
                n += 1;
            }
        }
    }
    if rooms {
        // CR 116.2m: a Room's unlock codes, sorted in with the hand's.
        super::room::list(cx, seat, (&mut mine, &mut n))?;
    }
    if paid {
        // CR 116.2c: the effects whose end the seat may pay for.
        super::end_effect::list(cx, seat, (&mut mine, &mut n))?;
    }
    if rooms || paid {
        mine.get_mut(..n).ok_or_else(full)?.sort_unstable();
    }
    if n == 0 {
        return plain(cx, seat, stack_empty, sink);
    }
    let mut theirs = [0u32; HELD];
    let mut other = Sink::all(&mut theirs);
    plain(cx, seat, stack_empty, &mut other)?;
    let m = other.count() as usize;
    if m > HELD {
        return Err(full());
    }
    merge_codes(
        mine.get(..n).unwrap_or(&[]),
        theirs.get(..m).unwrap_or(&[]),
        sink,
    );
    Ok(())
}

fn merge_codes(mine: &[u32], theirs: &[u32], sink: &mut Sink) {
    let (mut a, mut b) = (mine.iter().peekable(), theirs.iter().peekable());
    loop {
        let next = match (a.peek(), b.peek()) {
            (Some(&&x), Some(&&y)) if x < y => a.next(),
            (_, Some(_)) => b.next(),
            (Some(_), None) => a.next(),
            (None, None) => return,
        };
        if next.is_some_and(|&c| !sink.push(c)) {
            return;
        }
    }
}

/// The merged listing's capacity stall.
pub(super) fn full() -> StepError {
    StepError::Stall(gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Listing,
        need: HELD as u32 + 1,
        free: HELD as u32,
    })
}

/// The special actions a program with no suspend card lists (CR 116.2a,
/// 116.2b): lands on an empty stack, turning face-down creatures face up any
/// time the seat has priority.
fn plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    stack_empty: bool,
    sink: &mut Sink,
) -> Result<(), StepError> {
    // Engine point (CR 116.2a): a land is listed over a spell on the stack.
    let stack_empty = stack_empty || gx_state::mutant::on("land-play-over-a-spell");
    match (stack_empty, super::any_face_down(cx)) {
        (true, true) => super::list_with_lands(cx, seat, sink),
        (true, false) => land::list_empty_stack(cx, seat, sink),
        // Engine point (CR 117.1c): a face-down creature turns up only on an
        // empty stack.
        (false, true) if gx_state::mutant::on("face-up-needs-an-empty-stack") => Ok(()),
        (false, true) => super::try_list(cx, seat, sink),
        (false, false) => Ok(()),
    }
}

/// Suspends the card in `slot` for `seat`: pays its suspend cost and exiles
/// it with its time counters through a cost-only `Activate` frame (CR
/// 116.2f, 116.3, 702.62a).
pub(in crate::control) fn act<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<(), StepError> {
    if cost_now(cx, seat, slot, &mut None)?.is_none() {
        return Err(StepError::OutOfRange);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .filter(|s| s.zone == zone::hand(usize::from(seat)))
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    let src = ObjRef {
        slot,
        incarnation: inc,
    };
    let card = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card);
    let legs = card.map_or(&[][..], |c| cx.env.derive.prog.suspend_flex(c));
    super::push_cost_frame(cx, seat, src, (COST_KEY_SUSPEND, legs))
}

/// The beginning of `seat`'s upkeep (CR 503.1): suspend's upkeep trigger
/// for each suspended card it owns (`trigger::suspend::upkeep`).
pub(in crate::control) fn upkeep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    crate::trigger::suspend::upkeep::<J, L, G>(cx.g, cx.d, cx.log, prog, seat)
        .map_err(crate::trigger::step_error)?;
    // CR 727.2: the initiative holder's venture.
    crate::trigger::initiative::upkeep::<J, L, G>(cx.g, cx.d, cx.log, prog, seat)
        .map_err(crate::trigger::step_error)
}
