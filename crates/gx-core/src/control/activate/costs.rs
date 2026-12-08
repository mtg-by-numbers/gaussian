//! `gx-core::control::activate::costs`: an activated ability's cost parts past mana and `{T}`
//! (CR 602.2b, 601.2h, 118.3): sacrifice the source, sacrifice chosen permanents (one of them
//! handing its power to the ability's X, [`power_x`]), move a chosen permanent or the source
//! itself to hand or exile ([`moved`]), tap chosen permanents (one of them a creature for its
//! power, [`tap`]), discard chosen cards, pay life, behold an object (a permanent or a card in
//! hand, [`yard`]); and the activation restrictions carried as legs (loyalty timing, once each
//! turn, only once, only as an instant, only if you control ...: [`requires`]) and a reduction
//! of the mana total (`reduce`).
//!
//! They are paid at stage [`super::stage::COSTS`], after the mana and
//! `{T}` (so those find the source where it was, 601.2h lets the parts be
//! paid in any order), under the activation's undo mark (D6). The frame's `part`
//! byte is the progress: the leg in bits 0 to 3, the objects chosen for it
//! in bits 4 to 7. A leg that needs a choice (which permanent, which card)
//! poses one `Choose` decision of the activator per object, listing every
//! candidate as slot + 16, ascending; each answer is paid at once, through
//! `act`, so replacements and look-back triggers see it (D4).
//!
//! Cost: an ability with no leg never enters this module (`costs` empty is one compare in
//! [`super::ready`]). Listing one with a single chosen leg counts that leg's candidates, walking
//! the zone's segment, never every slot. Two or more chosen legs, or a sacrificed source and a
//! chosen leg, are payable together (CR 602.2b, 118.3): the life legs sum, the source is no
//! candidate for another leg, and the legs that draw from one pool meet Hall's condition (one
//! walk per subset of at most four legs).

use core::mem::offset_of;

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, emit::CYCLED};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, ViewId};

use super::super::combat::{SlotSet, members};
use super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::act;
use crate::legal::{Sink, arg_of, class, class_of, code};

mod counters;
mod identity_life;
mod life;

/// The life a `LIFE_IDENTITY` leg pays (CR 903.4), for the Phyrexian search.
pub(super) use identity_life::of as identity_amount;
mod lost;
mod loyalty;
mod moved;
mod power_x;
mod random;
pub(super) mod reduce;
mod requires;
mod tap;
mod untap;
mod yard;
use life::pay_life;
pub(super) use lost::{lost, lost_with};
pub(super) use loyalty::counters as loyalty_counters;
pub use loyalty::{OBJECT_MARKS, clear_turn_marks};
pub(super) use moved::removes_self;
use moved::sacrifice;

const PART: usize = offset_of!(CastFrame, part);
const SEAT: usize = offset_of!(CastFrame, seat);
const OBJ: usize = offset_of!(CastFrame, obj);
/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
const SLOT_BASE: u32 = 16;
/// The most legs an ability may have and the most objects one leg may take:
/// the frame's `part` byte holds the leg in bits 0 to 3 and the count in
/// bits 4 to 7 (328-F4).
const NIBBLE: usize = 15;
/// The most chosen legs of one pool [`pool_ok`] decides exactly (Hall's
/// condition is one walk per subset, 2^4 - 1); no compiled card has more.
const POOL_LEGS: usize = 4;

/// Who pays: the activator, the source slot, whether the source is removed
/// as "this" (no candidate for another leg, [`removes_self`]), and a slot to
/// count as already gone ([`lost`]).
/// The last slot is one a mana ability has tapped: no candidate of a tap leg.
type Who = (u8, u16, bool, Option<u16>, Option<u16>);

