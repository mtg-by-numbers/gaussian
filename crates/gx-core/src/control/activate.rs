//! `gx-core::control::activate`: Activate (CR 602, 605).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Activate` frame uses the `Cast` frame's layout (05-cast-frame.toml):
//! `obj` is the source, `ability` the ability's index on its face, `flags`
//! bit [`flag::NO_STACK`] marks a mana ability. Whether an ability is a mana
//! ability is the compile-time bit of its program row
//! (`gx_prog::spell::Ability::mana`, set from `mana_bit`: no target, could
//! add mana, not loyalty, and no card moved to or from a library by its
//! cost or effect, CR 605.1a). Only those abilities:
//!
//! - are listed while a cost is being paid (the `Cast` frame's stage 6,
//!   CR 601.2g, 605.3a) as well as with priority (class `MANA`);
//! - skip the stack: the frame pays the cost and then runs the effect
//!   itself (CR 605.3b), with no undo mark of its own (inside a cast, the
//!   cast's mark covers it, CR 734.1);
//! - activated with priority, reset the pass counter (D17, CR 117.4), and
//!   the holder keeps priority.
//!
//! Every other ability is listed only with priority (class `ACTIVATE`,
//! CR 602.2) and uses the stack:
//!
//! | pc | stage | CR |
//! |---|---|---|
//! | 0 | propose: undo mark, `PushAbility` | 602.2a |
//! | 10 | announce: X ([`xcost`]), then each hybrid or Phyrexian symbol's payment ([`flex`]) | 602.2b, 601.2b |
//! | 2 | targets, one decision each | 602.2b, 601.2c |
//! | 13 | shares of a divided amount, one decision per chosen target ([`divide`]) | 602.2b, 601.2d |
//! | 5 | total: the cost into the cost plan | 602.2b, 601.2f |
//! | 9 | mana window, only when the pool does not pay the total ([`super::pay`]) | 602.2b, 601.2g, 605.3a |
//! | 7 | pay: mana from the pool, then `{T}` (else rollback) | 602.2b, 601.2h |
//! | 6 | costs, after pay: sacrifice, discard, life, a decision per chosen object | 602.2b, 601.2h |
//! | 8 | activated: close the mark, priority to the activator | 602.2b, 601.2i, 117.3c |
//!
//! A mana ability starts at stage 5 and runs its effect at stage 8 through
//! `exec`; a suspension keeps pc in `cursor` and batch count in `part` (W4-7).
//! Targeted abilities choose at stage 2 ([`targets`]); sorcery-only ones
//! (equip, 702.6a; Class level bars, 717.2a) list only at sorcery speed
//! (602.5d). Listed abilities are those pool or potential pays ([`afford`]).

use core::mem::offset_of;

use gx_prog::spell::{Ability, leg};
use gx_state::event::emit::open_mark_logged;
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};

use super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, player_rules};
use crate::legal::Sink;
use gx_view::act_sets;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, ViewId};

mod afford;
mod bar;
mod class;
mod consts;
pub(crate) mod cost_only;
pub(super) mod costs;
mod divide;
pub(crate) use costs::could as could_board;
mod filter;
pub(super) mod flex;
pub(super) mod hand;
mod identity;
mod listing;
mod mana_trigger;
mod modes;
mod others;
pub(super) mod pay;
pub(super) mod plain;
mod potential;
pub(super) mod question;
pub(in crate::control) mod question_listed;
mod room;
pub(in crate::control) use costs::forbidden;
pub(in crate::control) use room::left_out;
pub mod rows;
mod sacrifice;
mod source_cost;
mod stages;
mod tap_cost;
pub(in crate::control) mod targets;
pub(crate) mod unit_pick;
mod walk;
pub(in crate::control) mod xcost;

