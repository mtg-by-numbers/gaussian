//! `gx-core::control::activate::pay`: `{T}` check and payment for an
//! `Activate` frame (CR 601.2h, 602.2b, 602.5a, 302.6).
//!
//! Moved out of `activate.rs` so that file stays well under the line cap.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::{Ability, GENERIC, Leg};
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::derive::{Buffer, ViewId};

use super::super::spend::{self, Way};
use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, player_rules, question};
use super::{PLAN, stage};
use crate::{act, mana};

/// Whether the permanent in `slot` can pay a `{T}` cost: untapped (602.5a),
/// and a creature not summoning sick unless it has haste (302.6, 702.10c).
/// Reads the current `chars` view; callers pull `chars` first.
#[inline]
pub(in crate::control) fn can_tap<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let Some(st) = cx.g.regions().slots.get(slot as usize).map(|s| s.status) else {
        return false;
    };
    can_tap_status(cx, slot, st)
}

/// [`can_tap`] when the caller has already read `slot`'s status word `st`.
#[inline(always)]
pub(super) fn can_tap_status<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    st: u16,
) -> bool {
    if st & (status::TAPPED | status::SICK) == 0 {
        return true;
    }
    can_tap_slow(cx, slot, st)
}

/// Whether the source in `slot` of an ability under way still pays its `{T}`: untapped. Whether it is summoning sick
/// was asked as the ability was activated, and is not asked again when what gave it haste went for mana (CR 302.6,
/// 602.2b, 602.5a).
fn still_taps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let st = (cx.g.regions().slots.get(usize::from(slot))).map(|s| s.status);
    st.is_some_and(|st| can_tap_status(cx, slot, st & !status::SICK))
}

#[inline(never)]
fn can_tap_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    st: u16,
) -> bool {
    if st & status::TAPPED != 0 && !tapped_haste_point(&cx.d.view(), usize::from(slot)) {
        return false;
    }
    settled(cx, slot, st)
}

/// Whether the permanent in `slot`, of status `st`, may pay `{T}` or `{Q}` as its ability is activated: no creature that
/// is summoning sick, unless it has haste (CR 302.6, 702.10c) or its player may as though it had.
#[inline]
pub(super) fn settled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    st: u16,
) -> bool {
    st & status::SICK == 0 || awake(cx, slot)
}

/// Whether the permanent in `slot` can pay `{T}` now and needs no haste for it: a creature that came under its
/// controller's control this turn can only as long as something lets it (CR 302.6, 702.10c).
#[inline]
pub(super) fn stays_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let s = cx.g.regions().slots.get(usize::from(slot));
    let sick = s.is_some_and(|s| s.status & status::SICK != 0);
    let creature = || {
        gx_view::chars::sig_at(&cx.d.view(), usize::from(slot)).is_none_or(|sig| {
            (sig >> gx_view::chars::sig::TYPES) as u16 & super::super::combat::ty::CREATURE != 0
        })
    };
    !(sick && creature()) && can_tap(cx, slot)
}

/// [`settled`] of a permanent that came under its controller's control this turn.
#[inline(never)]
fn awake<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    // As [`player_rules::activates_hasty`], which most programs have no rule for.
    let hasty = || {
        cx.env.derive.prog.rare() & gx_prog::rare::WIDE_RULE != 0 && {
            let (v, si) = (cx.d.view(), usize::from(slot));
            player_rules::activates_hasty(cx.env.derive.prog, &*cx.g, &v, si)
        }
    };
    gx_view::chars::sig_at(&cx.d.view(), usize::from(slot)).is_none_or(|sig| {
        let types = ((sig >> gx_view::chars::sig::TYPES) & 0xffff) as u16;
        types & super::super::combat::ty::CREATURE == 0
            || ((sig >> gx_view::chars::sig::KEYWORDS) as u64) & gx_view::chars::kw::HASTE != 0
            || hasty()
    })
}

