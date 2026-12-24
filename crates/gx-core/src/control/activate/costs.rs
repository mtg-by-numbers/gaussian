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

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, emit::CYCLED};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::ViewId;

use super::super::combat::members;
use super::super::step::{self, Proposed};
use super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::act;
use crate::legal::{Sink, arg_of, class, class_of, code};

pub(crate) mod could;
mod counters;
mod discard_hand;
mod energy;
mod evidence;
mod exert;
mod taphost;
pub(super) use energy::most as energy_most;
mod grant;
pub(super) use counters::remove_reps;
pub(super) use grant::KEY as GRANT_KEY;
mod identity_life;
mod kw;
pub(super) use kw::takes;
pub(super) mod life;

/// The life a `LIFE_IDENTITY` leg pays (CR 903.4), for the Phyrexian search.
pub(super) use identity_life::of as identity_amount;
mod lost;
mod loyalty;
pub(super) use loyalty::uses_this_turn;
mod moved;
pub(super) mod outer;
pub use outer::Outer;
pub(super) mod pick;
pub(in crate::control) mod power;
mod progress;
pub use progress::{Progress, progress};
mod power_x;
mod random;
pub(super) mod reduce;
mod requires;
mod sacrifice_all;
pub(super) mod tap;
mod untap;
mod yard;
use life::pay_life;
pub(super) use lost::{kept_leg, lost, lost_with};
pub use loyalty::{OBJECT_MARKS, clear_turn_marks};
pub(super) use loyalty::{cant as cant_loyalty, counters as loyalty_counters};
pub(super) use moved::removes_self;
use moved::sacrifice;
pub(super) use pick::{Who, each_unordered, needs_candidates, x_window};
pub(in crate::control) use pick::{cant_give, gives_watched};
use pick::{chosen, each, fit_set, fits, pool_ok};
pub(super) use requires::stays_off;
pub(super) use tap::{Crew, crew_payable};

const PART: usize = offset_of!(CastFrame, part);
pub(super) const SEAT: usize = offset_of!(CastFrame, seat);
pub(super) const OBJ: usize = offset_of!(CastFrame, obj);
/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
pub(super) const SLOT_BASE: u32 = 16;
/// The most legs an ability may have and the most objects one leg may take:
/// the frame's `part` byte holds the leg in bits 0 to 3 and the count in
/// bits 4 to 7 (328-F4).
const NIBBLE: usize = 15;
/// The picks of a leg of more than [`NIBBLE`] objects: the u16 at the cost
/// plan's `legs[2]` (05-cost-plan.toml, offset 26), which an `Activate` frame
/// leaves unused (its `{X}` choices, symbol cursor and X-done flag are `legs[0]`
/// and `legs[1]`, offsets 22 to 25).
const PICKS_AT: usize = offset_of!(CastFrame, plan) + 26;
/// The most chosen legs of one pool [`pool_ok`] decides exactly (Hall's
/// condition is one walk per subset, 2^4 - 1); no compiled card has more.
const POOL_LEGS: usize = 4;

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
            leg::X_MANA
                | spell_legs::LOYALTY_REMOVE_X
                | spell_legs::TAP_UNTAPPED_X
                | spell_legs::SACRIFICE_X
                | spell_legs::RECORD_PAID
        ) || power_x::records(l.kind).is_some()
    })
}

/// Whether leg kind `k` takes objects the activator chooses.
pub(super) const fn takes_objects(k: u8) -> bool {
    needs_candidates(k)
}

/// Whether leg kind `k` is no part of what the activator pays: a limit, a test made as
/// the activation begins, or a change of the total (CR 602.5b, 601.2f).
pub(in crate::control) const fn no_payment(k: u8) -> bool {
    matches!(
        k,
        leg::INSTANT_ONLY
            | leg::ONCE_PER_TURN
            | leg::REDUCE_EACH
            | leg::REDUCE_IF
            | spell_legs::ONCE_EVER
            | spell_legs::MAX_PER_TURN
            | spell_legs::RECORD_PAID
    ) || requires::never_paid(k)
}

