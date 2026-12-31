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

use gx_prog::part::{self, Does, Part, Takes, To, flag, from};
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::ViewId;

use super::super::combat::members;
use super::super::question::packed::window;
use super::super::question::{condition, steady};
use super::super::step::{self, Proposed};
use super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::act;
use crate::legal::{Sink, arg_of, class, class_of, code};

pub(in crate::control) mod among;
pub(crate) mod could;
pub(in crate::control) mod counters;
mod discard_hand;
pub(in crate::control) mod energy;
pub(in crate::control) mod event;
pub(in crate::control) mod evidence;
mod exert;
mod taphost;
pub(super) use energy::{held as energy, most as energy_most};
pub(super) use taphost::host;
mod grant;
pub(in crate::control) use counters::amount_kind;
pub(in crate::control) use counters::have;
pub(super) use counters::remove_reps;
pub(super) use grant::{KEY as GRANT_KEY, named_giver, with_giver};
mod identity_life;
mod kw;
pub(super) use kw::takes;
pub(in crate::control) mod life;

/// The life a `LIFE_IDENTITY` leg pays (CR 903.4), for the Phyrexian search.
pub(super) use identity_life::of as identity_amount;
mod lost;
mod loyalty;
pub(crate) use loyalty::tally::activated_this_turn;
pub(super) use loyalty::uses_this_turn;
mod moved;
pub(super) mod outer;
pub use outer::Outer;
pub(super) mod pick;
pub(in crate::control) mod power;
mod progress;
pub use progress::{Progress, progress};
mod power_x;
pub(in crate::control) mod random;
pub(super) mod reduce;
mod requires;
mod sacrifice_all;
pub(in crate::control) mod several;
pub(super) mod tap;
mod together;
mod untap;
mod yard;
pub(in crate::control) use event::{Whose, cant_give, gives_watched};
pub(super) use lost::{kept_leg, lost, lost_with};
pub use loyalty::{OBJECT_MARKS, clear_turn_marks};
pub(super) use loyalty::{any_time, cant as cant_loyalty, counters as loyalty_counters};
pub(super) use moved::{could_tap_own, needs_self, removes_self, spent};
pub(in crate::control) use pick::{Apart, each_unordered, own_yard};
pub(super) use pick::{Who, fit_set, x_window};
use pick::{each, fits, pool_ok};
pub(super) use requires::{outlasts, stays_off};
pub(in crate::control) use tap::forbidden;
pub(super) use tap::{Crew, crew_payable};
pub(in crate::control) use yard::{takes_from, zones};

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
/// The kinds of counter said for a part that takes one or two of no named kind ([`counters::kinds`]): the two
/// bytes at the cost plan's `legs[3]` (offset 28). Such a part keeps the slot of the permanent picked in
/// [`PICKS_AT`]. Only in the cost stage: a batch of helpers uses both words before it (`cast::convoke`).
const KINDS_AT: usize = offset_of!(CastFrame, plan) + 28;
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
/// with targets. A counted one ([`loyalty::counted`]) notes on it which count is its own, and one that takes
/// its giver finds that there ([`grant::taken`]).
pub(super) fn records_x(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| l.part().has(flag::KEEPS_X) || loyalty::counted(l))
        || gx_prog::spell::takes_giver(ab.costs)
}

/// Whether leg kind `k` takes objects the activator chooses.
pub(super) fn takes_objects(k: u8) -> bool {
    needs_candidates(k)
}

/// Whether leg kind `k` takes objects the payer picks a number of: what can be taken decides whether
/// it is paid (CR 602.2b, 702.122a). A mana ability that spends one of them leaves such a leg short, as
/// it does a sacrifice leg ([`lost`]).
pub(super) fn needs_candidates(k: u8) -> bool {
    let p = part::of(k);
    p.chosen() || p.taps()
}

