//! `gx-core::control::combat::pay`: undo mark, mana window and payment for
//! attack and block costs (CR 508.1a, 508.1h-508.1j, 509.1a, 509.1d-509.1f, 734.1).
//!
//! Both `DeclareAttackers` and `DeclareBlockers` hold `mark` (4 bytes) and an
//! 8-byte locked `Pips` total in `reserve` (10-frame-attackers.toml,
//! 10-frame-blockers.toml). When a declaration's cost cannot be paid, payment
//! rolls back to the frame's undo mark, restoring every declared combatant,
//! tap and mana activation.

use gx_prog::spell::Pips;
use gx_state::event::EmitDerived;
use gx_state::event::emit::{close_mark_logged, open_mark_logged, unpaid};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;

use super::afford;
use crate::control::admit::combat_tax;
use crate::control::cast::autopay;
use crate::control::pay::ABANDON;
use crate::control::spend::{self, Way};
use crate::control::{
    Ask, Ctx, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, activate,
};
use crate::cost::PipCost;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana;

/// Frame byte offsets a combat payment step reads and writes.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub seat: usize,
    pub flags: usize,
    pub mark: usize,
    pub plan: usize,
    pub marked_bit: u8,
    pub pay_pc: u16,
    /// Whether this is a block declaration (else an attack declaration).
    pub block: bool,
}

/// Opens the frame's undo mark if not already open (CR 508.1a, 509.1a).
/// The mark is opened BEFORE `flags` and `mark` are written, so a rollback
/// clears `marked_bit` and restores the frame to the start of the declaration.
pub(super) fn ensure_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + lay.flags, 1) as u8;
    if fl & lay.marked_bit != 0 {
        return Ok(());
    }
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    cx.set(at + lay.mark, 4, u64::from(h.0))?;
    cx.set(at + lay.flags, 1, u64::from(fl | lay.marked_bit))?;
    Ok(())
}

/// Closes the frame's undo mark when open and clears its marked flag.
pub(super) fn close_if_marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + lay.flags, 1) as u8;
    if fl & lay.marked_bit == 0 {
        return Ok(());
    }
    let h = MarkHandle(cx.read(at + lay.mark, 4) as u32);
    cx.set(at + lay.flags, 1, u64::from(fl & !lay.marked_bit))?;
    close_mark_logged::<J, L, G>(cx.g, cx.log, h)
        .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))
}

/// Locks `total` into the frame's plan bytes (CR 508.1h, 509.1d).
pub(super) fn store_plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
    total: Pips,
) -> Result<(), StepError> {
    cx.set(f.at as usize + lay.plan, 8, u64::from_le_bytes(total))
}

// The views read the frame's payment stages through `gx_state::event::emit::unpaid`.
const _: () = {
    use super::{attack::pc as a, block::pc as b};
    let ((ak, [am, ap]), (bk, [bm, bp])) = (unpaid::ATTACK, unpaid::BLOCK);
    assert!(ak == FrameKind::DeclareAttackers as u8 && am == a::MANA && ap == a::PAY);
    assert!(bk == FrameKind::DeclareBlockers as u8 && bm == b::MANA && bp == b::PAY);
};

/// Puts the declaration frame at stage `pc`, into its payment or out of it (CR 508.1i, 509.1e): in
/// between the chosen creatures are not attacking or blocking yet (CR 508.1k, 509.1g).
pub(super) fn enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    pc: u16,
) -> Result<(), StepError> {
    cx.set_pc(at, pc)?;
    counts_anew(cx);
    Ok(())
}

/// The frame has just entered or left its payment: the views read its creatures again.
pub(super) fn counts_anew<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) {
    unpaid::restage(&cx.g.regions(), &mut cx.d.regions());
}

/// Reads the locked plan bytes from the frame.
fn load_plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
) -> Pips {
    cx.read(f.at as usize + lay.plan, 8).to_le_bytes()
}

/// The seat that pays in declaration frame `f`, and the locked total (CR 508.1h, 509.1d).
pub(in crate::control) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (u8, Pips) {
    let lay = if f.kind == FrameKind::DeclareBlockers {
        super::block::PAY_LAYOUT
    } else {
        super::attack::PAY_LAYOUT
    };
    let seat = cx.read(f.at as usize + lay.seat, 1) as u8;
    (seat, load_plan(cx, f, lay))
}