/// Whether `ab` carries an "activate only as an instant" restriction
/// (`leg::INSTANT_ONLY`, CR 602.5e), so it cannot be activated while paying
/// a cost (CR 605.3a).
pub(super) fn instant_only(ab: &Ability<'_>) -> bool {
    // Engine point (wrong): it can be activated while paying, and the payment judge counts it.
    ab.costs.iter().any(|l| l.kind == leg::INSTANT_ONLY)
        && !gx_state::mutant::on("instant-only-pays")
}

/// Whether `ab` is activated only with priority: as an instant or as a sorcery (CR 602.5e,
/// 602.5d). Who pays a cost has none (CR 601.2g, 605.3a), also where the stack is empty: for
/// a special action or a mana ability (CR 116.2h, 605.3b).
#[inline]
pub(super) fn needs_priority(ab: &Ability<'_>) -> bool {
    // Engine point (wrong): the sorcery timing test alone, which an empty stack passes.
    let sorcery = ab.effect.timing == gx_prog::spell::Timing::Sorcery;
    instant_only(ab) || sorcery && !gx_state::mutant::on("sorcery-mana-pays-a-cost")
}

/// Whether `seat` can pay every leg of `ab` from source `slot` now (CR
/// 602.2b): the life legs together (119.4, 118.3), and for the chosen legs
/// enough distinct candidates together, the source being no candidate when
/// it is sacrificed as "this". An ability with more legs than the frame's
/// nibble holds is never payable (328-F4).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    payable_at(cx, seat, slot, ab, 0)
}

/// [`payable`] for the ability at place `at` of the permanent (its index plus
/// one, 0 when unknown): an ability an effect granted is spent by its own
/// grant (CR 602.5c, [`grant`]).
pub(super) fn payable_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    at: u8,
) -> bool {
    let ok = payable_without(cx, seat, slot, ab, (None, None), at);
    if !ok && ab.mana {
        // Another mana ability can still put the cards there (CR 601.2g).
        let digs = |l: &Leg| yard::digs(l.kind);
        // Engine point (wrong): what cannot be activated now never can.
        let never = gx_state::mutant::on("listing-unready-source-is-never-ready");
        if !never && ab.costs.iter().any(digs) {
            cx.env.left_out.note(slot);
        }
    }
    ok
}

/// The mark value of the "only once" ability `ab` at place `at` ([`grant::key`]):
/// 0 unless an effect granted it; a mana ability is 0 too ([`grant`]).
pub(super) fn grant_key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    at: u8,
) -> u16 {
    if at == 0 || ab.mana || !ab.costs.iter().any(|l| l.kind == spell_legs::ONCE_EVER) {
        return 0;
    }
    grant::key(cx, slot, ab.effect.routine, at)
}

/// The per-object key stored in a `ONCE_EVER` mark: a split mana ability shares
/// its `n` (> 1) across every colour row so activating one exhausts all of them
/// (CR 602.5b, 605.1a); a single row keeps its routine id.
#[inline]
fn once_ever_key(n: u16, routine: u16) -> u16 {
    // Engine point `exhaust-key-shared` (CR 702.177): wrong, every once-only
    // ability of one object reads and writes one shared mark.
    if gx_state::mutant::on("exhaust-key-shared") {
        return 0;
    }
    if n > 1 { n } else { routine }
}

/// The per-object key for a `ONCE_PER_TURN` mark: a split mana ability shares
/// its `n` (> 1) across every colour row so activating one blocks every other
/// colour for the rest of the turn (CR 602.5b, 605.1a); a single row keeps its
/// routine id.
#[inline]
pub(super) fn once_per_turn_key(n: u16, routine: u16) -> u16 {
    if n > 1 && !gx_state::mutant::on("once-per-turn-shared-key-ignored") {
        n
    } else {
        routine
    }
}