/// Whether leg kind `k` is no part of what the activator pays: a limit, a test made as
/// the activation begins, or a change of the total (CR 602.5b, 601.2f).
pub(in crate::control) fn no_payment(k: u8) -> bool {
    part::of(k).unpaid()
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

/// What the object in `si` adds to the total that a part of `kind` of the cost of what is in `host` asks for: its power
/// where it is tapped (CR 702.122a, 702.194a), its mana value where it goes (CR 202.3, 701.59a), its counters where they
/// do ([`among`]), 1 to a group. `n` is the number of the part. `chars` must be pulled.
pub(in crate::control) fn adds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, host): (usize, u16),
    (kind, n): (u8, u16),
) -> i64 {
    let p = part::of(kind);
    if p.takes == Takes::Group {
        // Each is one of so many.
        1
    } else if p.among() {
        among::there(cx, si, n)
    } else if p.gives() {
        evidence::value(cx, si)
    } else {
        tap::power(cx, (si, host), kind)
    }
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
        let digs = |l: &Leg| {
            let p = l.part();
            p.draws(from::YARD) && (p.picked() || p.does == Does::Test)
        };
        // So can a condition start to hold while the cost is paid, as a total of power does once what is
        // below 0 leaves, or what a card in the graveyard adds to (CR 602.5b, 601.2g).
        let starts = |l: &Leg| {
            let changes = condition(l.kind) && !requires::stays_off(l);
            changes && l.touch().meets(steady::ANYTHING)
        };
        // And life it costs can be gained first (CR 119.4, 601.2g).
        let mut gains = |l: &Leg| {
            l.kind == leg::LIFE
                && super::super::question::twice::beyond(cx.g, seat, super::life_cost(ab))
        };
        // Engine point (wrong): what cannot be activated now never can.
        let never = gx_state::mutant::on("listing-unready-source-is-never-ready");
        if !never && ab.costs.iter().any(|l| digs(l) || starts(l) || gains(l)) {
            cx.env.left_out.note(slot);
        }
    }
    ok
}

/// Whether leg kind `k` is a per-grant activation use limit (`ONCE_PER_TURN`,
/// `ONCE_EVER` or `MAX_PER_TURN`; CR 602.5b, 602.5c).
#[inline]
fn is_use_limit(k: u8) -> bool {
    matches!(
        k,
        leg::ONCE_PER_TURN | spell_legs::ONCE_EVER | spell_legs::MAX_PER_TURN
    )
}

/// The mark value of a use-limited ability `ab` at place `at` ([`grant::key`]):
/// 0 unless an effect granted it; a mana ability is 0 too ([`grant`]). An ability whose text
/// names its giver has one as well, for [`named_giver`].
#[inline]
pub(super) fn grant_key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    at: u8,
) -> u16 {
    if at == 0
        || ab.mana
        || gx_view::chars::grants_at(
            gx_view::derive::Buffer::view(&*cx.d).chars,
            usize::from(slot),
        )
        .1 == 0
        || !(ab.costs.iter().any(|l| is_use_limit(l.kind))
            || gx_prog::spell::names_giver(ab.effect.ops)
            || gx_prog::spell::takes_giver(ab.costs)
            || ab.is_linked())
    {
        return 0;
    }
    grant::key(cx, slot, ab.effect.routine, at)
}

/// The card the ability `ab` at place `at` of the permanent in `slot` is of, when its targets are asked
/// for something linked to it and an effect gave it (CR 607.5; [`grant::asker`]).
#[inline]
pub(super) fn asker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    at: u8,
) -> u32 {
    let chars = gx_view::derive::Buffer::view(&*cx.d).chars;
    if at == 0 || gx_view::chars::grants_at(chars, usize::from(slot)).1 == 0 || !ab.targets_linked()
    {
        return 0;
    }
    grant::asker(cx, slot, ab.effect.routine, at)
}

