//! `gx-core::control::pay`: the payment window both `Cast` and `Activate`
//! frames pose (CR 601.2g, 601.2h, 602.2b, 605.3a, 734.1).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".
//!
//! Both frames use the `Cast` frame's layout (05-cast-frame.toml), so the
//! seat and the locked plan sit at the same offsets, and both pay at stage
//! 7: this code is frame-neutral. The one difference is the activation's own
//! source: a cost with `{T}` leaves it out of the mana the window may use
//! ([`bar`], CR 601.2h, 602.5a), since a source tapped for mana cannot
//! then pay `{T}`.
//!
//! - [`open`] is the stage's step: automatic payment when the game option is
//!   set ([`auto`]), else the window when the seat
//!   has a mana ability to activate, else straight to pay.
//! - [`window`] lists the window: the seat's mana abilities (less one that
//!   gives its source up and leaves the locked total unpayable,
//!   `activate::sacrifice`), then `DONE` once the pool pays the total, or
//!   [`ABANDON`] once nothing can or nothing else is listed.
//! - [`answer`] answers it, accepting what [`window`] lists and nothing
//!   else: a mana ability pushes its own `Activate` frame above (605.3b, no
//!   mark of its own: the payer's mark covers it, 734.1); `DONE` moves on to
//!   pay.

use core::mem::offset_of;

use gx_prog::part::Does;
use gx_prog::spell::Leg;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;

use super::cast::reserve::{set_stuck, stuck_bit};
use super::cast::{stage, tap_leg};
use super::question::after::After;
use super::question::packed::window as packed;
use super::question::steady;
use super::{Ask, Ctx, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, activate};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana;

pub(super) mod auto;
mod before;
pub(super) mod finish;
pub(super) mod losing;
pub(super) mod plenty;
mod rest;

use auto::Step;

const SEAT: usize = offset_of!(CastFrame, seat);
/// The `DONE` operand that abandons a payment the window can never make:
/// the payment fails and the frame rolls back to its mark (601.2h, 734.1).
pub const ABANDON: u32 = 1;

/// What the window must not offer: the frame's own `{T}` source and, for
/// an `Activate` frame with a chosen cost leg, a source it needs as a
/// candidate (CR 602.2b, 601.2h); for a `Cast` frame, a mana ability that
/// gives up a permanent the payment tapped for convoke or improvise
/// (`convoke::spent`, CR 601.2g, 601.2h), or that takes one the cast's own
/// tap cost can no longer spare (`cast::tap_leg`), or that takes the life its own
/// cost still needs (`cast::costs::owed_life`, CR 119.4).
pub fn bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<activate::Bar, StepError> {
    if f.kind == FrameKind::Activate {
        return activate::try_frame_bar(cx, f);
    }
    let spent = super::cast::convoke::spent::bar(cx, f);
    let bar = if tap_leg::any(cx, f) {
        tap_leg::barred(cx, f, spent)?
    } else {
        spent
    };
    match super::cast::costs::owed_life(cx, f) {
        0 => Ok(bar),
        life => {
            let seat = cx.read(f.at as usize + SEAT, 1) as u8;
            bar.owing(cx, seat, life)
        }
    }
}

/// The payment stage (601.2g): automatic payment when the game option is
/// set, else the window when `seat` has a mana ability to
/// activate, else straight to pay.
pub fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Flow, StepError> {
    cx.pull(ViewId::SbaCand)?;
    let (t, admit) = (cx.read_plan(f.at as usize), super::admit::admit(cx, f)?);
    match auto::step(cx, f, seat, (&t, admit))? {
        Step::Pay => return cx.set_pc(f.at, stage::PAY).map(|()| Flow::Continue),
        Step::Begun => return Ok(Flow::Continue),
        Step::Ask => {}
    }
    let bar = bar(cx, f)?;
    // 601.2g: with a mana ability to activate, a permanent to tap-pay
    // (CR 702.51a, 702.126a), or a graveyard card to delve (CR 702.66a) the
    // payer decides; with none the pool pays as it is.
    // Where all that is left is a source `bar` keeps, the judge may still need it.
    let paid = pool_pays(cx, f, seat)?;
    if activate::try_any_mana_bar(cx, seat, bar)?
        || super::cast::convoke::any(cx, f, seat)?
        || super::cast::delve::any(cx, f, seat)?
        || (!paid && judged(cx, f, seat)?)
        || ((finish::inside(cx, f) || !paid) && finish::pays(cx, f, seat)? == Some(true))
    {
        // One `stuck` run per posing: `window` and `answer` read the bit.
        let on = !paid
            && match finish::stuck(cx, f, seat)? {
                Some(on) => on,
                // The older tests know of mana alone.
                None => awaits(cx, f, seat)? || stuck(cx, f, seat, &bar)?,
            };
        set_stuck(cx, f, on)?;
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    cx.set_pc(f.at, stage::PAY).map(|()| Flow::Continue)
}

/// Whether the judge finds a mana ability to activate for a frame whose window has none that
/// its bar lets through ([`activate::judged_next`]).
#[cold]
#[inline(never)]
fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    let (t, admit) = (cx.read_plan(f.at as usize), super::admit::admit(cx, f)?);
    let Some(n) = activate::judged_next(cx, f, (seat, &t, admit)) else {
        return Ok(false);
    };
    activate::try_activatable(cx, seat, n.slot, n.ability, true)
}