/// Whether the object in `si` may pay leg `l` for `seat` with source
/// `me`: a permanent it controls (layer 2) for a sacrifice, never the
/// source for "another", a card in its hand for a discard, that passes the
/// leg's filter; never phased out (CR 702.26b). With `no_me` (the ability
/// sacrifices or moves its source as "this") the source is no candidate for
/// any leg.
fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    (seat, me, no_me, gone, tapped): Who,
    si: usize,
) -> bool {
    if gone.is_some_and(|g| usize::from(g) == si)
        || (tapped.is_some_and(|t| usize::from(t) == si) && tap::taps(l.kind))
    {
        return false;
    }
    if (no_me
        || matches!(l.kind, leg::SACRIFICE_OTHER | leg::TAP_POWER)
        || power_x::records(l.kind).is_some_and(|(_, other)| other))
        && si == usize::from(me)
    {
        return false;
    }
    let (z, st, obj, src) = {
        let r = cx.g.regions();
        let at = |i: usize| {
            r.slots.get(i).map_or(0, |s| {
                ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        };
        match r.slots.get(si) {
            Some(s) => (s.zone, s.status, at(si), at(usize::from(me))),
            None => return false,
        }
    };
    let n = cx.g.regions().n;
    if !yard::in_zone(l.kind, z, seat, n) || st & status::PHASED_OUT != 0 {
        return false;
    }
    // A tap cost needs an untapped permanent (CR 602.2b, 702.122a); no
    // summoning sickness test applies, since the tap is not its own `{T}`
    // (CR 302.6).
    if tap::taps(l.kind) && st & status::TAPPED != 0 {
        return false;
    }
    // CR 101.2, 614.17c: a replacement that keeps the permanent untapped makes
    // the tap the cost would pay no tap at all, so it is no candidate and adds
    // no power, as `cast::convoke` decides for its own taps.
    // Engine point (CR 614.17b): a cost holding a tap that can't happen is payable.
    if tap::taps(l.kind) && tap::cant_tap(cx, si) && !gx_state::mutant::on("cant-tap-cost-payable")
    {
        return false;
    }
    let v = cx.d.view();
    let Some(e) = gx_view::chars::get(&v, si) else {
        return false;
    };
    if yard::controlled(l.kind, z, n) && e.controller() != seat {
        return false;
    }
    let c = gx_view::chars::candidate(
        cx.env.derive.prog,
        &e,
        obj,
        &l.filter,
        cx.g.regions().slots.get(si),
    );
    let mut fx = FilterCx {
        controller: seat,
        // Engine point (CR 109.2, 602.2b): "another" reads no source.
        source: if gx_state::mutant::on("cost-source-unread") {
            u32::MAX
        } else {
            src
        },
        attached: if l.filter.reads_attached() && !gx_state::mutant::on("cost-attached-unread") {
            crate::trigger::attached_of(cx.g.regions().slots, src)
        } else {
            0
        },
        source_card: yard::source_card(cx.g, &l.filter, src),
        protector: crate::chosen::protector_cx(cx.g, &l.filter, src),
        ..FilterCx::default()
    };
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    if l.filter.reads_chosen() {
        crate::chosen::fill_cx(cx.g, &mut fx);
    }
    pf::test(&l.filter, &c, &fx)
}

/// The slots of the zone leg `l` draws from for `seat`, as a bit set: the
/// battlefield for a sacrifice, `seat`'s hand for a discard. Built from the
/// zone's segment (top first, not ascending), so walking the set with
/// [`members`] is ascending slot order with no sort and no slot scan.
#[inline(never)]
fn pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    seat: u8,
) -> SlotSet {
    let mut set = [0u32; super::SLOT_WORDS];
    let r = cx.g.regions();
    let z = yard::zone_of(l.kind, seat, r.n);
    // CR 701.4a: a behold leg also reads the payer's hand.
    let hand = (l.kind == spell_legs::BEHOLD).then(|| zone::hand(usize::from(seat)));
    for z in core::iter::once(z).chain(hand) {
        for &slot in zone::segment(r.order, r.zones, r.index, z) {
            if let Some(w) = set.get_mut(usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
        }
    }
    set
}

/// Calls `f` with each slot that may pay leg `l` for `seat`, ascending,
/// until it returns false. Every caller pulls `chars` first (the cost stage
/// and its listing do), so a pull error here is a caller bug, not a stall.
fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    mut f: impl FnMut(u16) -> bool,
) {
    if cx.pull(ViewId::Chars).is_err() {
        debug_assert!(false, "costs::each: Chars not pulled by the caller");
        return;
    }
    let set = pool(cx, l, who.0);
    for si in members(&set, 0) {
        if fits(cx, l, who, si) && !f(si as u16) {
            return;
        }
    }
}

/// Whether leg kind `k` takes chosen objects.
const fn chosen(k: u8) -> bool {
    matches!(
        k,
        leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::DISCARD
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::BEHOLD
    ) || power_x::records(k).is_some()
}

/// Whether leg kind `k` needs candidates of its own: the chosen legs and the
/// tap legs (CR 602.2b, 702.122a). A mana ability that spends one of them
/// leaves such a leg short, as it does a sacrifice leg ([`lost`]).
const fn needs_candidates(k: u8) -> bool {
    chosen(k) || tap::taps(k)
}

/// Whether `ab` sacrifices its source as "this" (`leg::SACRIFICE_SELF`,
/// CR 701.21a); a move of the source is [`removes_self`]'s.
pub(super) fn sacrifices_self(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.kind == leg::SACRIFICE_SELF)
}