/// Refuses, as a counted stall, the ability `ab` at place `at` of the permanent in `slot` that an effect gave
/// and [`grant_key`] cannot tell from another: one that is linked (CR 607.5), or one that reads how often it
/// was activated ([`loyalty::counted`]; CR 113.2c).
pub(super) fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, at): (u16, u8),
    ab: &Ability<'_>,
    key: u16,
) -> Result<(), StepError> {
    let chars = gx_view::derive::Buffer::view(&*cx.d).chars;
    if key != 0 || ab.mana || gx_view::chars::grants_at(chars, usize::from(slot)).1 == 0 {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let face = super::plain::face_of(cx.g, &*cx.d, prog, slot);
    let own = face.map_or(0, |(card, f)| gx_view::act_sets::own_count(prog, card, f));
    if at > own && (ab.is_linked() || ab.costs.iter().any(loyalty::counted)) {
        let merged = gx_state::event::emit::patch::any_part(cx.g.regions().patches_free);
        let place = usize::from(at - own - 1);
        if merged && grant::component(cx, slot, ab.effect.routine, place) {
            return Ok(());
        }
        return Err(grant::untold());
    }
    Ok(())
}

/// [`grant_key`] when the caller already holds a use-limit leg of `ab`.
#[inline]
pub(super) fn limit_grant_key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    at: u8,
) -> u16 {
    if at == 0
        || ab.mana
        || gx_view::chars::grants_at(
            gx_view::derive::Buffer::view(&*cx.d).chars,
            usize::from(slot),
        )
        .1 == 0
    {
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
    let tapped = tapped.or(if ab.tap { Some(slot) } else { None });
    let who = (seat, slot, spent(cx, (seat, slot), ab), gone, tapped);
    let mut owes = Owes::default();
    for l in ab.costs {
        cx.env.cond_fields |= requires::leg_reads(l); // even if the test fails (CR 601.2a)
        if !can_pay(cx, who, (ab, l, at), &mut owes) {
            return false;
        }
    }
    if let Some(remove) = owes.loyalty
        && !loyalty::ready(cx, (seat, slot), ab, remove)
    {
        return false;
    }
    // CR 119.4, 119.8, 118.12, 614.17c: paying life is loss of life, so a
    // player under a `class::CANT` loss replacement cannot pay a non-zero life
    // cost. A view that cannot be pulled proves no prohibition.
    let life = i32::try_from(owes.life).unwrap_or(i32::MAX);
    if life > 0 && !super::super::pay::can_pay_life(cx, seat, life) {
        return false;
    }
    if owes.random && !random::payable(cx, (seat, slot), ab.costs) {
        return false;
    }
    match owes.picks {
        0 => true,
        1 => (ab.costs.iter())
            .filter(|l| l.part().chosen())
            .all(|l| pick::one_ok(cx, l, who)),
        _ => POOLS.iter().all(|&from| pool_ok(cx, who, ab.costs, from)),
    }
}

/// Whether `ab` is no mana ability, and its cost has a part of which a mana ability can bring what is wanting:
/// life or cards of the graveyard. Most abilities that cannot be paid for have none.
#[inline(always)]
pub(super) fn comes(ab: &Ability<'_>) -> bool {
    let comes = |l: &Leg| l.kind == leg::LIFE || super::digs(l);
    !ab.mana && ab.costs.iter().any(comes)
}

/// Whether the cost of `ab`, at place `at` of the object in `slot`, could be paid by `seat` later though it
/// cannot be now: all that is wanting is life, or cards of the graveyard where the cost of a mana ability
/// puts one there, and mana abilities are used before that is paid (CR 601.2g, 602.2b). Whether they give
/// enough, the search says (`activate::pays_all`).
#[cold]
#[inline(never)]
pub(super) fn payable_later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    // Mana abilities are used for the mana of a cost.
    if at == 0 || ab.cost == [0; 8] && !super::flex::any(ab) {
        return Ok(false);
    }
    let own = super::life_cost(ab);
    let life = own != 0 && super::super::question::twice::beyond(cx.g, seat, own);
    let cards = ab.costs.iter().any(super::digs) && super::buries(cx, seat)?;
    if !life && !cards || life && super::super::pay::life_loss_prohibited(cx, seat, own)? {
        return Ok(false);
    }
    let wanting = |l: &Leg| life && l.part().does == Does::Life || cards && super::digs(l);
    let Some((legs, n)) = parts(ab, |l| !wanting(l)) else {
        return Ok(false);
    };
    let costs = legs.get(..n).unwrap_or(&[]);
    let ab = Ability { costs, ..*ab };
    Ok(payable_without(cx, seat, slot, &ab, (None, None), at))
}

/// The cost parts of `ab` that `keep` keeps, and how many they are; `None` if there is no room for them.
fn parts(ab: &Ability<'_>, keep: impl Fn(&Leg) -> bool) -> Option<([Leg; NIBBLE], usize)> {
    let (mut legs, mut n) = ([super::question::NO_LEG; NIBBLE], 0);
    for l in ab.costs.iter().filter(|l| keep(l)) {
        *legs.get_mut(n)? = *l;
        n += 1;
    }
    Some((legs, n))
}