/// [`payable`] with the permanent in slot `gone` counted as no candidate:
/// what is left to pay with once a mana ability has sacrificed it.
pub(super) fn payable_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    (gone, tapped): (Option<Outer>, Option<u16>),
    at: u8,
) -> bool {
    if ab.costs.len() > NIBBLE {
        return false;
    }
    let (mut life, mut picks, mut has_random) = (0i64, 0usize, false);
    let (mut has_loyalty, mut remove_loyalty) = (false, 0u32);
    let who = (
        seat,
        slot,
        ab.costs.len() > 1 && removes_self(ab),
        gone,
        tapped,
    );
    for l in ab.costs {
        cx.env.cond_fields |= requires::leg_reads(l); // even if the test fails (CR 601.2a)
        match l.kind {
            leg::LIFE => life += i64::from(l.n),
            leg::LIFE_IDENTITY | spell_legs::LIFE_HALF => {
                match identity_life::of(cx.g, seat, l.kind) {
                    Some(k) => life += i64::from(k),
                    None => return false,
                }
            }
            // CR 614.17b: a sacrifice that can't happen is no cost to pay.
            leg::SACRIFICE_SELF if !moved::sacrifice_payable(cx, seat, slot) => return false,
            leg::SACRIFICE_SELF | spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE => {}
            // CR 606.4, 107.3a: `-X` may announce 0, so it needs no counter yet.
            leg::LOYALTY_ADD | spell_legs::LOYALTY_REMOVE_X => has_loyalty = true,
            leg::LOYALTY_REMOVE => {
                has_loyalty = true;
                remove_loyalty = remove_loyalty.saturating_add(u32::from(l.n));
            }
            leg::ONCE_PER_TURN | spell_legs::ONCE_EVER | spell_legs::MAX_PER_TURN
                if loyalty::limit_spent(cx, (seat, slot), (ab, l, at)) =>
            {
                return false;
            }
            leg::ONCE_PER_TURN | spell_legs::ONCE_EVER | spell_legs::MAX_PER_TURN => {}
            // CR 107.6, 602.2b, 302.6: a tapped source that may be untapped.
            spell_legs::UNTAP_SELF if !untap::payable(cx, slot) => return false,
            spell_legs::UNTAP_SELF => {}
            // CR 602.2b, 701.26a: the host must be untapped and tappable.
            spell_legs::TAP_HOST if !taphost::payable(cx, slot) => return false,
            spell_legs::TAP_HOST => {}
            leg::DISCARD_RANDOM => has_random = true,
            spell_legs::EXERT_SELF => {}
            // CR 614.17b: a whole set one permanent of which can't be sacrificed.
            _ if sacrifice_all::short(cx, l, who) => return false,
            // CR 107.14, 118.3: every energy leg together, summed.
            spell_legs::PAY_ENERGY if !energy::payable(cx, seat, ab.costs) => return false,
            // CR 118.3, 701.9a: an empty hand or set pays the leg.
            spell_legs::DISCARD_HAND
            | spell_legs::SACRIFICE_ALL
            | spell_legs::TAP_UNTAPPED_X
            | spell_legs::SACRIFICE_X
            | spell_legs::PAY_ENERGY
            | spell_legs::LIFE_VALUE => {}
            // CR 118.13, 118.6: options tested by `flex::pays`; no cost: `source_cost`.
            leg::INSTANT_ONLY | leg::FLEX_PIP | leg::X_MANA | spell_legs::MANA_COST_OF_SOURCE => {}
            // CR 601.2f, 118.7: no part to pay, it lowers the locked total ([`reduce`]).
            leg::REDUCE_EACH | leg::REDUCE_IF | spell_legs::RECORD_PAID => {}
            // CR 602.1b, 602.5: checked as the activation begins, so a
            // permanent a mana ability sacrifices later (`gone`) still counts.
            leg::REQUIRES_CONTROL => {
                if !requires::holds(cx, seat, slot, l) {
                    return false;
                }
            }
            // CR 602.5b, 201.2: as REQUIRES_CONTROL, `n` of one name; or
            // (CR 106.7) a permanent passing the filter could make type `n`.
            k if requires::is_other(k) => {
                if !requires::other(cx, seat, slot, l) {
                    return false;
                }
            }
            // A leg that records the sacrificed object's number records
            // exactly one object's: any other count is a program error.
            k if power_x::records(k).is_some() && l.n != 1 => return false,
            // CR 602.2b, 702.122a: enough candidates, or enough total power.
            // A tap leg takes no pick of the sacrifice pool (`picks`).
            k if tap::taps(k) || k == spell_legs::COLLECT_EVIDENCE => {
                // CR 107.5, 601.2h: `{T}` taps the source before the cost
                // stage, so it is no candidate for the leg it would pay, whichever
                // permanent is gone.
                let w = (who.0, who.1, who.2 || ab.tap, who.3, who.4);
                if !tap::payable(cx, l, w) {
                    return false;
                }
            }
            // CR 118.3, 602.2b, 122.6: put or remove counters on the source.
            leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF => {
                if !counters::payable(cx, (slot, seat), l) {
                    return false;
                }
            }
            spell_legs::FORAGE if !kw::forage_payable(cx, who, l) => return false,
            spell_legs::FORAGE => {}
            k if chosen(k) => picks += 1,
            _ => return false,
        }
    }
    if has_loyalty && !loyalty::ready(cx, (seat, slot), ab, remove_loyalty) {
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
    if has_random && !random::payable(cx, (seat, slot), ab.costs) {
        return false;
    }
    match picks {
        0 => true,
        1 => ab
            .costs
            .iter()
            .filter(|l| chosen(l.kind))
            .all(|l| pick::one_ok(cx, l, who)),
        _ => (0..4).chain(Some(5)).all(|c| pool_ok(cx, who, ab.costs, c)),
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

/// Whether the source `src` of an activation is no longer that object (CR 400.7): a mana ability
/// that paid for it gave it up. A cost that needs it cannot be paid then, and the activation is
/// taken back (CR 118.3, 601.2h, 734.1).
pub(super) fn gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: ObjRef,
) -> bool {
    gx_state::store::resolve(cx.g.regions().slots, src).is_none()
}

/// What becomes of the part of the cost at `at` that taps, moves or untaps a source that is
/// [`gone`], as it left while the mana was made: it cannot be paid (CR 118.3, 601.2h).
fn of_gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    next: u8,
) -> Result<Paid, StepError> {
    // Engine point (wrong): that part counts as paid.
    if gx_state::mutant::on("cost-of-a-gone-source-is-free") {
        cx.set(at + PART, 1, u64::from(next))?;
        return Ok(Paid::On(Flow::Continue));
    }
    Ok(Paid::Fail)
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
    let i = part & 15;
    let Some(l) = super::pay::leg(ab, i) else {
        cx.set(at + PART, 1, 0)?;
        return Ok(Paid::Done);
    };
    let (part, k) = begin_picks(cx, f, l, part)?;
    // The leg index moves on inside its nibble: past 15 is a failure (328-F4).
    let Some(nx) = i.checked_add(1).filter(|&x| usize::from(x) <= NIBBLE) else {
        return Ok(Paid::Fail);
    };
    match l.kind {
        k if moved::by_source(k) && gone(cx, src) => return of_gone(cx, at, nx),
        leg::LIFE => return pay_life(cx, f, src, seat, l.n, nx),
        spell_legs::LIFE_VALUE => return life::pay_value(cx, f, src, seat, l.n, nx),
        leg::LIFE_IDENTITY | spell_legs::LIFE_HALF => match identity_life::of(cx.g, seat, l.kind) {
            Some(n) => {
                return pay_life(cx, f, src, seat, u16::try_from(n).unwrap_or(u16::MAX), nx);
            }
            None => return Ok(Paid::Fail),
        },
        leg::SACRIFICE_SELF | spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE => {
            cx.set(at + PART, 1, u64::from(nx))?;
            // CR 701.21a: the object goes to its owner's graveyard; CR 118.3,
            // 602.2b: the source returns to its owner's hand (400.3) or is
            // exiled (406.2).
            if l.kind == leg::SACRIFICE_SELF {
                sacrifice(cx, f, src)?;
            } else {
                moved::pay(cx, f, src, l.kind == spell_legs::MOVE_SELF_EXILE)?;
            }
        }
        // CR 107.4f, 119.4: a symbol announced as 2 life is paid here (the source's at its leg).
        leg::FLEX_PIP | spell_legs::MANA_COST_OF_SOURCE => {
            let n = super::flex::life_at(cx, f, ab, usize::from(i));
            return pay_life(cx, f, src, seat, n, nx);
        }
        // CR 701.9b: no one chooses the cards.
        leg::DISCARD_RANDOM => return random::pay(cx, f, seat, (ab, l), nx),
        // CR 701.9a, 118.3: the whole hand, one batch, no decision.
        spell_legs::DISCARD_HAND => return discard_hand::pay(cx, f, seat, nx),
        spell_legs::SACRIFICE_ALL => return sacrifice_all::pay(cx, f, (ab, l), nx),
        // CR 107.14, 118.3: energy counters leave the payer.
        spell_legs::PAY_ENERGY => return energy::pay(cx, f, seat, l.n, nx),
        // CR 107.6: the source untaps.
        spell_legs::UNTAP_SELF => return untap::pay(cx, f, src, nx),
        spell_legs::EXERT_SELF => return exert::pay(cx, f, src, (seat, nx)),
        // CR 701.26a: the permanent the source is attached to taps.
        spell_legs::TAP_HOST => return taphost::pay(cx, f, src, nx),
        leg::LOYALTY_ADD => return loyalty::pay_loyalty(cx, f, src, true, l.n, nx),
        leg::LOYALTY_REMOVE => return loyalty::pay_loyalty(cx, f, src, false, l.n, nx),
        // CR 606.4, 107.3a: `n` times the announced X.
        spell_legs::LOYALTY_REMOVE_X => {
            let x = u16::from(super::xcost::announced(cx, f)).saturating_mul(l.n);
            return loyalty::pay_loyalty(cx, f, src, false, x, nx);
        }
        leg::ONCE_PER_TURN => {
            return loyalty::pay_once(cx, f, src, once_per_turn_key(l.n, ab.effect.routine), nx);
        }
        spell_legs::MAX_PER_TURN => {
            return loyalty::pay_max_per_turn(cx, f, src, (ab.effect.routine, l.n), nx);
        }
        spell_legs::ONCE_EVER => {
            let grant = cx.read(at + GRANT_KEY, 2) as u16;
            let key = once_ever_key(l.n, ab.effect.routine);
            return loyalty::pay_once_ever(cx, f, src, (key, grant), nx);
        }
        // An activation instruction, not a cost: it was checked when the
        // ability was offered and is never paid; a permanent it counted may
        // have gone to an earlier leg since (CR 602.1b, 602.5, 601.2h). The
        // reduction is not a part either: it lowered the total when that was
        // locked (CR 601.2f, 118.7).
        // Read as a `leg::TAP_UNTAPPED` of the announced X (`xcost::at_costs`).
        spell_legs::TAP_UNTAPPED_X | spell_legs::SACRIFICE_X => return Ok(Paid::Fail),
        leg::INSTANT_ONLY
        | leg::REDUCE_EACH
        | leg::REDUCE_IF
        | spell_legs::RECORD_PAID
        | leg::X_MANA => cx.set(at + PART, 1, u64::from(nx))?,
        k if requires::never_paid(k) => cx.set(at + PART, 1, u64::from(nx))?,
        // CR 702.122a: any number of creatures whose total power is at least
        // `n`, one pick list.
        leg::TAP_POWER | spell_legs::TAP_POWER_SADDLE => {
            let w = who(cx, f, ab);
            return power::run(cx, f, w, l, (part, nx));
        }
        spell_legs::COLLECT_EVIDENCE => {
            let w = who(cx, f, ab);
            return evidence::run(cx, f, w, l, (part, nx));
        }
        // CR 118.3, 602.2b, 122.6: the source gains or loses the counters as
        // a cost, in the cost stage under the undo mark.
        leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF => {
            return counters::pay(cx, f, src, l, nx);
        }
        _ if k >= kw::picks(l) => cx.set(at + PART, 1, u64::from(nx))?,
        _ => return ask(cx, f, ab, (l, k), seat),
    }
    Ok(Paid::On(Flow::Continue))
}

/// The decision for the chosen leg `l` with `k` objects chosen: a leg with
/// fewer candidates than it still needs cannot be paid, so the activation rolls
/// back, never a decision with no option (CR 602.2b, 601.2h, 734.1); a mana
/// ability that automatic payment began gives its object up by the rule's
/// pick, with no decision.
fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    (l, k): (&Leg, u16),
    seat: u8,
) -> Result<Paid, StepError> {
    let need = kw::need(l, k);
    let (mut have, w) = (0u16, who(cx, f, ab));
    each_unordered(cx, l, w, |_| {
        have += 1;
        have < need
    });
    if have < need {
        return Ok(Paid::Fail);
    }
    if ab.mana && super::chosen::auto_pay(cx, f, ab, l, w)? {
        return Ok(Paid::On(Flow::Continue));
    }
    Ok(Paid::On(Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    })))
}