/// Whether `ab` carries a leg that records a number on its own stack object
/// ([`power_x`], CR 400.7j; the announced X, `super::xcost`, CR 107.3a): the
/// frame keeps that object in [`targets`] for it, as it does for an ability
/// with targets.
pub(super) fn records_x(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| {
        matches!(
            l.kind,
            leg::X_MANA | spell_legs::LOYALTY_REMOVE_X | spell_legs::RECORD_PAID
        ) || power_x::records(l.kind).is_some()
    })
}

/// The slots that may pay leg `l`, as a set.
fn fit_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> SlotSet {
    let mut set = [0u32; super::SLOT_WORDS];
    each(cx, l, who, |si| {
        if let Some(w) = set.get_mut(usize::from(si) / 32) {
            *w |= 1 << (si % 32);
        }
        true
    });
    set
}

/// Hall's condition over the chosen legs of one pool (CR 602.2b, 118.3):
/// for every non-empty subset of them, the slots fitting at least one of its
/// legs number at least the sum of their counts, a slot counted once. Exact
/// for up to [`POOL_LEGS`] legs; with more it is false (no compiled card has
/// more).
#[inline(never)]
fn pool_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    legs: &[Leg],
    class: u8,
) -> bool {
    let mut sets = [[0u32; super::SLOT_WORDS]; POOL_LEGS];
    let mut need = [0u32; POOL_LEGS];
    let mut m = 0;
    for l in legs
        .iter()
        .filter(|l| chosen(l.kind) && yard::class(l.kind) == class)
    {
        let (Some(s), Some(n)) = (sets.get_mut(m), need.get_mut(m)) else {
            return false;
        };
        *s = fit_set(cx, l, who);
        *n = u32::from(l.n);
        m += 1;
    }
    (1usize..1 << m).all(|sub| {
        let mut union = [0u32; super::SLOT_WORDS];
        let mut want = 0;
        for (i, (s, &n)) in sets.iter().zip(&need).enumerate().take(m) {
            if sub >> i & 1 != 0 {
                want += n;
                for (u, &w) in union.iter_mut().zip(s) {
                    *u |= w;
                }
            }
        }
        union.iter().map(|w| w.count_ones()).sum::<u32>() >= want
    })
}

/// Whether `ab` carries an "activate only as an instant" restriction
/// (`leg::INSTANT_ONLY`, CR 602.5e), so it cannot be activated while paying
/// a cost (CR 605.3a).
pub(super) fn instant_only(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.kind == leg::INSTANT_ONLY)
}