/// Whether the parts of the cost of the activation in frame `f` that come after its mana can be paid as the
/// board is. Its conditions and limits were asked as it began (CR 602.2b, 602.5b), and its life is told
/// apart (`pay::auto`).
pub(in crate::control) fn rest_payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> bool {
    let Some(ab) = super::frame_ability(cx, f) else {
        return true;
    };
    let src = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    if needs_source(&ab) && gone(cx, src) {
        return false;
    }
    super::xcost::at_costs(cx, f, &ab, move |cx, ab| {
        let last =
            |l: &Leg| !l.part().unpaid() && !matches!(l.part().does, Does::Loyalty | Does::Life);
        let Some((legs, n)) = parts(ab, last) else {
            return false;
        };
        let costs = legs.get(..n).unwrap_or(&[]);
        let ab = Ability { costs, ..*ab };
        let (_, slot, _, gone, _) = who(cx, f, &ab);
        payable_without(cx, seat, slot, &ab, (gone, None), 0)
    })
}

/// The zones that several parts of one cost take from together ([`pool_ok`]).
const POOLS: [u8; 5] = [
    from::FIELD,
    from::HAND,
    from::YARD,
    from::FIELD | from::HAND,
    from::FIELD | from::YARD,
];

/// What the parts of one cost owe together, summed over them.
#[derive(Default)]
struct Owes {
    life: i64,
    /// Parts that take objects the payer picks.
    picks: usize,
    /// Some part takes cards at random.
    random: bool,
    /// The loyalty counters removed, if a part is a loyalty cost.
    loyalty: Option<u32>,
}

/// Whether part `l` of `ab`, which has place `at`, can be paid as the board is, and adds what it owes
/// with the others to `owes`.
fn can_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    (ab, l, at): (&Ability<'_>, &Leg, u8),
    owes: &mut Owes,
) -> bool {
    let (seat, slot, ..) = who;
    let p = l.part();
    match p.does {
        // A part only a spell has, or a number that names no kind.
        _ if p.has(flag::SPELL) => false,
        Does::Unknown => false,
        // CR 601.2f, 118.7: a change of the total. CR 118.13, 118.6: `flex::pays`, `source_cost`.
        Does::Nothing | Does::Mana => true,
        // CR 602.1b, 602.5: checked as the activation begins, so a
        // permanent a mana ability sacrifices later (`gone`) still counts.
        Does::Test => requires::met(cx, seat, slot, l),
        Does::Mark => !loyalty::limit_spent(cx, (seat, slot), (ab, l, at)),
        Does::Life => {
            let n = life::listed(cx.g, seat, l);
            owes.life += i64::from(n.unwrap_or(0));
            n.is_some()
        }
        // CR 107.14, 118.3: every energy leg together, summed.
        Does::Energy => energy::payable(cx, seat, ab.costs),
        Does::Loyalty => {
            // CR 606.4, 107.3a: `-X` may announce 0, so it needs no counter yet.
            let n = if l.kind == leg::LOYALTY_REMOVE {
                l.n
            } else {
                0
            };
            let sum = owes.loyalty.unwrap_or(0).saturating_add(u32::from(n));
            owes.loyalty = Some(sum);
            true
        }
        _ => match p.takes {
            Takes::Nobody => false,
            Takes::Source | Takes::Host => own_can_pay(cx, (seat, slot), l),
            // CR 118.3, 701.9a: none at all pays it.
            Takes::All => !sacrifice_all::short(cx, l, who),
            // Any X may be 0 (CR 107.3a).
            Takes::PickX => true,
            Takes::Random => {
                owes.random = true;
                true
            }
            // A leg that records the sacrificed object's number records
            // exactly one object's: any other count is a program error.
            Takes::Pick if p.records() && l.n != 1 => false,
            // CR 602.2b, 702.122a: enough candidates, or enough total power. CR 107.5, 601.2h:
            // `{T}` taps the source before the cost stage, so it is no candidate for the leg it
            // would pay, whichever permanent is gone.
            Takes::Pick | Takes::Sum if !p.chosen() => {
                tap::payable(cx, l, (who.0, who.1, who.2 || ab.tap, who.3, who.4))
            }
            Takes::Pick if p.to == To::Forage => kw::forage_payable(cx, who, l),
            Takes::Pick | Takes::Sum | Takes::Group => {
                owes.picks += 1;
                true
            }
        },
    }
}