/// Engine point (CR 702.10c): wrong, a tapped creature with haste can pay
/// a `{T}` cost, as if haste lifted more than summoning sickness. Debug
/// builds only.
#[cold]
pub(in crate::control) fn tapped_haste_point(v: &gx_view::derive::View<'_>, si: usize) -> bool {
    gx_state::mutant::on("haste-taps-while-tapped")
        && gx_view::chars::sig_at(v, si).is_some_and(|sig| {
            ((sig >> gx_view::chars::sig::KEYWORDS) as u64) & gx_view::chars::kw::HASTE != 0
        })
}

/// 601.2h, 602.2b: the locked mana from the pool, then `{T}`. `Ok(false)`
/// when a part cannot be paid. Pulls `Chars` whenever `{T}`, mana pips, or
/// extra cost parts exist so `can_tap` and `admit::source_types` never read a
/// stale view (D5).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
    way: Option<Way>,
) -> Result<bool, StepError> {
    if ab.tap || ab.cost != [0; 8] || !ab.costs.is_empty() {
        cx.pull(ViewId::Chars)?;
        if ab.tap && (!still_taps(cx, src.slot) || super::costs::gone(cx, src)) {
            return Ok(false);
        }
    }
    super::room::mark(cx, f, ab)?;
    // Engine point (CR 602.1a): the active player pays, not the one activating.
    let seat = if gx_state::mutant::on("activation-paid-by-active") {
        super::super::step::active(cx.g)
    } else {
        seat
    };
    let t = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let admit = super::super::admit::admit(cx, f)?;
    // Inside a payment, a mana ability's generic cost spares what the total
    // being paid needs (601.2g, 605.3a); anywhere else, and for an ability with
    // no such cost (most of them), it is `mana::pay`.
    let paid = if let Some(take) = way {
        let cells = mana::pool(cx.g, seat);
        mana::spend(cx, seat, (cells, take))?;
        true
    } else {
        match cx.frame(f.below).filter(|_| ab.mana && t[GENERIC] != 0) {
            Some(parent) => match super::filter::spare(cx, (seat, src.slot, admit), parent, ab)? {
                Some(take) => {
                    let cells = mana::pool(cx.g, seat);
                    mana::spend(cx, seat, (cells, take))?;
                    true
                }
                None => false,
            },
            None => mana::pay(cx, seat, &t, admit)?,
        }
    };
    if !paid {
        return Ok(false);
    }
    // Engine point (CR 700.14): mana an ability costs counts as spent on spells.
    if gx_state::mutant::on("expend-counts-abilities") {
        let units = t.iter().map(|&n| u32::from(n)).sum();
        crate::trigger::expend::record(cx, seat, units)?;
    }
    if ab.tap && !untapped_in_window(cx, f, ab) {
        // `{T}` goes through `act` (D4, CR 603.2): tap replacements and
        // "becomes tapped" triggers see it. The caller (`activate::run`)
        // advances `f`'s pc to `after_pay(ab)` right after `pay` returns
        // `Ok(true)`, including when `act` suspended on a `Replace` frame
        // above `f` (F17).
        let env = &mut *cx.env;
        let ev = [Event::tap(0, src.to_u32())];
        act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
            .map_err(|e| super::super::replace::step_error(e, f))?;
    }
    Ok(true)
}

/// Stage `PAY`: the payer says which mana is spent (CR 118.3a, 602.2b), then the cost is paid;
/// `None` when it cannot be.
pub(super) fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<Option<Flow>, StepError> {
    // Engine point (CR 601.2f): the total is counted again as it is paid.
    if gx_state::mutant::on("activation-total-counted-again") {
        let t = super::costs::reduce::total(cx, seat, src.slot, ab)?;
        cx.set(f.at as usize + PLAN, 8, u64::from_le_bytes(t))?;
    }
    if asks(cx, f, src, ab)? {
        return Ok(Some(Flow::Decide(super::super::Ask {
            seat,
            answerer: seat,
            kind: super::super::DecisionKind::Choose,
        })));
    }
    let way = spend::forced(cx, f)?;
    if !pay(cx, f, seat, src, ab, way)? {
        return Ok(None);
    }
    cx.set_pc(f.at, after_pay(ab))?;
    Ok(Some(Flow::Continue))
}