/// Proposes one event through `act` (D4) and says whether it pays. It does when a replacement
/// effect changed it, to nothing too (CR 118.11), and not when an effect that says "can't" stopped
/// it (`class::CANT`, CR 614.17c) or no row was emitted; a batch waiting in a `Replace` frame
/// reports `true`, since that frame decides its rows when it resolves.
///
/// A move that is impossible (a token that has left the battlefield, CR 111.8) sets the same mark,
/// `SKIPPED`, as one that was replaced by nothing. No cost moves such an object: what pays is
/// looked up where it lies.
fn emit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: &Event,
) -> Result<bool, StepError> {
    let acted = super::super::step::act_cost(cx, *ev)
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
            if result & crate::replace::result::SKIPPED == 0 {
                emitted > 0
            } else {
                dropped_pays(cx, ev)?
            }
        }
        act::Acted::Suspended { .. } => true,
    })
}

/// Whether the dropped event `ev` of a cost pays it: replaced by nothing it does (CR 118.11),
/// stopped by an effect that says "can't" it does not (CR 614.17c).
fn dropped_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ev: &Event,
) -> Result<bool, StepError> {
    // Engine point (CR 118.11): wrong, a payment replaced by nothing is no payment.
    Ok(!gx_state::mutant::on("payment-replaced-by-nothing-unpaid") && !tap::forbidden(cx, ev)?)
}