/// Whether the source of an ability in `slot`, or its host, can pay part `l` for `seat` (CR 602.2b).
fn own_can_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    l: &Leg,
) -> bool {
    let p = l.part();
    match p.does {
        // CR 614.17b: a sacrifice that can't happen is no cost to pay.
        Does::Give if p.to == To::Sacrificed => {
            let whose = event::whose(cx, (slot, l));
            moved::sacrifice_payable(cx, seat, slot, whose)
        }
        // CR 107.6, 602.2b, 302.6: a tapped source that may be untapped.
        Does::Untap => untap::payable(cx, slot),
        // CR 602.2b, 701.26a: the host must be untapped and tappable.
        Does::Tap => taphost::payable(cx, slot),
        // CR 118.3, 602.2b, 122.6: put or remove counters on the source.
        Does::Put | Does::Take => counters::payable(cx, (slot, seat), l),
        _ => true,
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

/// Whether the cost of `ab` taps, moves or untaps its own source, so that it needs one that is not
/// [`gone`].
pub(super) fn needs_source(ab: &Ability<'_>) -> bool {
    ab.tap || ab.costs.iter().any(|l| of_source(l.part()))
}

/// Whether part `p` moves, untaps or exerts the ability's own source.
fn of_source(p: Part) -> bool {
    p.takes == Takes::Source && matches!(p.does, Does::Give | Does::Untap | Does::Exert)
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
    // CR 603.2c, 603.10a: the parts that one action pays move together.
    if let Some(legs) = together::action(ab, usize::from(i)) {
        return together::run(cx, f, src, ab, (legs, i));
    }
    let (part, k) = begin_picks(cx, f, l, part)?;
    // The leg index moves on inside its nibble: past 15 is a failure (328-F4).
    let Some(nx) = i.checked_add(1).filter(|&x| usize::from(x) <= NIBBLE) else {
        return Ok(Paid::Fail);
    };
    let p = l.part();
    if of_source(p) && gone(cx, src) {
        return of_gone(cx, at, nx);
    }
    match p.does {
        // An activation instruction, not a cost: it was checked when the
        // ability was offered and is never paid; a permanent it counted may
        // have gone to an earlier leg since (CR 602.1b, 602.5, 601.2h). A
        // change of the total and X are not parts either (CR 601.2f, 118.7).
        Does::Nothing | Does::Test => pass(cx, at, nx),
        Does::Mana if l.kind == leg::X_MANA => pass(cx, at, nx),
        Does::Mana | Does::Life => life::part(cx, f, (ab, l), usize::from(i), (src, nx)),
        // CR 107.14, 118.3: energy counters leave the payer.
        Does::Energy => energy::pay(cx, f, seat, l.n, nx),
        Does::Mark => loyalty::pay_mark(cx, f, src, (ab, l), nx),
        Does::Loyalty => {
            // CR 606.4, 107.3a: `n` times the announced X.
            let n = if l.kind == spell_legs::LOYALTY_REMOVE_X {
                u16::from(super::xcost::announced(cx, f)).saturating_mul(l.n)
            } else {
                l.n
            };
            loyalty::pay_loyalty(cx, f, src, l.kind == leg::LOYALTY_ADD, n, nx)
        }
        Does::Unknown => Ok(Paid::Fail),
        _ => match p.takes {
            Takes::Source | Takes::Host => own_pay(cx, f, src, (ab, l), nx),
            // CR 118.3: all of them, one batch, no decision.
            Takes::All if p.from == from::HAND => discard_hand::pay(cx, f, ab, (seat, nx)),
            Takes::All => sacrifice_all::pay(cx, f, (ab, l), nx),
            // CR 701.9b: no one chooses the cards.
            Takes::Random => random::pay(cx, f, seat, (ab, l), nx),
            // Read as the plain leg of the announced X (`xcost::at_costs`).
            Takes::Nobody | Takes::PickX => Ok(Paid::Fail),
            // CR 702.122a: any number of creatures whose total power is at least
            // `n`, one pick list. CR 701.59a: cards by their mana value.
            Takes::Sum => {
                let w = who(cx, f, ab);
                if p.gives() {
                    evidence::run(cx, f, w, l, (part, nx))
                } else if p.among() {
                    among::run(cx, f, w, l)
                } else {
                    power::run(cx, f, w, l, (part, nx))
                }
            }
            Takes::Pick | Takes::Group if k >= kw::picks(l) => counters::after_picks(cx, f, l, nx),
            Takes::Pick | Takes::Group => ask(cx, f, ab, (l, k), seat),
        },
    }
}

/// Moves on past the leg, to leg `next`.
fn pass<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    next: u8,
) -> Result<Paid, StepError> {
    cx.set(at + PART, 1, u64::from(next))?;
    Ok(Paid::On(Flow::Continue))
}

/// Pays the part `l` that takes the source `src` itself, or its host, and moves on to leg `nx`.
fn own_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (ab, l): (&Ability<'_>, &Leg),
    nx: u8,
) -> Result<Paid, StepError> {
    match l.part().does {
        // CR 107.6: the source untaps.
        Does::Untap => untap::pay(cx, f, src, nx),
        Does::Exert => {
            let seat = cx.read(usize::from(f.at) + SEAT, 1) as u8;
            exert::pay(cx, f, src, (seat, nx))
        }
        // CR 701.26a: the permanent the source is attached to taps.
        Does::Tap => taphost::pay(cx, f, src, nx),
        // CR 118.3, 602.2b, 122.6: the source gains or loses the counters as
        // a cost, in the cost stage under the undo mark.
        Does::Put | Does::Take => counters::pay(cx, f, src, l, nx),
        // CR 701.21a: the object goes to its owner's graveyard; CR 118.3,
        // 602.2b: the source returns to its owner's hand (400.3) or is
        // exiled (406.2).
        _ => {
            cx.set(usize::from(f.at) + PART, 1, u64::from(nx))?;
            event::pay(cx, f, (ab, l), src)?;
            Ok(Paid::On(Flow::Continue))
        }
    }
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
    if have < need || l.part().takes == Takes::Group && !pick::one_ok(cx, l, w) {
        return Ok(Paid::Fail);
    }
    // CR 603.2c, 603.10a: the objects of one part are picked first and move together.
    if k == 0 && several::open(cx, f, (ab, l), w)? {
        return Ok(Paid::On(Flow::Continue));
    }
    Ok(Paid::On(Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    })))
}