/// Whether `seat` can pay every leg of `ab` from source `slot` now (CR
/// 602.2b): the life legs together (119.4, 118.3), and for the chosen legs
/// enough distinct candidates together, the source being no candidate when
/// it is sacrificed as "this". An ability with more legs than the frame's
/// nibble holds, or a leg of more objects, is never payable (328-F4).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    payable_without(cx, seat, slot, ab, (None, None))
}

/// [`payable`] with the permanent in slot `gone` counted as no candidate:
/// what is left to pay with once a mana ability has sacrificed it.
fn payable_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    (gone, tapped): (Option<u16>, Option<u16>),
) -> bool {
    if ab.costs.len() > NIBBLE {
        return false;
    }
    let (mut life, mut picks) = (0i64, 0usize);
    let (mut has_loyalty, mut remove_loyalty, mut once) = (false, 0u32, false);
    let who = (seat, slot, removes_self(ab), gone, tapped);
    for l in ab.costs {
        match l.kind {
            leg::LIFE => life += i64::from(l.n),
            leg::LIFE_IDENTITY | spell_legs::LIFE_HALF => {
                match identity_life::of(cx.g, seat, l.kind) {
                    Some(k) => life += i64::from(k),
                    None => return false,
                }
            }
            leg::SACRIFICE_SELF | spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE => {}
            // CR 606.4, 107.3a: `-X` may announce 0, so it needs no counter yet.
            leg::LOYALTY_ADD | spell_legs::LOYALTY_REMOVE_X => has_loyalty = true,
            leg::LOYALTY_REMOVE => {
                has_loyalty = true;
                remove_loyalty = remove_loyalty.saturating_add(u32::from(l.n));
            }
            leg::ONCE_PER_TURN => once = true,
            spell_legs::ONCE_EVER if loyalty::spent(cx.g, slot, ab.effect.routine) => {
                return false;
            }
            spell_legs::ONCE_EVER => {}
            // CR 107.6, 602.2b, 302.6: a tapped source that may be untapped.
            spell_legs::UNTAP_SELF if !untap::payable(cx, slot) => return false,
            spell_legs::UNTAP_SELF => {}
            // CR 601.2h: the discard legs are tested together below.
            leg::DISCARD_RANDOM => {}
            // CR 118.13: its options are tested together by `flex::pays`.
            leg::INSTANT_ONLY | leg::FLEX_PIP | leg::X_MANA => {}
            // CR 601.2f, 118.7: a reduction of the total, not a part to pay;
            // it is applied where the total is locked ([`reduce`]).
            leg::REDUCE_EACH | leg::REDUCE_IF | spell_legs::RECORD_PAID => {}
            // CR 602.1b, 602.5: checked as the activation begins, so a
            // permanent a mana ability sacrifices later (`gone`) still counts.
            leg::REQUIRES_CONTROL => {
                if !requires::holds(cx, seat, slot, l) {
                    return false;
                }
            }
            // CR 602.5b, 201.2: as REQUIRES_CONTROL, `n` of one name.
            leg::REQUIRES_SAME_NAME => {
                if !requires::same_name(cx, seat, slot, l) {
                    return false;
                }
            }
            // A leg that records the sacrificed object's number records
            // exactly one object's: any other count is a program error.
            k if power_x::records(k).is_some() && l.n != 1 => return false,
            // CR 602.2b, 702.122a: enough candidates, or enough total power.
            // A tap leg takes no pick of the sacrifice pool (`picks`).
            leg::TAP_UNTAPPED if usize::from(l.n) > NIBBLE => return false,
            leg::TAP_UNTAPPED | leg::TAP_POWER => {
                // CR 107.5, 601.2h: `{T}` taps the source before the cost
                // stage, so it is no candidate for the leg it would pay.
                let w = (who.0, who.1, who.2, who.3.or(ab.tap.then_some(slot)), who.4);
                if !tap::payable(cx, l, w) {
                    return false;
                }
            }
            // CR 118.3, 602.2b, 122.6: put or remove counters on the source.
            leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF => {
                if !counters::payable(cx, slot, l) {
                    return false;
                }
            }
            k if chosen(k) && usize::from(l.n) <= NIBBLE => picks += 1,
            _ => return false,
        }
    }
    if has_loyalty && !loyalty::ready(cx.g, seat, slot, remove_loyalty) {
        return false;
    }
    if once && loyalty::used(cx.g, slot, loyalty::once_link(ab.effect.routine)) {
        return false;
    }
    // CR 119.4, 119.8, 118.12, 614.17c: paying life is loss of life, so a
    // player under a `class::CANT` loss replacement cannot pay a non-zero life
    // cost. A view that cannot be pulled proves no prohibition.
    if life > 0
        && !super::super::pay::can_pay_life(cx, seat, i32::try_from(life).unwrap_or(i32::MAX))
    {
        return false;
    }
    if !random::payable(cx, (seat, slot), ab.costs) {
        return false;
    }
    match picks {
        0 => true,
        1 => ab.costs.iter().filter(|l| chosen(l.kind)).all(|l| {
            let mut k = 0u16;
            each(cx, l, who, |_| {
                k += 1;
                k < l.n
            });
            k >= l.n
        }),
        _ => (0..4).all(|c| pool_ok(cx, who, ab.costs, c)),
    }
}