/// The window's list (CR 601.2g, 605.3a): the payer's mana abilities, then
/// `DONE` (pay now) when the pool pays the locked total, or [`ABANDON`] when
/// neither the pool nor the abilities it could still activate can pay it: a
/// window always has a way out (601.2h, 734.1).
pub fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let seat = payer(cx, f);
    let pays = pool_pays(cx, f, seat)?;
    let start = sink.mark();
    let mut abilities = 0;
    let told = finish::each(cx, f, seat, &mut |c, _| {
        abilities += u32::from(class_of(c) == class::MANA);
        sink.push(c)
    })?;
    // Where nothing leaves a way to pay, all that can be done is listed beside the way back.
    if told.is_none() || sink.count() == start.0 && !pays {
        sink.back(start);
        abilities = losing::sources(cx, f, sink)?.1;
    }
    let t = cx.read_plan(f.at as usize);
    if pays && !withheld(abilities != 0, t.generic == 0 && t.typed == [0; 7]) {
        sink.push(code(class::DONE, 0));
    } else if (stuck_bit(cx, f) || (!pays && bare(sink.count())))
        // Engine point (CR 601.2g, 734.1): a payment that cannot be finished has no way out.
        && !gx_state::mutant::on("pay-window-no-way-out")
    {
        sink.push(code(class::DONE, ABANDON));
    }
    Ok(())
}

/// Every source of the window of a cast or an activation, those too that it leaves out because the
/// payment is lost with them now ([`losing`]): for a caller that plans a whole payment, in which one
/// can come after another that makes room for it (CR 601.2g). Only what [`window`] lists can be taken.
pub fn every_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if matches!(f.kind, FrameKind::Cast | FrameKind::Activate) {
        sources(cx, f, None, None, sink)?;
    }
    Ok(())
}

/// The window's sources (mana abilities, then the permanents to tap-pay and
/// the cards to delve) less those that `lost` says lose the payment: the payer, how many mana
/// abilities it listed, and what those it read could use up.
fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lost: Option<&After>,
    listed: Option<&mut activate::Listed>,
    sink: &mut Sink,
) -> Result<(u8, u32, activate::Eats), StepError> {
    cx.pull(ViewId::SbaCand)?;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let bar = bar(cx, f)?;
    let t = cx.read_plan(f.at as usize);
    let admit = super::admit::admit(cx, f)?;
    let tap_pay = super::cast::convoke::tap_pay_face(cx, f)?;
    let due = due(cx, f, seat)?;
    let from = sink.count();
    let eats = activate::try_list_paying_for_tap_pay(
        cx,
        seat,
        bar,
        &t,
        (admit, tap_pay),
        (due.as_ref(), Some(f), lost),
        (listed, sink),
    )?;
    let abilities = sink.count() - from;
    helps(cx, f, seat, lost, sink)?;
    Ok((seat, abilities, eats))
}

/// What of the window's list helps to pay without being a mana ability: the permanents to tap-pay and
/// the cards to delve, less what `lost` says loses.
fn helps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    lost: Option<&After>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if !lost.is_some_and(After::convoke) {
        super::cast::convoke::list(cx, f, seat, sink)?;
    }
    if !lost.is_some_and(After::delve) {
        super::cast::delve::list(cx, f, seat, sink)?;
    }
    Ok(())
}

/// The permanents an `Activate` frame's cost still taps (CR 602.2b, 601.2h).
#[inline]
fn due<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<activate::TapCost>, StepError> {
    if f.kind == FrameKind::Activate {
        activate::TapCost::due(cx, f, seat)
    } else {
        Ok(None)
    }
}

/// Whether a window the pool cannot pay lists `n` sources and nothing to
/// answer with: it offers [`ABANDON`], so a payment decision always has an
/// option (CR 601.2h, 734.1; 05 "no dead end"). Reached only when the listing's
/// potential and the window disagree about a source (#6240).
#[inline]
fn bare(n: u32) -> bool {
    n == 0
}