/// [`emit_as`] of a payment that is no act of its own.
fn emit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: &Event,
) -> Result<bool, StepError> {
    emit_as(cx, f, ev, None)
}

/// Proposes one event, and the act `did` that paying with it is, through `act` (D4) and says whether it pays. It does when a replacement
/// effect changed it, to nothing too (CR 118.11), and not when an effect that says "can't" stopped
/// it (`class::CANT`, CR 614.17c) or no row was emitted; a batch waiting in a `Replace` frame
/// reports `true`, since that frame decides its rows when it resolves.
///
/// A move that is impossible (a token that has left the battlefield, CR 111.8) sets the same mark,
/// `SKIPPED`, as one that was replaced by nothing. No cost moves such an object: what pays is
/// looked up where it lies.
fn emit_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: &Event,
    did: Option<Event>,
) -> Result<bool, StepError> {
    let acted = super::super::step::act_cost(cx, *ev, did)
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
    l.part().picked().then_some((l, part))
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
    if l.part().takes == Takes::Sum && l.part().gives() {
        evidence::list(cx, f, &l, seat, sink);
        return Ok(());
    }
    if l.part().to == To::Forage {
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

/// The candidates the cost decision of `f` does not list, since no payment is left after them (CR
/// 601.2g, 118.3): those the packed search surely refuses ([`window::pick`]), and of those it does not
/// know the ones that the older judge does ([`judged_picks`]). None where that is said of every one:
/// the question has an answer. None inside a step that the search makes, whose plan names the object.
pub(super) fn dead_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<Option<[u32; super::SLOT_WORDS]>, StepError> {
    if cx.env.planned {
        return Ok(None);
    }
    let Some((l, part)) = chosen_leg(cx, f, ab) else {
        return Ok(None);
    };
    let done = picked(cx, f, &l, part);
    if ab.mana {
        cx.pull(ViewId::Chars)?;
        let who = who(cx, f, ab);
        let cands = pick::fit_set(cx, &l, who);
        let said = window::pick::dead(cx, f, (part & 15, done), &cands);
        if let Some((mut dead, open)) = said {
            if open != [0; super::SLOT_WORDS]
                && let Some(judged) = judged_picks(cx, f, ab, (&l, done))?
            {
                for ((d, o), j) in dead.iter_mut().zip(open).zip(judged) {
                    *d |= o & j;
                }
            }
            return Ok(Some(dead).filter(|d| *d != [0; super::SLOT_WORDS] && *d != cands));
        }
    }
    judged_picks(cx, f, ab, (&l, done))
}

/// [`dead_picks`] as the older checks say it ([`super::tap_cost::pick`],
/// [`super::sacrifice::judged::dead`]).
fn judged_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    (l, done): (&Leg, u16),
) -> Result<Option<[u32; super::SLOT_WORDS]>, StepError> {
    let dead = match l.kind {
        leg::TAP_UNTAPPED => super::tap_cost::pick::dead(cx, f, ab, done)?,
        _ => None,
    };
    super::sacrifice::judged::dead(cx, f, (ab, l), dead)
}

/// Whether leg `l`'s decision may be declined (`flag::DECLINE`, `exec::pay`).
pub(super) fn declinable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
) -> bool {
    l.part().takes == Takes::Pick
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
    let p = l.part();
    // CR 701.59a: `DONE` ends a collect-evidence leg once its total reaches
    // `n`; no other leg of this stage takes it (a crew leg's is its list's).
    if class_of(action) == class::DONE {
        return if p.takes == Takes::Sum && p.gives() {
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
    if p.takes == Takes::Sum {
        return if p.gives() {
            evidence::pick(cx, f, (si, seat), (ab, &l))
        } else {
            // One pick list ([`power`]).
            Err(StepError::OutOfRange)
        };
    }
    if !fits(cx, &l, seat, si) {
        return Err(StepError::OutOfRange);
    }
    kw::check(cx, &l, part, si)?;
    // CR 400.7j: the number a paid card or tapped creature hands the effect.
    power_x::record_paid(cx, f, ab, &l, si)?;
    let (o, before) = (event::object(cx.g, si), picked(cx, f, &l, part));
    if p.to == To::Forage {
        return kw::forage(cx, f, o, (ab, &l), (part, before));
    }
    count_pick(cx, f, &l, part)?;
    if counters::kinds::unnamed(&l) {
        return counters::kinds::begin(cx, f, o.slot);
    }
    // CR 400.7j: the power the leg records is the object's as it is
    // sacrificed, so it is read before the move.
    if p.records() {
        power_x::record(cx, f, si, l.kind)?;
    }
    // Replacements and look-back triggers see the event (D4, CR 603.2). An effect that says "can't"
    // makes the object no candidate; a row that suspends is decided when its `Replace` frame resolves.
    if !event::pay(cx, f, (ab, &l), o)? && p.to == To::Sacrificed {
        cx.set(f.at as usize + PART, 1, u64::from(part))?;
        return cx.set(f.at as usize + PICKS_AT, 2, u64::from(before));
    }
    if p.gives() && p.to != To::Discarded {
        return power_x::record_became(cx, f, ab, &l, si);
    }
    Ok(())
}

/// Whether leg `l` counts its picks in the frame's word ([`PICKS_AT`]) and not
/// in `part`'s high nibble, which holds 15 at most (328-F4): a leg of more than
/// [`NIBBLE`] objects, as "sacrifice X" and "tap X" make with a large X
/// (CR 107.3a). A [`leg::TAP_POWER`] leg keeps its power total elsewhere.
fn counts_in_word(l: &Leg) -> bool {
    let p = l.part();
    usize::from(l.n) > NIBBLE && p.takes == Takes::Pick && p.does != Does::Take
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

/// The frame's activator, source slot, whether the source is no candidate for
/// what the cost chooses ([`spent`]), and the source an enclosing activation keeps.
pub(in crate::control) fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    let seat = cx.read(at + SEAT, 1) as u8;
    (
        seat,
        slot,
        spent(cx, (seat, slot), ab),
        outer::reserved(cx, f, ab),
        None,
    )
}