/// Opens the mana window (CR 508.1i, 509.1e): automatic payment when enabled,
/// else a `Choose` decision (`Topic::Mana`) while mana abilities exist, else
/// straight to `pay_pc`. At `pay_pc` it pays ([`stage`]).
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
) -> Result<Flow, StepError> {
    if f.pc == lay.pay_pc {
        return stage(cx, f, lay);
    }
    let seat = cx.read(f.at as usize + lay.seat, 1) as u8;
    // Engine points: the mana window never opens (CR 508.1i, 509.1e).
    if (lay.block && gx_state::mutant::on("block-mana-window-skipped"))
        || (!lay.block && gx_state::mutant::on("attack-mana-window-skipped"))
    {
        return cx.set_pc(f.at, lay.pay_pc).map(|()| Flow::Continue);
    }
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let auto = autopay::autopay_on(cx.g);
    if auto {
        let t = load_plan(cx, f, lay);
        let admit = combat_tax(cx);
        match autopay::try_next_except(cx, seat, &t, activate::Bar::NONE, admit, None)? {
            autopay::Auto::Pay => return cx.set_pc(f.at, lay.pay_pc).map(|()| Flow::Continue),
            autopay::Auto::Activate(slot, i) => {
                return activate::begin_auto(cx, seat, slot, i).map(|()| Flow::Continue);
            }
            autopay::Auto::Ask => {
                let who = (seat, &t.wide(), admit);
                if let Some(n) = activate::judged_filter(cx, f, who) {
                    return activate::begin_auto(cx, seat, n.slot, n.ability)
                        .map(|()| Flow::Continue);
                }
            }
        }
    }
    if activate::try_any_mana_bar(cx, seat, activate::Bar::NONE)? {
        // Rule 6 of automatic payment: a window of one rule-1 source is not posed.
        let lone = |cx: &mut Ctx<'_, '_, J, L, G, C>, s: &mut Sink<'_>| window(cx, f, lay, s);
        if auto && let Some((slot, i)) = autopay::lone::take(cx, seat, lone)? {
            return activate::begin_auto(cx, seat, slot, i).map(|()| Flow::Continue);
        }
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    cx.set_pc(f.at, lay.pay_pc).map(|()| Flow::Continue)
}

/// Lists the mana window's legal actions (CR 508.1i, 509.1e), and at `pay_pc` the ways to pay
/// that leave different mana (CR 118.3a).
pub(super) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if f.pc == lay.pay_pc {
        return spend::list(cx, f, sink);
    }
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let seat = cx.read(f.at as usize + lay.seat, 1) as u8;
    let t = load_plan(cx, f, lay);
    let admit = combat_tax(cx);
    let (how, paid) = ((admit, None), (None, Some(f), None));
    activate::try_list_paying_for_tap_pay(
        cx,
        seat,
        activate::Bar::NONE,
        &t,
        how,
        paid,
        (None, sink),
    )?;
    if pool_pays(cx, seat, &t) {
        sink.push(code(class::DONE, 0));
    } else if stuck(cx, f, seat, &t)? {
        sink.push(code(class::DONE, ABANDON));
    }
    Ok(())
}

/// Answers the mana window: activates a mana ability, pays, or abandons. At `pay_pc` it pays with
/// the mana that `action` names (CR 118.3a).
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == lay.pay_pc {
        let way = spend::answered(cx, f, action)?;
        return pay(cx, f, lay, Some(way));
    }
    let seat = cx.read(f.at as usize + lay.seat, 1) as u8;
    let t = load_plan(cx, f, lay);
    super::pull(cx)?;
    match class_of(action) {
        class::MANA => {
            let (slot, i) = activate::split(arg_of(action));
            let how = (combat_tax(cx), None);
            // Only as `window` lists it (`activate::sacrifice`).
            if !activate::try_activatable(cx, seat, slot, i, true)?
                || activate::try_lists(
                    cx,
                    seat,
                    activate::Bar::NONE,
                    &t,
                    how,
                    (None, Some(f)),
                    (slot, i),
                )?
                .is_none()
            {
                return Err(StepError::OutOfRange);
            }
            activate::begin(cx, seat, slot, i)
        }
        class::DONE => {
            let ok = match arg_of(action) {
                0 => pool_pays(cx, seat, &t),
                ABANDON => !pool_pays(cx, seat, &t) && stuck(cx, f, seat, &t)?,
                _ => false,
            };
            if !ok {
                return Err(StepError::OutOfRange);
            }
            cx.set_pc(f.at, lay.pay_pc)
        }
        _ => Err(StepError::OutOfRange),
    }
}