/// Whether the window lists no source ([`bare`]): [`answer`]'s test of an
/// [`ABANDON`] the stuck bit does not cover. Cold: only that answer runs it.
#[cold]
#[inline(never)]
fn lists_none<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let mut one = [0u32; 1];
    let mut sink = Sink::head(&mut one);
    // What loses is left out only where something else is listed, or the pool pays.
    sources(cx, f, None, None, &mut sink)?;
    Ok(bare(sink.count()))
}

/// Engine points, cold: the wrong engines that withhold `DONE` from a window
/// that could offer it. `any_source`: a mana ability is listed; `zero`: the
/// locked total is {0}.
#[inline]
fn withheld(any_source: bool, zero: bool) -> bool {
    // CR 118.3c: activating mana abilities is never mandatory, so `DONE` is
    // offered with a source untapped; the wrong engine insists on it.
    (any_source && gx_state::mutant::on("pay-window-sources-mandatory"))
        // CR 118.5: a {0} cost is paid by acknowledging it (`DONE`); the wrong
        // engine offers no acknowledgment, so the cost is never paid.
        || (zero && gx_state::mutant::on("pay-window-zero-no-ack"))
}

/// Whether neither `seat`'s pool nor the mana abilities it could still
/// activate (less what `bar` bars) pay the frame's locked total (the listing's
/// potential, 601.2g), and the judge finds no way either; or whether the judge surely says no
/// where the source of the ability paid for may be tapped, which the potential can count for its
/// own mana and for another's cost. Run only when the pool alone cannot pay, so a window that
/// pays costs nothing more.
fn stuck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    bar: &activate::Bar,
) -> Result<bool, StepError> {
    let t = cx.read_plan(f.at as usize);
    let admit = super::admit::admit(cx, f)?;
    // Most payments need no more than sources that nothing else wants.
    if activate::plain_covers(cx, seat, bar, (&t, admit))? {
        return Ok(false);
    }
    let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    activate::try_potential_into_bar(cx, seat, bar, &mut s)?;
    let gen_only = super::cast::convoke::frame_units(cx, f, seat, admit, &mut s)?;
    if !mana::pays(&s, &mana::any::helped(&t, gen_only, admit), admit) {
        return Ok(!activate::judged_pays(cx, f, (seat, &t, admit)));
    }
    Ok(bar.given().is_some() && super::question::ask::cannot(cx, f))
}

/// The seat that pays in frame `f`.
pub(super) fn payer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    cx.read(f.at as usize + SEAT, 1) as u8
}

/// Whether the cost of frame `f` can be paid now (601.2h): the pool of `seat` pays the locked total, and no
/// other part still waits for what a mana ability brings ([`awaits`]).
pub fn pool_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    let t = cx.read_plan(f.at as usize);
    let cells = mana::pool(cx.g, seat);
    let admit = super::admit::admit(cx, f)?;
    if mana::plan(&cells, &t, admit).is_none() {
        // CR 601.2h, 702.66a: cards exiled for delve after the other parts pay what is missing.
        let cast = f.kind == FrameKind::Cast && t.generic != 0;
        return Ok(cast && super::cast::delve::after::owed(cx, f, seat)?.is_some());
    }
    Ok(!awaits(cx, f, seat)?)
}

/// Whether the cost of frame `f` takes life or cards of the graveyard that are not there yet, or what is not large
/// enough or not tapped yet. A mana ability can bring those (CR 118.3, 119.4, 601.2g), so that a pool with the mana does not pay the cost before it.
fn awaits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 118.3, 601.2g): wrong, a pool that has the mana pays the whole cost.
    if gx_state::mutant::on("pool-with-the-mana-pays-all") {
        return Ok(false);
    }
    // Most casts cost mana alone.
    if f.kind == FrameKind::Cast && !super::cast::costs::beyond_mana(cx, f) {
        return Ok(false);
    }
    if auto::short(cx, f, seat) {
        return Ok(true);
    }
    // CR 208.1: or what is large enough once a permanent is given up for mana.
    let (mut digs, mut grows) = (false, false);
    let mut note = |l: &Leg| {
        // CR 701.26b: what is untapped for it can be tapped for mana first.
        digs |= activate::digs(l) || l.part().does == Does::Untap;
        grows |= steady::off::by_part(l) != 0;
    };
    match f.kind {
        FrameKind::Activate => {
            if let Some(ab) = activate::frame_ability(cx, f) {
                ab.costs.iter().for_each(note);
            }
        }
        FrameKind::Cast if cx.env.has_casting => {
            super::cast::costs::each_leg(cx, f, |_, l| {
                note(l);
                Ok(true)
            })?;
        }
        _ => {}
    }
    let digs = digs || grows && steady::resizes(cx, seat)?;
    // Another part of the cost can put the card there too, as a discard does: the search says it.
    Ok(digs && !rest::payable(cx, f, seat)? && packed::payable(cx, f) == Some(false))
}