pub(in crate::control) use afford::Afford;
pub(crate) use bar::try_frame_bar;
pub use bar::{Bar, barred, frame_bar};
pub(in crate::control) use bar::{owed, pays_tapped};
pub use consts::{flag, stage};
pub(crate) use costs::activated_this_turn;
pub(in crate::control) use costs::counters::kinds as counter_kinds;
pub use costs::{OBJECT_MARKS, Progress, clear_turn_marks, progress};
pub(super) use costs::{power, several};
pub(crate) use hand::any as hand_or_yard;
pub use listing::{any_mana, any_mana_bar, list, list_paying, list_paying_bar};
pub(in crate::control) use listing::{each_mana, pays_by, try_list_with};
pub(crate) use listing::{try_any_mana_bar, try_list_paying_bar};
pub(in crate::control) use mana_trigger::unseen as trigger_unseen;
pub(crate) use mana_trigger::{
    ManaSource, hears, mana_source, mana_sources, paying_mana_ability, tapped_source,
    top_activate_flags,
};
pub(in crate::control) use pay::{own_way, pay_with, refused};
pub(in crate::control) use plain::Memo as PlainMemo;
pub use potential::Left;
pub(in crate::control) use potential::manatrig::{
    given_up as hearer_given_up, in_play as heard_for_mana,
};
pub use potential::plain_ability_word;
pub use potential::proved::{coupled_ready, each_unit, object_reps, proved_yield};
pub(crate) use potential::surely::{Helps, surely};
pub(in crate::control) use potential::{HandFor, held};
pub(crate) use potential::{
    Met, SkipSlots, SlotMana, buckets, buries, claimed_pools, counted_yield, digs, drop_takers,
    falls, fold_end, keeps_unit, life_cost, never_falls, one_unit, pays_again, pays_for_taps,
    plain_covers, potential_cells_only, slot_mana, tap_exclusive, to_come, try_potential,
    try_potential_into, try_potential_into_bar, try_potential_into_without,
    try_potential_into_without_life, try_potential_met, unmerge_unit, yield_of,
    zone_moves_replaced,
};
pub use potential::{
    potential, potential_except, potential_into, potential_into_bar, potential_into_except,
    potential_into_without,
};
pub(crate) use sacrifice::judged::{next as judged_next, pays as judged_pays};
pub use sacrifice::list_paying_for;
pub(crate) use sacrifice::losing::{Eats, Listed, all as all_eats, one as one_eats};
pub(in crate::control) use sacrifice::losing::{same_printed, under_way};
pub(crate) use sacrifice::{try_list_paying_for_tap_pay, try_lists};
pub(crate) use tap_cost::{TapCost, needs as needs_source};
pub(in crate::control) use targets::stack_obj;
pub use unit_pick::{Said, told};
pub(in crate::control) use walk::any_mana_ability;
pub(in crate::control) use walk::cost_mana;
pub(crate) use walk::{controlled, each, every_mana_mask, mana_mask, try_controlled};
use walk::{walk, walk_lazy};
pub(crate) use xcost::of_cost_paid as x_of_cost_paid;
pub(crate) use xcost::of_turn_up as x_of_turn_up;
pub(in crate::control) use xcost::said as x_said;

const H: usize = FrameHeader::SIZE;
pub(in crate::control) const OBJ: usize = offset_of!(CastFrame, obj);
/// The `ability` field holds the ability's routine id after [`prepare`]
/// (B-F23): every stage reads the ability it began with by that id, never
/// by its source's face or copy values (CR 113.7a, 602.2).
pub(in crate::control) const ABILITY: usize = offset_of!(CastFrame, ability);
pub(in crate::control) const FLAGS: usize = offset_of!(CastFrame, flags);
const SEAT: usize = offset_of!(CastFrame, seat);
const CURSOR: usize = offset_of!(CastFrame, cursor);
/// What a mana ability keeps while its routine stops for an option
/// ([`asks`]); a mana ability has no modes and no stack object to hold it.
/// Byte 0: the answer. Byte 1: the register it goes into plus one, 0 when
/// none was asked. Byte 2: the mana types the earlier stages added to the
/// pool, for the "tapped for mana" triggers at the end (CR 106.12a).
const ANSWER: usize = offset_of!(CastFrame, modes);
const ASKED: usize = ANSWER + 1;
const HEARD: usize = ANSWER + 2;
/// Byte 3 of the same word, in the [`stage::FOR_MANA`] stage: how many of the
/// "tapped for mana" rows that heard the tap have run (CR 106.12a, 605.4a).
/// Until the effect has run, what the source answered to `Program::mana_sources` when it was last looked
/// at (`mana::spent::answers`, CR 106.3, 113.7a): one byte for the two, never at once.
const ROW: usize = ANSWER + 3;
const PART: usize = offset_of!(CastFrame, part);
const MARK: usize = offset_of!(CastFrame, mark);
const PLAN: usize = offset_of!(CastFrame, plan);
/// The cost plan's `x` (05-cost-plan.toml): a mana ability's recorded X
/// rides here, since it has no stack object to write (CR 605.3b, 400.7j).
const X_AT: usize = super::cast::X_AT;

/// Activated abilities read per face (indices 0 to 7).
pub const MAX_ABILITIES: u8 = act_sets::MAX_ABILITIES;

/// Ops a mana ability's routine may hold: its suspended pc is one byte.
pub const MAX_MANA_OPS: usize = 255;

/// Whether the activator of `ab` announces an X (CR 107.3a, 107.3k, 602.2b):
/// a `{X}` in its cost, a `-X` loyalty cost, X permanents tapped or sacrificed,
/// or a cost leg whose filter reads X.
#[must_use]
pub fn announces_x(ab: &Ability<'_>) -> bool {
    xcost::announces(ab)
}

/// Whether the activation frame `f` still has to ask its activator for X (CR 107.3a,
/// 602.2b): true at its announce stage before any hybrid symbol is asked.
pub fn asks_x<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: super::FrameRef,
) -> bool {
    frame_ability(cx, f).is_some_and(|ab| xcost::pending(cx, f, &ab))
}

/// The colours, as mana type numbers 1 to 6 (CR 106.1), that the mana unit ask of
/// the activation frame `f` offers in its option order; `None` at any other carry.
pub fn unit_colours<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: super::FrameRef,
) -> Option<([u8; 6], usize)> {
    let (_, words, n) = unit_pick::words(cx, f)?;
    let mut out = [0u8; 6];
    for (to, &w) in out.iter_mut().zip(words.iter()) {
        *to = gx_state::event::mana::ty(gx_state::event::mana::key_of(w));
    }
    Some((out, n))
}