/// Proposes the first `n` staged events of a cost as one batch: the leg is paid, but for a batch
/// of which nothing happened because an effect says "can't" ([`dropped_pays`] of each).
fn propose_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    n: usize,
) -> Result<Paid, StepError> {
    if step::propose(cx, f.at, n)? == Proposed::Done(0) {
        for i in 0..n {
            let Some(&ev) = cx.env.staged.get(i) else {
                break;
            };
            if !dropped_pays(cx, &ev)? {
                return Ok(Paid::Fail);
            }
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// The leg the frame's `part` names, if it is a chosen one.
fn chosen_leg<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'a>,
) -> Option<(Leg, u8)> {
    let part = cx.read(f.at as usize + PART, 1) as u8;
    let l = *ab.costs.get(usize::from(part & 15))?;
    (chosen(l.kind) || tap::taps(l.kind) || evidence::is(l.kind)).then_some((l, part))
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
    if l.kind == spell_legs::COLLECT_EVIDENCE {
        evidence::list(cx, f, &l, seat, sink);
        return Ok(());
    }
    if l.kind == spell_legs::FORAGE {
        kw::list(cx, f, &l, seat, sink);
        return Ok(());
    }
    let dead = dead_picks(cx, f, ab)?;
    each(cx, &l, seat, |si| {
        dead.is_some_and(|d| super::SkipSlots::skipped(&d, si))
            || sink.push(code(class::CHOOSE, u32::from(si) + SLOT_BASE))
    });
    // CR 608.2d, 701.4a: "you may behold" is one pick list, `DONE` declines.
    if declinable(cx, f, &l) {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// The candidates the cost decision of `f` does not list, since no payment is left after
/// them ([`super::tap_cost::pick`], [`super::sacrifice::judged::dead`]; CR 601.2g, 118.3).
pub(super) fn dead_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<Option<[u32; super::SLOT_WORDS]>, StepError> {
    match chosen_leg(cx, f, ab) {
        Some((l, part)) if l.kind == leg::TAP_UNTAPPED => {
            let done = picked(cx, f, &l, part);
            let dead = super::tap_cost::pick::dead(cx, f, ab, done)?;
            super::sacrifice::judged::dead(cx, f, (ab, &l), dead)
        }
        Some((l, _)) => super::sacrifice::judged::dead(cx, f, (ab, &l), None),
        None => Ok(None),
    }
}

/// Whether leg `l`'s decision may be declined (`flag::DECLINE`, `exec::pay`).
pub(super) fn declinable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
) -> bool {
    l.kind == spell_legs::BEHOLD
        && cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::DECLINE != 0
}

/// Whether `action` is the `DONE` that declines the beheld object.
pub(super) fn declined<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    action: u32,
) -> bool {
    class_of(action) == class::DONE
        && f.pc == super::stage::COSTS
        && chosen_leg(cx, f, ab).is_some_and(|(l, _)| declinable(cx, f, &l))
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
    // CR 701.59a: `DONE` ends a collect-evidence leg once its total reaches
    // `n`; no other leg of this stage takes it (a crew leg's is its list's).
    if class_of(action) == class::DONE {
        return if evidence::is(l.kind) {
            evidence::stop(cx, f, &l, part)
        } else {
            Err(StepError::OutOfRange)
        };
    }
    let a = arg_of(action);
    if class_of(action) != class::CHOOSE || a < SLOT_BASE {
        return Err(StepError::OutOfRange);
    }
    let si = (a - SLOT_BASE) as usize;
    let seat = who(cx, f, ab);
    cx.pull(ViewId::Chars)?;
    if evidence::is(l.kind) {
        return evidence::pick(cx, f, (si, seat), &l);
    }
    if !fits(cx, &l, seat, si) {
        return Err(StepError::OutOfRange);
    }
    kw::check(cx, &l, part, si)?;
    // CR 400.7j: the number a paid card or tapped creature hands the effect.
    power_x::record_paid(cx, f, ab, &l, si)?;
    if tap::taps(l.kind) {
        return tap::pick(cx, f, si, &l, part);
    }
    let inc = cx.g.regions().slots.get(si).map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    let before = picked(cx, f, &l, part);
    if l.kind == spell_legs::FORAGE {
        return kw::forage(cx, f, o, (&l, part, before));
    }
    count_pick(cx, f, &l, part)?;
    if kw::pays(l.kind) {
        return kw::pay(cx, f, o, &l);
    }
    if l.kind == leg::DISCARD {
        let mut to = pack_dest(zone::graveyard(usize::from(seat.0)), Pos::Top);
        // Engine point (CR 701.9a): wrong, a card discarded as a cost is exiled.
        if gx_state::mutant::on("discard-cost-exiles-the-card") {
            to = pack_dest(zone::exile(cx.g.regions().n), Pos::Top);
        }
        // CR 702.29c: a discard paid as a cycling cost is marked.
        let cycled = ab.zone & super::hand::CYCLING != 0;
        let ev = Event::zone_move(0, o.to_u32(), to, Cause::Discard);
        return emit(cx, f, &if cycled { ev.with_flags(CYCLED) } else { ev }).map(|_| ());
    }
    // CR 701.4a: the beheld object stays where it is; a card in hand is
    // revealed to every player.
    if l.kind == spell_legs::BEHOLD {
        return yard::behold(cx, f, o);
    }
    // CR 118.3, 602.2b, 400.3, 406.2: chosen move legs (battlefield, graveyard, hand).
    if moved::pay_chosen(cx, f, o, l.kind)? {
        return power_x::record_became(cx, f, ab, &l, si);
    }
    // CR 400.7j: the power the leg records is the object's as it is
    // sacrificed, so it is read before the move.
    if power_x::records(l.kind).is_some() {
        power_x::record(cx, f, si, l.kind)?;
    }
    if !sacrifice(cx, f, o)? {
        cx.set(f.at as usize + PART, 1, u64::from(part))?;
        cx.set(f.at as usize + PICKS_AT, 2, u64::from(before))?;
        return Ok(());
    }
    power_x::record_became(cx, f, ab, &l, si)
}

/// Whether leg `l` counts its picks in the frame's word ([`PICKS_AT`]) and not
/// in `part`'s high nibble, which holds 15 at most (328-F4): a leg of more than
/// [`NIBBLE`] objects, as "sacrifice X" and "tap X" make with a large X
/// (CR 107.3a). A [`leg::TAP_POWER`] leg keeps its power total elsewhere.
fn counts_in_word(l: &Leg) -> bool {
    usize::from(l.n) > NIBBLE
        && !spell_legs::taps_power(l.kind)
        && l.kind != spell_legs::REMOVE_COUNTERS_FROM
        && (chosen(l.kind) || tap::taps(l.kind))
}

/// The picks leg `l` has made, given the frame's `part` byte.
fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    part: u8,
) -> u16 {
    if counts_in_word(l) {
        cx.read(f.at as usize + PICKS_AT, 2) as u16
    } else {
        u16::from(part >> 4)
    }
}

/// The picks of `l` at its first visit: a leg that counts in the word marks
/// the nibble (as [`tap::run_power`] does) and zeroes the word, since an
/// earlier leg may have left it set. Returns the `part` byte and the count.
fn begin_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    part: u8,
) -> Result<(u8, u16), StepError> {
    if counts_in_word(l) && part >> 4 == 0 {
        let part = part | 0x10;
        cx.set(f.at as usize + PART, 1, u64::from(part))?;
        cx.set(f.at as usize + PICKS_AT, 2, 0)?;
        return Ok((part, 0));
    }
    Ok((part, picked(cx, f, l, part)))
}