/// Answers the window: a mana ability pushes its `Activate` frame above this
/// one (CR 605.3b; the window is posed again when it pops); `DONE` moves on
/// to payment (601.2h); [`ABANDON`] to one that fails.
pub fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    cx.pull(ViewId::Chars)?;
    match class_of(action) {
        class::MANA => {
            let (slot, i) = activate::split(arg_of(action));
            // Only as `window` lists it (601.2g).
            let listed = match finish::lists(cx, f, seat, action)? {
                Some(on) => on,
                None => before::lists(cx, f, seat, (slot, i))?,
            };
            if !listed {
                return Err(StepError::OutOfRange);
            }
            activate::begin_listed(cx, seat, slot, i)
        }
        class::CHOOSE => {
            let delve = super::cast::delve::is_code(action);
            let listed = match finish::lists(cx, f, seat, action)? {
                Some(on) => on,
                None => before::helps(cx, f, seat, delve)?,
            };
            match (listed, delve) {
                (false, _) => Err(StepError::OutOfRange),
                (_, true) => super::cast::delve::answer(cx, f, seat, action),
                _ => super::cast::convoke::answer(cx, f, seat, action),
            }
        }
        // `DONE` only as `window` lists it: once the pool pays (F23), or
        // as [`ABANDON`] once nothing can (payment fails, the frame rolls
        // back; F24).
        class::DONE => {
            let ok = match arg_of(action) {
                0 => pool_pays(cx, f, seat)?,
                ABANDON => !pool_pays(cx, f, seat)? && (stuck_bit(cx, f) || lists_none(cx, f)?),
                _ => false,
            };
            if !ok {
                return Err(StepError::OutOfRange);
            }
            set_stuck(cx, f, false)?;
            cx.set_pc(f.at, stage::PAY)
        }
        _ => Err(StepError::OutOfRange),
    }
}

/// Whether a `class::CANT` replacement would stop `seat` losing `n` life (CR
/// 119.8, 614.17c), so a life payment of `n` cannot be made at all (CR
/// 118.12): paying life is loss of life. Expects nothing pulled; modelled on
/// `cast::convoke::tap_prohibited`, the same "the earliest class is can't"
/// test over one built event.
pub(super) fn life_loss_prohibited<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: u32,
) -> Result<bool, StepError> {
    // Paying 0 life is always possible (CR 119.4b): no loss, nothing to stop.
    if n == 0 {
        return Ok(false);
    }
    cx.pull(ViewId::ReplIndex)?;
    let Ok(idx) = repl_index::read(&*cx.d) else {
        return Ok(false);
    };
    if idx.kinds() & EventKind::LoseLife.mask() == 0 {
        return Ok(false);
    }
    let ch = cx.d.view();
    let ev = Event::lose_life(0, seat, n, 0);
    let cand = crate::replace::probe(
        cx.g,
        cx.env.derive.prog,
        &idx,
        &ch,
        &ev,
        &repl_index::EMPTY,
        &[],
    );
    Ok(!repl_index::is_empty(&cand) && crate::replace::narrow(&idx, &cand).1)
}

/// Whether `seat` can pay `n` life (CR 119.4: its life is at least `n`;
/// CR 119.8: paying life is losing it, so a seat that can't lose life can't
/// pay a cost above 0). The one test every life payment and listing shares.
pub(super) fn can_pay_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: i32,
) -> bool {
    if n <= 0 {
        return true;
    }
    let have = cx.g.regions().seats.get(usize::from(seat)).map(|s| s.life);
    have.is_some_and(|h| h >= n)
        && (!life_loss_prohibited(cx, seat, u32::try_from(n).unwrap_or(u32::MAX)).unwrap_or(false)
            // Engine point (CR 614.17b): a cost holding a loss that can't happen is payable.
            || gx_state::mutant::on("cant-lose-cost-payable"))
}

/// `spare` life a payment search may spend, as it stands once "can't lose
/// life" is read (CR 119.8): with 2 or more spare but no life payable, 1, so
/// no 2-life option passes and the mana options still do.
pub(super) fn spare_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    spare: i32,
) -> i32 {
    if spare >= 2 && !can_pay_life(cx, seat, 2) {
        1
    } else {
        spare
    }
}