/// The number X a text-defined activation cost comes to for `ab` of the object
/// in `slot`, activated by `seat` (CR 107.3c, 602.2b), when `ab` has such a
/// cost; `None` when no cost leg counts one.
pub fn text_x<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<u32>, StepError> {
    costs::reduce::text_x(cx, seat, slot, ab)
}

/// The action operand of ability `i` of the permanent in `slot`: the slot
/// in bits 8 to 23, the index in bits 0 to 7, so slot order then index
/// order is ascending (canonical order).
pub const fn operand(slot: u16, i: u8) -> u32 {
    (slot as u32) << 8 | i as u32
}

/// The (slot, index) of an action operand.
pub const fn split(arg: u32) -> (u16, u8) {
    ((arg >> 8) as u16, arg as u8)
}

/// Ability `i` of the permanent in `slot` (`act_sets::ability_at`): the face's, or past
/// them a granted one (CR 708.2a, 707.2, 712.6d, 113.10a), with what other objects change in its cost for the
/// controller of its source ([`costs::reduce::price`]); for one that any player may activate the asker says who.
/// The caller has pulled `chars`.
pub(crate) fn ability_of<'p, G: GameStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
    i: u8,
) -> Option<Ability<'p>> {
    let face = plain::face_of(g, d, prog, slot);
    let ab = act_sets::ability_at(prog, &d.view(), face, slot.into(), i)?;
    if ab.priced() == 0 {
        return Some(ab);
    }
    Some(for_controller(g, d, prog, slot, ab))
}

/// `ab` of the object in `slot` with what other objects change in its cost for the controller of its source
/// ([`costs::reduce::price`]); as it is where any player may activate it.
#[cold]
#[inline(never)]
fn for_controller<'p, G: GameStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
    ab: Ability<'p>,
) -> Ability<'p> {
    let v = d.view();
    let r = g.regions_ref();
    let seat = r.slots.get(usize::from(slot)).and_then(|s| {
        if s.zone == zone::battlefield(r.n) {
            chars::controller_at(&v, slot.into())
        } else {
            Some(s.owner())
        }
    });
    match seat {
        Some(seat) if !ab.any_player => costs::reduce::price(g, &v, prog, (seat, slot), ab),
        _ => ab,
    }
}

/// Words in a slot bitset at the largest layout.
pub(crate) const SLOT_WORDS: usize = gx_state::store::n8::S.div_ceil(32);

/// Whether the permanent in `slot` may activate for `seat` (the test of
/// [`try_controlled`] for one slot). Propagates a `Chars` capacity stall (D5).
fn try_may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    // An ability worked from a hand or a graveyard (CR 702.29, 702.84a).
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    if r.slots
        .get(slot as usize)
        .is_some_and(|s| hand::zone_of(s.zone, bf) != 0)
    {
        return hand::try_may_activate(cx, seat, slot);
    }
    let v = cx.d.view();
    let r = cx.g.regions();
    Ok(r.slots
        .get(slot as usize)
        .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
        && chars::get(&v, slot as usize).is_some_and(|e| {
            e.controller() == seat
                // CR 701.35a: a detained permanent's abilities can't be activated.
                && !chars::cant_activate_of(&e)
                && (e.flags & ch_flag::LOST_ALL == 0
                    || e.granted != 0
                    || act_sets::basic_mana_mask(cx.env.derive.prog, &e, None) != 0)
        }))
}

/// The row that hides the card a hand ability showed (CR 702.49b), as the ability
/// `leaving` leaves the stack beside the rows `staged`: [`hand::conceal`].
pub(crate) fn hand_conceal<G: gx_state::event::EmitStore>(
    g: &mut G,
    leaving: ObjRef,
    staged: &[gx_state::event::Event],
) -> Option<gx_state::event::Event> {
    hand::conceal(g, leaving, staged)
}

/// The set bits of `set`, ascending.
pub(crate) fn bits(set: &[u32]) -> impl Iterator<Item = u16> + '_ {
    set.iter().enumerate().flat_map(|(k, &w)| {
        let mut m = w;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let b = m.trailing_zeros() as usize;
            m &= m - 1;
            Some((32 * k + b) as u16)
        })
    })
}

/// Whether `seat` may activate ability `i` of the permanent in `slot` now:
/// `seat` controls it on the battlefield, phased in and with its abilities
/// (CR 602.2, 702.26b, 613.1f), `{T}` finds it untapped (602.5a), the pool
/// pays its mana cost (602.2b), it has no target (not built), and while
/// `paying` only a mana ability (CR 605.3a).
pub fn activatable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
    paying: bool,
) -> bool {
    try_activatable(cx, seat, slot, i, paying).unwrap_or(false)
}

/// Fallible [`activatable`]: propagates view-pool capacity stalls (D5).
pub(crate) fn try_activatable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
    paying: bool,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    // `try_may_activate` pulls `chars` first, which `ability_of` reads.
    if !others::may_activate(cx, seat, (slot, i))? {
        return Ok(false);
    }
    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(false);
    };
    try_ready_in(
        cx,
        seat,
        slot,
        &ab,
        paying,
        &mut Afford::new(),
        i.saturating_add(1),
    )
}