/// What the cost stage did.
pub(super) enum Paid {
    /// Every leg is paid.
    Done,
    /// It paid one part or poses a choice: the frame runs on.
    On(Flow),
    /// A leg cannot be paid: the caller rolls the activation back.
    Fail,
}

/// Runs the cost stage: pays the leg in `part`, or poses its next choice.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let part = cx.read(at + PART, 1) as u8;
    let (i, k) = (part & 15, part >> 4);
    let Some(l) = ab.costs.get(usize::from(i)) else {
        cx.set(at + PART, 1, 0)?;
        return Ok(Paid::Done);
    };
    // The leg index moves on inside its nibble: past 15 is a failure (328-F4).
    let Some(nx) = i.checked_add(1).filter(|&x| usize::from(x) <= NIBBLE) else {
        return Ok(Paid::Fail);
    };
    let next = |_: u8| u64::from(nx);
    match l.kind {
        leg::LIFE => return pay_life(cx, f, src, seat, l.n, nx),
        leg::LIFE_IDENTITY | spell_legs::LIFE_HALF => match identity_life::of(cx.g, seat, l.kind) {
            Some(n) => {
                return pay_life(cx, f, src, seat, u16::try_from(n).unwrap_or(u16::MAX), nx);
            }
            None => return Ok(Paid::Fail),
        },
        leg::SACRIFICE_SELF | spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE => {
            cx.set(at + PART, 1, next(i))?;
            // CR 701.21a: the object goes to its owner's graveyard; CR 118.3,
            // 602.2b: the source returns to its owner's hand (400.3) or is
            // exiled (406.2).
            if l.kind == leg::SACRIFICE_SELF {
                sacrifice(cx, f, src)?;
            } else {
                moved::pay(cx, f, src, l.kind == spell_legs::MOVE_SELF_EXILE)?;
            }
        }
        // CR 107.4f, 119.4: a symbol announced as 2 life is paid here.
        leg::FLEX_PIP => {
            let n = super::flex::life_at(cx, f, ab, usize::from(i));
            return pay_life(cx, f, src, seat, n, nx);
        }
        // CR 701.9b: no one chooses the cards.
        leg::DISCARD_RANDOM => return random::pay(cx, f, seat, (ab, l), nx),
        // CR 107.6: the source untaps.
        spell_legs::UNTAP_SELF => return untap::pay(cx, f, src, nx),
        leg::LOYALTY_ADD => return loyalty::pay_loyalty(cx, f, src, true, l.n, nx),
        leg::LOYALTY_REMOVE => return loyalty::pay_loyalty(cx, f, src, false, l.n, nx),
        // CR 606.4, 107.3a: `n` times the announced X.
        spell_legs::LOYALTY_REMOVE_X => {
            let x = u16::from(super::xcost::announced(cx, f)).saturating_mul(l.n);
            return loyalty::pay_loyalty(cx, f, src, false, x, nx);
        }
        leg::ONCE_PER_TURN => return loyalty::pay_once(cx, f, src, ab.effect.routine, nx),
        spell_legs::ONCE_EVER => return loyalty::pay_once_ever(cx, f, src, ab.effect.routine, nx),
        // An activation instruction, not a cost: it was checked when the
        // ability was offered and is never paid; a permanent it counted may
        // have gone to an earlier leg since (CR 602.1b, 602.5, 601.2h). The
        // reduction is not a part either: it lowered the total when that was
        // locked (CR 601.2f, 118.7).
        leg::INSTANT_ONLY
        | leg::REQUIRES_CONTROL
        | leg::REQUIRES_SAME_NAME
        | leg::REDUCE_EACH
        | leg::REDUCE_IF
        | spell_legs::RECORD_PAID
        | leg::X_MANA => cx.set(at + PART, 1, next(i))?,
        // CR 702.122a: any number of creatures whose total power is at least
        // `n`, ending on `DONE` or when none is left to tap.
        leg::TAP_POWER => {
            let w = who(cx, f, ab);
            return tap::run_power(cx, f, w, l, part, nx);
        }
        // CR 118.3, 602.2b, 122.6: the source gains or loses the counters as
        // a cost, in the cost stage under the undo mark.
        leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF => {
            return counters::pay(cx, f, src, l, nx);
        }
        _ if u16::from(k) >= l.n => cx.set(at + PART, 1, next(i))?,
        _ => {
            // A leg with fewer candidates than it still needs cannot be
            // paid: the activation rolls back, never a decision with no
            // option (CR 602.2b, 601.2h, 734.1).
            let need = l.n - u16::from(k);
            let (mut have, w) = (0u16, who(cx, f, ab));
            each(cx, l, w, |_| {
                have += 1;
                have < need
            });
            if have < need {
                return Ok(Paid::Fail);
            }
            return Ok(Paid::On(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            })));
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Proposes one event through `act` (D4). `Ok(false)` when no row was emitted
/// or every one was skipped (a `class::CANT` replacement, CR 614.17c), so the
/// event did not happen; a batch waiting in a `Replace` frame reports `true`,
/// since that frame decides its rows when it resolves.
fn emit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: &Event,
) -> Result<bool, StepError> {
    let env = &mut *cx.env;
    let acted = act::act::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        &mut env.derive,
        core::slice::from_ref(ev),
        &[],
        &[],
    )
    .map_err(|e| super::super::replace::step_error(e, f))?;
    Ok(match acted {
        act::Acted::Done {
            emitted, result, ..
        } => {
            // Engine point (CR 118.11): a payment modified by a replacement
            // effect is treated as unpaid.
            if gx_state::mutant::on("modified-payment-unpaid")
                && result & (crate::replace::result::MODIFIED | crate::replace::result::INSTEAD)
                    != 0
            {
                return Ok(false);
            }
            emitted > 0 && result & crate::replace::result::SKIPPED == 0
        }
        act::Acted::Suspended { .. } => true,
    })
}