/// Whether the payment in frame `f` stops to ask which mana pays it (CR 118.3a): never when
/// another part of it cannot be paid.
fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    if !spend::asks(cx, f)? {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    if ab.tap && !still_taps(cx, src.slot) {
        return Ok(false);
    }
    if !ab.mana && question::packed::window::payable(cx, f) == Some(false) {
        return Ok(false);
    }
    Ok(!super::costs::needs_source(ab) || !super::costs::gone(cx, src))
}

/// Pays the mana cost of the mana ability in frame `f`, at its stage `PAY`, with just the units `units`, which
/// a step of the payment search names (CR 118.3a, 602.2b): the engine's own pick is not worked out then. False,
/// with nothing done, where the frame would not list that way ([`spend::named`]).
pub(in crate::control) fn pay_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    units: impl Iterator<Item = u32> + Clone,
) -> Result<bool, StepError> {
    let seat = cx.read(f.at as usize + super::SEAT, 1) as u8;
    let src = ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32);
    let Some(ab) = super::frame_ability(cx, f).filter(|ab| ab.mana) else {
        return Ok(false);
    };
    cx.pull(ViewId::Chars)?;
    if ab.tap && !still_taps(cx, src.slot)
        || super::costs::needs_source(&ab) && super::costs::gone(cx, src)
    {
        return Ok(false);
    }
    let Some(way) = spend::named(cx, f, units)? else {
        return Ok(false);
    };
    let paid = pay(cx, f, seat, src, &ab, Some(way))?;
    if paid {
        cx.set_pc(f.at, after_pay(&ab))?;
    }
    Ok(paid)
}

/// The units the engine's own rule takes for the mana ability in frame `f` inside a payment
/// ([`super::filter::spare`]); `None` where that rule has no part.
pub(in crate::control) fn own_way<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Way>, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + super::SEAT, 1) as u8;
    let src = ObjRef::from_u32(cx.read(at + super::OBJ, 4) as u32);
    let generic = cx.read(at + PLAN + GENERIC, 1) != 0;
    let (Some(ab), Some(parent)) = (super::frame_ability(cx, f), cx.frame(f.below)) else {
        return Ok(None);
    };
    if !ab.mana || !generic {
        return Ok(None);
    }
    let admit = super::super::admit::admit(cx, f)?;
    super::filter::spare(cx, (seat, src.slot, admit), parent, &ab)
}

/// Which units, taken for the mana ability in frame `f`, surely end the payment of frame `parent`
/// around it (CR 601.2g, 605.3a); `None` where the judge is not asked ([`super::filter::judge`]).
pub(in crate::control) fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    parent: FrameRef,
) -> Result<Option<impl Fn(&Way) -> bool + use<J, L, G, C>>, StepError> {
    let src = ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32);
    let Some(ab) = super::frame_ability(cx, f).filter(|ab| ab.mana) else {
        return Ok(None);
    };
    super::filter::judge(cx, parent, (src.slot, &ab))
}

/// False. The wrong engine (point `mana-window-ignores-sources`) takes a mana
/// ability's mana inside a payment's mana window without tapping its source,
/// so the source a payment activated stays untapped (CR 118.2).
#[inline(always)]
fn untapped_in_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> bool {
    gx_state::mutant::on("mana-window-ignores-sources") && ab.mana && cx.frame(f.below).is_some()
}

/// Cost part `i` of `ab`, which the cost stage pays next. The wrong engine
/// (point `cost-part-dropped`) pays none of an activated ability's cost parts
/// past its mana and `{T}`: its cost stage ends at once (CR 118.1).
#[inline(always)]
pub(super) fn leg<'a>(ab: &Ability<'a>, i: u8) -> Option<&'a Leg> {
    if gx_state::mutant::on("cost-part-dropped") {
        return None;
    }
    ab.costs.get(usize::from(i))
}

/// The stage after the mana and `{T}`: the other cost parts, if any
/// (they come last, so `{T}` and the mana are paid while the source is
/// still there, CR 601.2h), else the commit.
pub(super) fn after_pay(ab: &Ability<'_>) -> u16 {
    if ab.costs.is_empty() {
        stage::COMMIT
    } else {
        stage::COSTS
    }
}