/// Whether ability `ab` of the permanent in `slot`, which [`try_controlled`]
/// or [`try_may_activate`] admitted for `seat`, may be activated now (see
/// [`try_activatable`]).
#[inline]
pub(crate) fn try_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    paying: bool,
) -> Result<bool, StepError> {
    try_ready_in(cx, seat, slot, ab, paying, &mut Afford::new(), 0)
}

/// [`try_ready`] with the listing's [`Afford`], so one potential serves every
/// ability the pool alone does not pay (CR 602.2b, 601.2g, 605.3a), and the
/// ability's place `at` (its index plus one, 0 when the caller has none): an
/// ability an effect granted keeps its "only once" mark by grant (CR 602.5c).
#[inline]
fn try_ready_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
    at: u8,
) -> Result<bool, StepError> {
    if paying && (!ab.mana || costs::needs_priority(ab)) {
        return Ok(false);
    }
    if ab.priced() & gx_prog::spell::priced::OPEN != 0 {
        return ready_priced(cx, (seat, slot, at), ab, paying, af);
    }
    if !class::ready(cx, seat, slot, ab.effect.routine) {
        return Ok(false);
    }
    if !identity::identity_ok(cx.g, seat, ab.identity) {
        return Ok(false);
    }
    // CR 602.2b, 601.2g: a cost the listing's cached full potential cannot
    // pay is ruled out before its target search (see `afford::ruled_out_cached`).
    if afford::ruled_out_cached(cx, ab, af) {
        return Ok(false);
    }
    // Zone and `{T}` tests precede the target search: all only read (the search
    // pulls `chars`, fresh in a listing), so the order moves no answer or counter.
    let r = cx.g.regions();
    let Some(s) = r.slots.get(slot as usize) else {
        return Ok(false);
    };
    // A hand or graveyard ability is read from there, any other from the battlefield.
    if !hand::zone_ok(ab.zone, s.zone, zone::battlefield(r.n)) {
        return Ok(false);
    }
    // CR 118.6: a cost that is the source's mana cost, and it has none.
    if !source_cost::payable(cx, slot, ab) {
        return Ok(false);
    }
    if ab.tap && !pay::can_tap(cx, slot) {
        return Ok(false);
    }
    // CR 602.5d, 702.6a: timing; 601.2c/602.2b: a candidate per target.
    if (!ab.costs.is_empty()
        || ab.effect.timing != gx_prog::spell::Timing::Instant
        || !ab.effect.targets.is_empty())
        && afford::ruled_out_first(cx, seat, ab, af)
    {
        return Ok(false);
    }
    if (ab.effect.timing != gx_prog::spell::Timing::Instant || !ab.effect.targets.is_empty())
        && !{
            cx.env.asker = costs::asker(cx, slot, ab);
            let ready = targets::ready(cx, seat, slot, ab);
            cx.env.asker = 0;
            ready
        }
    {
        return Ok(false);
    }
    // Engine point (CR 117.1b): an activated ability that is not a mana
    // ability is activated only at sorcery speed.
    if gx_state::mutant::on("activated-as-sorcery-only")
        && !ab.mana
        && !targets::sorcery_now(cx.g, seat)
    {
        return Ok(false);
    }
    // CR 101.2, 602.5: a rule against activating it. None of them is about a mana ability.
    let prog = cx.env.derive.prog;
    if !ab.mana
        && player_rules::may_ban(prog)
        && player_rules::unusable(prog, cx.g, &cx.d.view(), (seat, usize::from(slot)), ab)
    {
        return Ok(false);
    }
    // CR 613.1f: an effect that lasts took this very ability from the object.
    if super::special::end_effect::any(prog, cx.g)
        && super::special::end_effect::lost(cx.g, slot, ab.effect.routine)
    {
        return Ok(false);
    }
    pays_all(cx, (seat, slot, at), ab, paying, af)
}

/// [`try_ready_in`] of an ability whose cost other objects may change: that is counted first, and leaves nothing
/// open ([`costs::reduce::known`]).
#[cold]
#[inline(never)]
fn ready_priced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> Result<bool, StepError> {
    let known = costs::reduce::known(cx, (seat, slot), ab)?;
    let ab = known.as_ref().unwrap_or(ab);
    try_ready_in(cx, seat, slot, ab, paying, af, at)
}

/// Whether every part of the cost of `ab` can be paid, its mana last (CR 602.2b, 118.3): the end of
/// [`try_ready_in`].
#[inline]
fn pays_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> Result<bool, StepError> {
    // CR 113.10, 201.5a: a part that takes the object that gave the ability asks which one that is, for each
    // ability anew: one may be asked about while another one's payment is tried.
    if !ab.costs.is_empty() && gx_prog::spell::takes_giver(ab.costs) {
        return costs::with_giver(cx, slot, ab, |cx| {
            Ok(cx.cost_giver != 0 && pays_parts(cx, (seat, slot, at), ab, paying, af)?)
        });
    }
    pays_parts(cx, (seat, slot, at), ab, paying, af)
}