/// CR 701.4a, 701.20a: a beheld card in hand is revealed to every player; a
/// beheld permanent is only chosen.
fn behold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    let n = cx.g.regions().n;
    let on_bf =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .is_some_and(|s| s.zone == zone::battlefield(n));
    if on_bf {
        return Ok(());
    }
    let all = (1u32 << n) - 1;
    let ev = Event::new(gx_state::event::EventKind::Reveal, 0)
        .with_a(o.to_u32())
        .with_b(all);
    emit(cx, f, &ev).map(|_| ())
}

/// The leg the frame's `part` names, if it is a chosen one.
fn chosen_leg<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'a>,
) -> Option<(Leg, u8)> {
    let part = cx.read(f.at as usize + PART, 1) as u8;
    let l = *ab.costs.get(usize::from(part & 15))?;
    (chosen(l.kind) || tap::taps(l.kind)).then_some((l, part))
}

/// The cost decision's list: each candidate for the leg in `part`, as
/// `CHOOSE | slot + 16`, ascending; never the source for a sacrifice it
/// also pays as "this"; a power-sum leg's is [`tap::list`] (CR 702.122a). A
/// view-pool capacity stall is returned, so `step` counts it (D5).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let Some((l, _)) = chosen_leg(cx, f, ab) else {
        return Ok(());
    };
    let seat = who(cx, f, ab);
    if l.kind == leg::TAP_POWER {
        tap::list(cx, f, &l, seat, sink);
        return Ok(());
    }
    each(cx, &l, seat, |si| {
        sink.push(code(class::CHOOSE, u32::from(si) + SLOT_BASE))
    });
    Ok(())
}