/// Stage `pay_pc`: the payer says which mana is spent where two ways leave different mana
/// (CR 118.3a), then the declaration is paid (CR 508.1j, 509.1f).
fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
) -> Result<Flow, StepError> {
    // Engine points (wrong): the engine takes its own pick (CR 118.3a).
    let own = (lay.block && gx_state::mutant::on("block-mana-not-asked"))
        || (!lay.block && gx_state::mutant::on("attack-mana-not-asked"));
    if !own && spend::asks(cx, f)? {
        let seat = cx.read(f.at as usize + lay.seat, 1) as u8;
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    pay(cx, f, lay, None).map(|()| Flow::Continue)
}

/// Pays, with the mana `way` names if it does, and moves the declaration on; rolls it back when the
/// pool cannot pay.
fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
    way: Option<Way>,
) -> Result<(), StepError> {
    if !pay_or_rollback(cx, f, lay, way)? {
        return Ok(());
    }
    if lay.block {
        super::block::paid(cx, f)
    } else {
        enter(cx, f.at, super::attack::pc::OBSERVE)
    }
}

/// Pays the locked cost from `seat`'s pool (CR 508.1j, 509.1f) and closes the
/// undo mark, returning `Ok(true)`. When the pool cannot pay, rolls back to
/// the frame's undo mark (CR 734.1) and returns `Ok(false)`.
fn pay_or_rollback<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: Layout,
    way: Option<Way>,
) -> Result<bool, StepError> {
    let seat = cx.read(f.at as usize + lay.seat, 1) as u8;
    let t = load_plan(cx, f, lay);
    let admit = combat_tax(cx);
    // Engine points: the locked cost is never taken from the pool
    // (CR 508.1j, 509.1f).
    let unpaid = (lay.block && gx_state::mutant::on("block-cost-unpaid"))
        || (!lay.block && gx_state::mutant::on("attack-cost-unpaid"));
    // Engine point: a block paid in full is still rolled back (CR 509.1f).
    let paid = match way.filter(|_| !unpaid) {
        Some(take) => {
            let cells = mana::pool(cx.g, seat);
            mana::spend(cx, seat, (cells, take))?;
            true
        }
        None => unpaid || mana::pay(cx, seat, &t, admit)?,
    };
    if paid && !(lay.block && gx_state::mutant::on("block-paid-rolled-back")) {
        close_if_marked(cx, f, lay)?;
        return Ok(true);
    }
    let at = f.at as usize;
    let fl = cx.read(at + lay.flags, 1) as u8;
    if fl & lay.marked_bit == 0 {
        return Err(StepError::OutOfRange);
    }
    let h = MarkHandle(cx.read(at + lay.mark, 4) as u32);
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    Ok(false)
}

fn pool_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    t: &Pips,
) -> bool {
    let cells = mana::pool(cx.g, seat);
    mana::plan(&cells, t, combat_tax(cx)).is_some()
}

/// Whether what is owed can no longer be paid: the window then offers to give the declaration up
/// (CR 734.1).
fn stuck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    t: &Pips,
) -> Result<bool, StepError> {
    // The attackers are tapped already (CR 508.1f).
    let none = [0; activate::SLOT_WORDS];
    if let Some(can) = afford::payable(cx, seat, (afford::Taps::Unread, &none), t)? {
        return Ok(!can);
    }
    let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    activate::try_potential_into(cx, seat, &mut s)?;
    let admit = combat_tax(cx);
    Ok(!mana::pays(&s, t, admit) && !activate::judged_pays(cx, f, (seat, &t.wide(), admit)))
}