/// [`pays_all`], with the object that gave the ability known where a part takes it.
#[inline]
fn pays_parts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> Result<bool, StepError> {
    // CR 107.3a, 602.2b: "X can't be 0", so its cost with that X is the least there is to pay.
    let from = if ab.costs.is_empty() {
        0
    } else {
        xcost::least(ab)
    };
    if from > 0 && !xcost::pays_least(cx, (seat, slot, at), ab, from, af)? {
        return Ok(false);
    }
    // CR 602.2b, 118.3: every other cost part can be paid.
    let paid = match ab.costs {
        [] => true,
        // A crew cost alone (CR 702.122a): one walk serves the whole listing.
        [l] if l.kind == leg::TAP_POWER => costs::crew_payable(cx, (seat, slot), l, &mut af.crew),
        _ => costs::payable(cx, seat, slot, ab),
    };
    if !paid {
        // CR 601.2g: what is wanting may be there once the mana is made.
        return Ok(costs::comes(ab)
            && costs::payable_later(cx, (seat, slot, at), ab)?
            && super::question::offered::activation(cx, seat, (slot, at - 1)) == Some(true));
    }
    if !mana_pays(cx, (seat, slot, at), ab, paying, af)? {
        return Ok(false);
    }
    if paying || !stages::ends_a_freedom(cx, ab) {
        return Ok(true);
    }
    // CR 702.177b: it is begun before its mana is made, so what makes the mana is asked as it is then.
    super::real::within(cx, |cx| {
        let b = cx.batch()?;
        stages::exhaust_tally(cx, (b, seat), ab)?;
        mana_pays(cx, (seat, slot, at), ab, paying, &mut Afford::new())
    })
}

/// Whether the mana cost of `ab` can be paid (CR 602.2b, 601.2g).
#[inline]
fn mana_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> Result<bool, StepError> {
    // CR 602.2b, 118.13: some payment of its hybrid and Phyrexian symbols.
    if flex::any(ab) {
        return Ok(if flex::pays(cx, seat, slot, (ab, false), af)? {
            !afford::counted_twice(cx, (seat, slot, at), ab, af)
        } else {
            at != 0 && afford::judged(cx, (seat, slot, at - 1), ab, af)
        });
    }
    if ab.cost == [0; 8] && !ab.mana && costs::reduce::moves(ab) {
        let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
        return afford::pays_with_admit(cx, seat, slot, ab, af, admit);
    }
    afford::pays_in(cx, (seat, slot, at), ab, paying, af)
}

/// The ability an `Activate` frame began with, by the routine id
/// [`prepare`] stored: one program read, whatever became of its source.
pub(super) fn frame_ability<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    let routine = cx.read(f.at as usize + ABILITY, 2) as u16;
    // A frame that pays a cost an instruction makes (CR 118.1): the pay family's.
    if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::COST_ONLY != 0 {
        return xcost::cost_only(cx, f);
    }
    if let Some(ab) = act_sets::basic_ability_by_routine(routine) {
        return Some(ab);
    }
    let prog = cx.env.derive.prog;
    let ab = prog.ability_by_routine(routine)?;
    let ab = source_cost::in_frame(cx, f, ab);
    if ab.priced() == 0 || cx.pull(ViewId::Chars).is_err() {
        return Some(ab);
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let src = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    Some(costs::reduce::price(
        cx.g,
        &cx.d.view(),
        prog,
        (seat, src.slot),
        ab,
    ))
}

/// An `Activate` frame's decision list: a target (stage 2) or an object
/// for a cost part (stage 6). A view-pool capacity stall is returned, so
/// `step` counts it (D5).
#[inline(never)]
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: super::DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if f.pc == stage::MANA && kind == super::DecisionKind::Choose {
        return super::pay::window(cx, f, sink);
    }
    if f.pc == stage::PAY {
        return super::spend::list(cx, f, sink);
    }
    if f.pc == stage::MODE {
        if kind == super::DecisionKind::Choose
            && let Some(ab) = frame_ability(cx, f)
        {
            return modes::enumerate(cx, f, &ab, sink);
        }
    } else if f.pc == stage::ANNOUNCE {
        if kind == super::DecisionKind::Choose
            && let Some(ab) = frame_ability(cx, f)
        {
            if xcost::pending(cx, f, &ab) {
                return xcost::list(cx, f, &ab, sink);
            }
            let seat = cx.read(f.at as usize + SEAT, 1) as u8;
            return flex::list(cx, f, seat, &ab, sink);
        }
    } else if f.pc == stage::DIVIDE {
        if let Some(ab) = frame_ability(cx, f) {
            return divide::enumerate(cx, f, kind, &ab, sink);
        }
    } else if f.pc != stage::COSTS && f.pc != stage::MANA {
        targets::enumerate(cx, f, kind, sink)?;
    } else if f.pc == stage::COSTS
        && kind == super::DecisionKind::Choose
        && let Some(ab) = frame_ability(cx, f)
    {
        xcost::at_costs(cx, f, &ab, move |cx, ab| costs::enumerate(cx, f, ab, sink))?;
    }
    Ok(())
}