/// Answers a cost decision: the chosen object is checked and paid at once
/// (CR 601.2h), and the leg's count moves on.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    action: u32,
) -> Result<(), StepError> {
    let (l, part) = chosen_leg(cx, f, ab).ok_or(StepError::OutOfRange)?;
    // CR 702.122a: `DONE` stops a tap-for-power leg once its total reaches
    // `n`; no other leg of this stage takes it.
    if class_of(action) == class::DONE {
        return tap::stop(cx, f, &l, part);
    }
    let a = arg_of(action);
    if class_of(action) != class::CHOOSE || a < SLOT_BASE {
        return Err(StepError::OutOfRange);
    }
    let si = (a - SLOT_BASE) as usize;
    let seat = who(cx, f, ab);
    cx.pull(ViewId::Chars)?;
    if !fits(cx, &l, seat, si) {
        return Err(StepError::OutOfRange);
    }
    // CR 400.7j: the number a paid card or tapped creature hands the effect.
    power_x::record_paid(cx, f, ab, &l, si)?;
    if tap::taps(l.kind) {
        return tap::pick(cx, f, (si, seat), &l, part);
    }
    let inc = cx.g.regions().slots.get(si).map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    let moved = part.checked_add(16).ok_or(StepError::OutOfRange)?;
    cx.set(f.at as usize + PART, 1, u64::from(moved))?;
    if l.kind == leg::DISCARD {
        let to = pack_dest(zone::graveyard(usize::from(seat.0)), Pos::Top);
        // CR 702.29c: a discard paid as a cycling cost is marked.
        let cycled = ab.zone & super::hand::CYCLING != 0;
        let ev = Event::zone_move(0, o.to_u32(), to, Cause::Discard);
        return emit(cx, f, &if cycled { ev.with_flags(CYCLED) } else { ev }).map(|_| ());
    }
    // CR 701.4a: the beheld object stays where it is; a card in hand is
    // revealed to every player.
    if l.kind == spell_legs::BEHOLD {
        return behold(cx, f, o);
    }
    // CR 118.3, 602.2b, 400.3, 406.2: chosen move legs (battlefield, graveyard, hand).
    if moved::pay_chosen(cx, f, o, l.kind)? {
        return Ok(());
    }
    // CR 400.7j: the power the leg records is the object's as it is
    // sacrificed, so it is read before the move.
    if power_x::records(l.kind).is_some() {
        power_x::record(cx, f, si, l.kind)?;
    }
    if !sacrifice(cx, f, o)? {
        cx.set(f.at as usize + PART, 1, u64::from(part))?;
    }
    Ok(())
}

/// The frame's activator, source slot, and whether the source is sacrificed
/// as "this" (no candidate for another leg).
fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Who {
    let at = f.at as usize;
    let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    (
        cx.read(at + SEAT, 1) as u8,
        src.slot,
        removes_self(ab),
        None,
        None,
    )
}