/// Records one more pick of `l`, in the nibble or the word ([`counts_in_word`]).
fn count_pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    part: u8,
) -> Result<(), StepError> {
    if counts_in_word(l) {
        let k = picked(cx, f, l, part)
            .checked_add(1)
            .ok_or(StepError::OutOfRange)?;
        return cx.set(f.at as usize + PICKS_AT, 2, u64::from(k));
    }
    // `payable` kept the count within the nibble, so this cannot carry into the leg.
    let moved = part.checked_add(16).ok_or(StepError::OutOfRange)?;
    cx.set(f.at as usize + PART, 1, u64::from(moved))
}

/// The activator and the source slot of the `Activate` frame `f`.
pub(super) fn payer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (u8, u16) {
    let at = f.at as usize;
    let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    (cx.read(at + SEAT, 1) as u8, src.slot)
}

/// The frame's activator, source slot, whether the source is sacrificed as "this"
/// (no candidate for another leg), and the source an enclosing activation keeps.
pub(super) fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Who {
    let at = f.at as usize;
    let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    // CR 400.7: a payment a resolving ability makes may outlive its source.
    let slot = if cx.read(at + super::FLAGS, 1) as u8 & super::flag::COST_ONLY != 0 {
        super::cost_only::place(cx, src)
    } else {
        src.slot
    };
    (
        cx.read(at + SEAT, 1) as u8,
        slot,
        removes_self(ab),
        outer::reserved(cx, f, ab),
        None,
    )
}