/// Answers an `Activate` frame's decision (see [`enumerate`]).
#[inline(never)]
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == stage::MANA {
        return super::pay::answer(cx, f, action);
    }
    if f.pc == stage::PAY {
        let ab = frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
        let way = super::spend::answered(cx, f, action)?;
        let seat = cx.read(f.at as usize + SEAT, 1) as u8;
        let src = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
        if !pay::pay(cx, f, seat, src, &ab, Some(way))? {
            return Err(StepError::OutOfRange);
        }
        return cx.set_pc(f.at, pay::after_pay(&ab));
    }
    if f.pc == stage::MODE {
        let ab = frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
        return modes::resume(cx, f, &ab, action);
    }
    if f.pc == stage::DIVIDE {
        let ab = frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
        return divide::resume(cx, f, &ab, action);
    }
    if f.pc != stage::COSTS && f.pc != stage::ANNOUNCE {
        return targets::resume(cx, f, action);
    }
    let ab = frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
    if f.pc == stage::ANNOUNCE {
        if xcost::pending(cx, f, &ab) {
            return xcost::answer(cx, f, &ab, action);
        }
        let seat = cx.read(f.at as usize + SEAT, 1) as u8;
        return flex::answer(cx, f, seat, &ab, action);
    }
    // CR 608.2d, 701.4a: `DONE` declines a "you may behold": the payment rolls
    // back and its register reads 0 (`exec::pay`).
    if costs::declined(cx, f, &ab, action) {
        let no_stack = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::NO_STACK != 0;
        return abandon(cx, f, no_stack).map(|_| ());
    }
    xcost::at_costs(cx, f, &ab, move |cx, ab| {
        // An object the decision does not list is refused.
        let slot = crate::legal::arg_of(action).checked_sub(costs::SLOT_BASE);
        let dead = costs::dead_picks(cx, f, ab)?;
        if dead.is_some_and(|d| slot.is_some_and(|s| SkipSlots::skipped(&d, s as u16))) {
            return Err(StepError::OutOfRange);
        }
        costs::resume(cx, f, ab, action)
    })
}

/// Starts activating ability `i` of the permanent in `slot` for `seat`
/// (CR 602.2, 605.3): a mana ability's frame starts at the total with no
/// mark; any other opens the undo mark first, then pushes at stage 0. The
/// ability must be one [`list`] offers ([`prepare`], then [`open`]).
pub fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
) -> Result<(), StepError> {
    let r = prepare(cx, seat, slot, i)?;
    open(cx, r)
}

/// [`begin`] of a mana ability that a payment window lists: what pays for it may be made after it is
/// announced (CR 602.2b, 605.3a).
pub(super) fn begin_listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
) -> Result<(), StepError> {
    let r = prepare_as(cx, seat, (slot, i), false)?;
    if !r.mana {
        return Err(StepError::OutOfRange);
    }
    open(cx, r)
}

/// [`begin`] of a mana ability for a real step of a trial ([`super::real`]): with no undo mark of its
/// own, since the trial's savepoint takes everything back. Without `funded` nobody asks whether its
/// mana cost can be paid: the caller knows with which steps.
pub(super) fn begin_bare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
    funded: bool,
) -> Result<(), StepError> {
    let mut r = prepare_as(cx, seat, (slot, i), funded)?;
    if !r.mana {
        return Err(StepError::OutOfRange);
    }
    r.parts = false;
    r.planned = true;
    open(cx, r)
}

/// Whether frame `f` is a mana ability that is a step of a plan ([`flag::PLANNED`]).
pub(super) fn planned<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    f.kind == FrameKind::Activate && cx.read(f.at as usize + FLAGS, 1) as u8 & flag::PLANNED != 0
}

/// An activation [`prepare`] accepted: what [`open`] writes.
#[derive(Clone, Copy, Debug)]
pub struct Ready {
    body: [u8; CastFrame::SIZE - H],
    mana: bool,
    /// A mana ability with cost parts ([`flag::MARKED`]).
    parts: bool,
    /// A step of a plan ([`flag::PLANNED`]).
    planned: bool,
    /// The stage a mana ability starts at: that of its X, if it has one (CR 107.3a, 602.2b).
    first: u16,
    /// A mana ability whose source carries the Snow supertype (CR 205.4g).
    source_snow: bool,
    /// What a mana ability's source answers to `Program::mana_sources` ([`ROW`]).
    source_from: u8,
}

/// [`begin`]'s checks, writing nothing: every refusal of [`begin`] that is
/// not a capacity one happens here.
pub fn prepare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
) -> Result<Ready, StepError> {
    prepare_as(cx, seat, (slot, i), true)
}

