//! `gx-core::control::step::draw`: the draw step's draw (CR 504.1, 703.4d)
//! and the cleanup's discard down to the maximum hand size (CR 514.1, 703.4n).

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{
    Ctx, FLAGS, FrameRef, GameStore, HAND_SIZE, StepError, choose, flag, player_rules, propose_one,
};

/// Engine point (CR 117.2c): wrong, the draw step's draw is made as the step
/// ends, after its priority, not as it begins (the draw step's
/// [`flag::DISCARDING`] bit, unused there, marks it made). In release the
/// point folds to `false`.
#[inline(always)]
pub(super) fn draw_after_priority() -> bool {
    gx_state::mutant::on("draw-after-priority")
}

/// CR 504.1: the active seat draws a card, through `act` (a draw
/// replacement applies, 614.11; an empty library sets the drew-from-empty
/// flag, 704.5b). `act` names the card (W4-13).
pub(super) fn draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    crate::control::daynight::at_draw(cx, f)?;
    // Engine point (CR 703.4d): wrong, the draw step draws no card.
    if gx_state::mutant::on("draw-step-lost") {
        return Ok(());
    }
    // Engine point (CR 121.2a, wrong): the draw of the step is no instruction to draw a card.
    let whole = if gx_state::mutant::on("step-draw-is-no-instruction") {
        None
    } else {
        crate::replace::whole_draw(cx.g, cx.d, &mut cx.env.derive, (a as u8, 1))
            .map_err(|e| super::act_error(e.into(), f))?
    };
    propose_one(cx, f, whole.unwrap_or(Event::draw(0, a as u8, 0)))?;
    Ok(())
}

/// The seat's maximum hand size (CR 402.2): seven plus its hand modifier
/// (902.3) as the rules about it change or set it ([`player_rules::hand_size`]).
pub fn max_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: usize,
) -> Result<u32, StepError> {
    let m = cx.g.regions().seats.get(s).map_or(0, |x| x.hand_mod);
    let Some(most) = player_rules::hand_size(cx, s as u8, HAND_SIZE + m as i32)? else {
        return Ok(u32::MAX);
    };
    // Engine point (CR 703.4n): wrong, the cleanup leaves one card over the maximum.
    let over = i32::from(gx_state::mutant::on("hand-size-off-by-one"));
    Ok((most + over).max(0) as u32)
}

/// How many cards seat `s` holds over `max`, 0 for none.
fn hand_over<G: EmitStore>(g: &mut G, s: usize, max: u32) -> u32 {
    let (r, z) = (g.regions(), zone::hand(s));
    let want = (max as usize).saturating_add(1);
    let have = zone::cards_from(r.order, r.zones, r.index, r.slots, (z, r.n), want);
    (have as u32).saturating_sub(max)
}

/// CR 514.1: with more cards than the maximum hand size, the active seat
/// chooses that many to discard: a `Choose` frame over its hand, whose
/// picks become [`discard_row`]s proposed through `act` as one batch when it
/// pops (514.1: simultaneously). [`flag::DISCARDING`] marks the discard
/// begun. Returns whether a `Choose` was pushed.
pub(super) fn discard_to_hand_size<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    a: usize,
) -> Result<bool, StepError> {
    let max = max_hand(cx, a)?;
    let over = hand_over(cx.g, a, max);
    if over == 0 {
        return Ok(false);
    }
    discard_over(cx, f, a, over)
}

/// [`discard_to_hand_size`] of a seat with `over` cards too many.
#[inline(never)]
fn discard_over<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    a: usize,
    over: u32,
) -> Result<bool, StepError> {
    // CR 101.3: cards that can't be discarded stay.
    if choose::discard::none(cx, a as u8)? {
        return Ok(false);
    }
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::DISCARDING == 0 {
        cx.set(at + FLAGS, 1, (fl | flag::DISCARDING) as u64)?;
    }
    let n = over.min(u8::MAX as u32) as u8;
    choose::push(
        cx,
        &choose::Spec {
            kind: choose::kind::HAND,
            seat: a as u8,
            min: n,
            max: n,
            apnap: false,
            dest: f.at,
            reg: 0,
        },
    )?;
    Ok(true)
}

/// The row for a `Choose` pick delivered to a `Step` frame: the cleanup
/// discard (CR 514.1, 701.9) moves the card to its owner's graveyard. The
/// `Choose` frame proposes every pick's row as one batch.
pub fn discard_row(seat: u8, pick: ObjRef) -> Event {
    Event::zone_move(
        0,
        pick.to_u32(),
        pack_dest(zone::graveyard(seat as usize), Pos::Top),
        Cause::Discard,
    )
}