/// [`prepare`]; with `funded` false whether its cost can be paid is not asked.
fn prepare_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
    funded: bool,
) -> Result<Ready, StepError> {
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    if !others::may_activate(cx, seat, (slot, i))? {
        return Err(StepError::OutOfRange);
    }
    let ab = ability_of(cx.g, &*cx.d, prog, slot, i).ok_or(StepError::OutOfRange)?;
    let at = i.saturating_add(1);
    let bare = Ability {
        cost: [0; 8],
        costs: &[],
        ..ab
    };
    let asked = if funded { &ab } else { &bare };
    if !try_ready_in(cx, seat, slot, asked, false, &mut Afford::new(), at)? {
        return Err(StepError::OutOfRange);
    }
    let grant = costs::grant_key(cx, slot, &ab);
    costs::told(cx, (slot, at), &ab, grant)?;
    let inc =
        cx.g.regions()
            .slots
            .get(slot as usize)
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    let mut body = [0u8; CastFrame::SIZE - H];
    let src = ObjRef {
        slot,
        incarnation: inc,
    };
    put(&mut body, OBJ - H, &src.to_u32().to_le_bytes());
    put(&mut body, ABILITY - H, &ab.effect.routine.to_le_bytes());
    put(&mut body, SEAT - H, &[seat]);
    put(&mut body, costs::GRANT_KEY - H, &grant.to_le_bytes());
    let source_snow = ab.mana && crate::mana::slot_is_snow(&*cx.d, slot);
    Ok(Ready {
        body,
        mana: ab.mana,
        parts: !ab.costs.is_empty() || afford::fed::begins(cx, (seat, slot), &ab)?,
        source_snow,
        source_from: source_answers(cx, ab.mana, slot),
        first: if ab.mana
            && xcost::announces(&ab)
            && !gx_state::mutant::on("mana-ability-x-not-announced")
        {
            stage::ANNOUNCE
        } else {
            stage::TOTAL
        },
        planned: false,
    })
}

/// What the source in `slot` of a mana ability answers to `Program::mana_sources`; `cx` has pulled `chars`.
fn source_answers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    mana: bool,
    slot: u16,
) -> u8 {
    if !mana {
        return 0;
    }
    crate::mana::spent::answers_of(cx.env.derive.prog, &*cx.d, slot)
}

/// Notes in the frame at `at` what the source of its mana ability, in `slot`, is as the costs begin or go on (CR
/// 107.4h, 106.3, 113.7a): the last look before a cost takes it away counts. `cx` has pulled `chars`.
fn note_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    slot: u16,
) -> Result<(), StepError> {
    let fl = cx.read(at + FLAGS, 1) as u8;
    let snow = if crate::mana::slot_is_snow(&*cx.d, slot) {
        flag::SOURCE_SNOW
    } else {
        0
    };
    if fl & flag::SOURCE_SNOW != snow {
        cx.set(at + FLAGS, 1, u64::from((fl & !flag::SOURCE_SNOW) | snow))?;
    }
    let from = source_answers(cx, true, slot);
    if cx.read(at + ROW, 1) as u8 != from {
        cx.set(at + ROW, 1, u64::from(from))?;
    }
    Ok(())
}

/// [`begin`]'s writes: the frame (a mana ability's with no mark, or with one that
/// it takes later, [`room::late`]), else the undo mark, then the frame. Its only
/// refusals are capacity ones.
pub fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    r: Ready,
) -> Result<(), StepError> {
    let mut body = r.body;
    let snow = if r.source_snow { flag::SOURCE_SNOW } else { 0 };
    put(&mut body, ROW - H, &[r.source_from]);
    if r.mana && (!r.parts || room::late(cx)) {
        let planned = if r.planned { flag::PLANNED } else { 0 };
        put(&mut body, FLAGS - H, &[flag::NO_STACK | snow | planned]);
        cx.push(FrameKind::Activate, r.first, &body)?;
        return Ok(());
    }
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    put(&mut body, MARK - H, &h.0.to_le_bytes());
    let (fl, pc) = if r.mana {
        (flag::NO_STACK | flag::MARKED | snow, r.first)
    } else {
        (0, stage::PROPOSE)
    };
    put(&mut body, FLAGS - H, &[fl]);
    // A refused push rolls the mark back, so no error path leaves it open
    // (D6, as `cast::begin`).
    if let Err(e) = cx.push(FrameKind::Activate, pc, &body) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    Ok(())
}

fn put(body: &mut [u8], at: usize, v: &[u8]) {
    if let Some(b) = body.get_mut(at..at + v.len()) {
        b.copy_from_slice(v);
    }
}

/// Gives the mana ability in the `Activate` frame at `at` the option `n` its
/// routine asked for (CR 605.3b, 608.2d): `stages::effect` runs on with it.
pub(crate) fn answered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u32,
) -> Result<(), StepError> {
    let n = u8::try_from(n).map_err(|_| StepError::Exec(0))?;
    cx.set(usize::from(at) + ANSWER, 1, u64::from(n))
}

/// Stops the mana ability in frame `f` before op `pc` while the option for
/// register `reg` is asked. No other register is kept.
pub(crate) fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (pc, reg): (u16, u8),
) -> Result<(), StepError> {
    let pc8 = u8::try_from(pc).map_err(|_| StepError::Exec(pc))?;
    let reg1 = reg.checked_add(1).ok_or(StepError::Exec(pc))?;
    cx.set(usize::from(f.at) + CURSOR, 1, u64::from(pc8))?;
    cx.set(usize::from(f.at) + PART, 1, 0)?;
    cx.set(usize::from(f.at) + ASKED, 1, u64::from(reg1))
}

/// Rolls an activation back to its mark (CR 602.2, 734.1); a mana
/// ability with no cost part just pops, since it fails before it writes
/// (`pay` tests `{T}` and the pool first, and the pool pays all or nothing).
fn abandon<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    no_stack: bool,
) -> Result<Flow, StepError> {
    if no_stack && !marked(cx, f) {
        cx.pop()?;
        return Ok(Flow::Continue);
    }
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    super::leave::back_to(cx, h)?;
    // A mark taken after the announcement ([`room::mark`]) leaves the frame.
    if no_stack && cx.top().is_some_and(|t| t.at == f.at) {
        cx.pop()?;
    }
    Ok(Flow::Continue)
}

/// Takes back the activation of the frame at `f` (CR 602.2, 734.1).
#[cold]
pub(super) fn take_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let no_stack = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::NO_STACK != 0;
    abandon(cx, f, no_stack).map(|_| ())
}

/// Whether an `Activate` frame pays under an undo mark: every stack
/// ability's, and a mana ability's with cost parts ([`flag::MARKED`]).
fn marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    flag::marked(cx.read(f.at as usize + FLAGS, 1) as u8)
}

/// The `Activate` frame's handler: runs the stage in its pc.
#[inline(never)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let no_stack = cx.read(at + FLAGS, 1) as u8 & flag::NO_STACK != 0;
    let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    // CR 113.7a: once activated, the ability exists apart from its source,
    // so only the proposal needs it (a sacrifice cost moves it, 602.2b).
    // CR 800.4a: a left seat's unmarked mana ability runs no further (#375).
    let gone = no_stack && (cx.live_mask() >> seat.min(7)) & 1 == 0 && !marked(cx, f);
    let Some(ab) = frame_ability(cx, f).filter(|_| !gone && (live || f.pc > stage::PROPOSE)) else {
        return abandon(cx, f, no_stack);
    };
    match f.pc {
        stage::PROPOSE => {
            let o = stages::propose(cx, seat, src, &ab)?;
            costs::named_giver(cx, (src, o), at, &ab)?;
            let n = ab.effect.targets.len().min(8);
            // The targets stage keeps the ability's own stack object in this
            // word, and so does a cost leg that records a number on it
            // (CR 400.7j). An ability with neither writes it never, as before.
            // CR 601.2b: the symbols are announced before the targets; an
            // announced frame moves on to `TARGETS`, which passes a frame
            // with none to `TOTAL`.
            let first = modes::first_stage(&ab);
            if n == 0 && !costs::records_x(&ab) && first != stage::MODE {
                targets::keep_for_triggers(cx, at, o)?;
                let next = if first == stage::ANNOUNCE {
                    first
                } else {
                    stage::TOTAL
                };
                return cx.set_pc(f.at, next).map(|()| Flow::Continue);
            }
            cx.set(at + targets::STACK_OBJ, 4, u64::from(o.to_u32()))?;
            cx.set(at + offset_of!(CastFrame, n_tgt), 1, n as u64)?;
            cx.set_pc(f.at, first).map(|()| Flow::Continue)
        }
        stage::ANNOUNCE if xcost::pending(cx, f, &ab) || flex::pending(cx, f, &ab).is_some() => {
            Ok(Flow::Decide(super::Ask {
                seat,
                answerer: seat,
                kind: super::DecisionKind::Choose,
            }))
        }
        // CR 602.2b: the mode, a decision of the activator.
        stage::MODE => Ok(Flow::Decide(super::Ask {
            seat,
            answerer: seat,
            kind: super::DecisionKind::Choose,
        })),
        stage::ANNOUNCE => cx.set_pc(f.at, stage::TARGETS).map(|()| Flow::Continue),
        stage::TARGETS if targets::pending(cx, f)? && targets::pass_empty(cx, f, &ab)? => {
            Ok(Flow::Continue)
        }
        stage::TARGETS if targets::pending(cx, f)? => targets::asked(cx, f, (seat, &ab)),
        stage::TARGETS => divide::after_targets(cx, f, &ab).map(|()| Flow::Continue),
        stage::DIVIDE => divide::step(cx, f, seat, &ab),
        stage::TOTAL => stages::total(cx, f, seat, src.slot, &ab),
        stage::MANA => super::pay::open(cx, f, seat),
        stage::COSTS => {
            // Every cost leg reads `chars` (`costs::each`): pull once here so
            // a capacity stall is a counted stall before a leg runs, never a
            // leg that sees no candidate and abandons the activation with
            // `env.stalls == 0` (D5).
            cx.pull(ViewId::Chars)?;
            if no_stack && live {
                note_source(cx, at, src.slot)?;
            }
            match xcost::at_costs(cx, f, &ab, move |cx, ab| costs::run(cx, f, src, ab))? {
                costs::Paid::Done => cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue),
                costs::Paid::On(flow) => Ok(flow),
                costs::Paid::Fail => abandon(cx, f, no_stack),
            }
        }
        stage::PAY => {
            let flow = pay::stage(cx, f, seat, src, &ab)?;
            flow.map_or_else(|| abandon(cx, f, no_stack), Ok)
        }
        stage::COMMIT if no_stack => stages::effect(cx, f, seat, src, &ab),
        stage::COMMIT => stages::commit(cx, f, seat),
        stage::FOR_MANA if no_stack => stages::rows(cx, f, seat, src),
        _ => Err(StepError::BadFrame(f.at)),
    }
}
