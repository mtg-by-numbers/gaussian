//! `gx-core::control::cast::origin::exile_permit`: the cards in exile or a graveyard that a player
//! may play for a time (CR 406.1, 601.2, 305.1, 611.2a, 513.1).
//!
//! Such a card has a mark of its own: a permission the program describes (`PLAY_PERMIT`,
//! [`super::permit`]), or a foretold, plotted, warped or prepared card's. Or a permanent of the player
//! has a rule that names it ([`super::exile_rule`]), which is asked beside the marks at each place that
//! asks them. This file makes the one
//! pass over the links pool that finds them for a listing ([`slots`]), lists the casts ([`push`])
//! and, as a turn begins, frees the marks that are over ([`sweep`]). A mark names an object, so a
//! card that leaves its zone has none (CR 400.7).
//!
//! A permitted nonland card is offered as a cast at its own mana cost with its normal timing
//! (cast-as mode [`super::EXILE_PERMIT`]; the same printed tests as a graveyard permission, CR
//! 601.2f, 601.3) and a permitted land as the turn's land play (`control::land`, CR 305.1, 305.2: it
//! uses a land drop, so none is offered when none is left). A card with several permissions is
//! listed once. A cast that spends mana of any type is listed as one (`Listing::held`),
//! with face nibble [`HELD_FACE`] that [`begin`] turns into cast-as mode [`HELD_CAST_AS`], so the
//! payment prices this cast alone (CR 609.4b; "spend this mana only on" stays, CR 106.6).
//!
//! Cost: nothing when the links pool holds no such row (one bitmap test per listing); else one pass
//! over the pool's used rows.

use gx_prog::spell::{GENERIC, Pips, Spell};
use gx_state::event::emit::cast_as;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

use super::super::{Listing, SlotWalk, operand, price};
use super::permit::{Point, Turned};
use super::ruled::RecAt;
use super::spend::Spend;
use super::top_permit::cost;
use crate::control::{Ctx, GameStore, StepError, step};
use crate::legal::{Sink, class, code};
use crate::marks::link::{FORETOLD, PLAY_PERMIT, PLOTTED, PREPARED_COPY, WARPED};
use crate::marks::used_rows;

/// The face nibble under the impulse mode of a cast that spends mana of any
/// type (CR 609.4b); [`begin`] rewrites it to cast-as mode [`HELD_CAST_AS`],
/// past the operand's nibble like `retrace`'s, at the card's own mana cost.
/// The same two for mana of any colour, which does not pay {C}.
pub const HELD_FACE: u8 = 3;
pub const HELD_CAST_AS: u8 = 22;
pub const HELD_FACE_COLOUR: u8 = 4;
pub const HELD_CAST_AS_COLOUR: u8 = 23;
/// The same for an airbent card's cast, which pays {2} (CR 701.65a).
pub const HELD_FACE_TWO: u8 = 6;
pub const HELD_CAST_AS_TWO: u8 = 26;

/// The same for a cast for the cost that the permission names (CR 118.9). It keeps the permission's mode, and its frame
/// says the cost ([`price::COST`]).
pub const HELD_FACE_COST: u8 = 7;

/// How a cast in the mode `mode` of a face with a mode of its own is paid for ([`price`]); any other
/// mode says it itself or carries [`price::OWN`] in the frame.
fn priced<G: GameStore>(g: &mut G, (slot, _mode): (u16, u8)) -> u16 {
    price::of(g, slot)
}

/// The {2} an airbent card's cast pays (CR 701.65a) in place of its mana cost
/// `cost`. The wrong engine (`airbent-pays-mana-cost`) keeps the mana cost.
pub(super) fn pay_two(cost: Pips) -> Pips {
    if gx_state::mutant::on("airbent-pays-mana-cost") {
        return cost;
    }
    let mut p = Pips::default();
    p[GENERIC] = 2;
    p
}

/// Whether zone `z` is a graveyard at `n` seats: a card marked there
/// is played from it as a card in exile is (CR 305.1, 601.3). A mark names one
/// object, so a card that moved on is never read as this one (CR 400.7).
pub(super) const fn in_graveyard(z: u8, n: usize) -> bool {
    (z as usize) < 3 * n && z % 3 == 2
}

/// Whether a `WARPED` row's value `v` lets `seat` cast the card in turn `turn`:
/// its owner, and a later turn than the one it was exiled in (CR 702.185a).
fn warped_later(v: u16, seat: u8, turn: u32) -> bool {
    // The wrong engine (scoped point `WarpedCastSameTurn`) allows the turn it
    // was exiled in.
    (v & 7) as u8 == seat
        && ((v >> 3) as u32 != turn & 0x1FFF || gx_state::mutant::on("warped-cast-same-turn"))
}

/// Whether `seat` may cast the warped card in `slot` this turn (CR 702.185a).
fn warped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let mut w = SlotWalk::empty();
    if cx.env.derive.prog.has_alt_riders() {
        super::foretell::marked(cx, seat, (WARPED, warped_later), &mut w);
    }
    super::foretell::holds(w, slot)
}

/// Whether the card in `slot` is a warped card in exile that `seat` owns, whenever it was exiled (CR 702.185b).
pub(in crate::control) fn is_warped<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    // Engine point (CR 702.185b): wrong, any card in exile is one.
    if gx_state::mutant::on("any-exiled-card-is-warped") {
        return true;
    }
    let mut w = SlotWalk::empty();
    super::foretell::marked(
        cx,
        seat,
        (WARPED, |v, seat, _| (v & 7) as u8 == seat),
        &mut w,
    );
    super::foretell::holds(w, slot)
}

/// Inserts `owner`'s slot into `walk` when it is still in `exile` with its
/// current incarnation.
#[inline(always)]
fn insert_exile_slot(slots: &[Slot], exile: u8, owner: u32, walk: &mut SlotWalk) {
    let o = ObjRef::from_u32(owner);
    if slots
        .get(usize::from(o.slot))
        .is_some_and(|s| s.incarnation == o.incarnation && s.zone == exile)
    {
        walk.insert(o.slot);
    }
}

/// Processes one link row inside [`slots`], returning its id when another file reads it: a
/// `PREPARED_COPY` or a `PLAY_PERMIT`; else 0.
#[inline(always)]
fn visit_slot_link<M>(
    r: &gx_state::event::Regions<'_, M>,
    (seat, exile, lands, check_warped): (u8, u8, bool, bool),
    (link, value, owner): (u16, u16, u32),
    walk: &mut SlotWalk,
) -> u16 {
    let turn = r.turn_plan.turn_no;
    match link {
        PLAY_PERMIT => return PLAY_PERMIT,
        _ if lands => {}
        FORETOLD if super::foretell::later(value, seat, turn) => {
            insert_exile_slot(r.slots, exile, owner, walk);
        }
        PLOTTED if super::plot::later(value, seat, turn) => {
            insert_exile_slot(r.slots, exile, owner, walk);
        }
        WARPED if check_warped && warped_later(value, seat, turn) => {
            insert_exile_slot(r.slots, exile, owner, walk);
        }
        PREPARED_COPY => return PREPARED_COPY,
        _ => {}
    }
    0
}

/// The slots of `seat`'s permitted cards in exile that are lands (`lands`)
/// or are not, ascending (CR 305.1, 601.2): each a live row naming the card
/// in its current incarnation. The nonland walk also holds the seat's
/// foretold, plotted and warped cards it may cast this turn (`foretell::slots`,
/// `plot::slots`, `WARPED`; CR 702.143a, 702.170d, 702.185a). Added to `walk` where
/// it stands: a walk is too wide to copy out at every listing.
pub(in crate::control) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lands: bool,
    walk: &mut SlotWalk,
) {
    super::exile_rule::slots(cx, seat, lands, walk);
    let has_any = {
        let r = cx.g.regions();
        !step::none_used(r.links_free, r.links.len())
    };
    if !has_any {
        return;
    }
    let check_warped = !lands && cx.env.derive.prog.has_alt_riders();
    let (mut has_prepared, mut has_rows) = (false, false);
    {
        let r = cx.g.regions();
        let exile = zone::exile(r.n);
        for i in used_rows(r.links_free, r.links.len()) {
            if let Some(rec) = r.links.get(i) {
                let other = visit_slot_link(
                    &r,
                    (seat, exile, lands, check_warped),
                    (rec.link, rec.value, rec.owner),
                    walk,
                );
                has_prepared |= other == PREPARED_COPY;
                has_rows |= other == PLAY_PERMIT;
            }
        }
    }
    if has_prepared {
        super::prepared::slots(cx, seat, walk);
    }
    if has_rows {
        super::permit::slots(cx, seat, lands, walk);
    }
}

/// Whether a permission to play the card itself at its own cost names face `face`
/// of the nonland card in `slot` for `seat` now: not a foretold, plotted or warped card's own.
pub(super) fn names<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> bool {
    rows(cx, seat, (slot, face)).is_some_and(|t| t.own.is_some())
}

/// The price ([`price`]) at which a permission lets `seat` cast the nonland card in `slot` as its
/// face `face` for a cost now: {2} before the spell's own cost, as for its printed face.
pub(super) fn price_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Option<u16> {
    let t = rows(cx, seat, at)?;
    let own = t.own.map(|s| match s {
        Spend::No => price::OWN,
        Spend::Colour => price::ANY_COLOUR,
        Spend::Type => price::ANY_TYPE,
    });
    if t.two { Some(price::TWO) } else { own }
}

/// Whether `seat` may cast the nonland card in `slot` as its face `face` now without paying its mana
/// cost, by a permission or as a plotted card (CR 118.9, 702.170d, 601.3e).
pub(super) fn frees<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> bool {
    rows(cx, seat, (slot, face)).is_some_and(|t| t.free) || super::plot::open(cx, seat, slot)
}

/// What the permissions on the card in `slot` let `seat` do with its face `face`: those of effects
/// ([`super::permit::terms`]) and those of permanents ([`super::exile_rule::terms`]), together. One
/// bitmap test when no link row is used and the program has no such rule.
fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Option<super::permit::Terms> {
    let marked = (crate::marks::any_mark(cx.g, PLAY_PERMIT))
        .then(|| super::permit::terms(cx, seat, at))
        .flatten();
    match super::exile_rule::terms(cx, seat, at) {
        Some(ruled) => Some(super::permit::Terms {
            own: ruled.own.max(marked.and_then(|t| t.own)),
            cost: marked.and_then(|t| t.cost).or(ruled.cost),
            ..marked.unwrap_or_default()
        }),
        None => marked,
    }
}

/// Whether the card in `slot` lies in a graveyard, where a permission may name it.
pub(super) fn from_graveyard<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let r = g.regions();
    let s = r.slots.get(usize::from(slot));
    s.is_some_and(|s| in_graveyard(s.zone, r.n))
}

/// Whether `seat` may play the land in `slot` from exile now (CR 305.1).
pub(in crate::control) fn land_permitted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let mut walk = SlotWalk::empty();
    slots(cx, seat, true, &mut walk);
    while let Some(s) = walk.pop() {
        if s == slot {
            return true;
        }
    }
    false
}

/// Pushes the cast of the permitted card `(slot, card)` for `seat` when it is
/// castable now, at its own mana cost (CR 118.6, 601.2f, 601.2g, 601.3);
/// `false` when the sink is full. A stall while testing one card under-lists
/// that cast, as every permission's listing does. A foretold card's cast for
/// its foretell cost (`foretell::push`, CR 702.143a) or a plotted card's
/// free cast (`plot::push`, CR 702.170d) comes first, and then the cast at
/// its own cost only if an impulse permission also names it.
pub(super) fn push<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let (foretold, plotted) = (
        super::foretell::foretold(cx, seat, slot),
        super::plot::plotted(cx, seat, slot),
    );
    let row = rows(cx, seat, (slot, 0));
    if foretold || plotted || row.is_some() {
        if foretold && !super::foretell::push(cx, seat, (slot, card), sink, memo) {
            return false;
        }
        if plotted && !super::plot::push(cx, seat, (slot, card), sink, memo) {
            return false;
        }
        // CR 118.9: without paying its mana cost, at the card's own timing.
        if row.is_some_and(|t| t.free) && !super::plot::free(cx, seat, (slot, card), sink, memo) {
            return false;
        }
        if !for_cost(cx, seat, (slot, card), (HELD_FACE_COST, 0), sink, memo) {
            return false;
        }
    }
    // CR 601.3e, 712.8c: what else the card is, it is cast as this face, so the permission is asked of this one.
    // Engine point: wrong, the card is offered for a face that it isn't cast as.
    let other = row.is_none() && gx_state::mutant::on("permit-asks-any-face");
    if !names(cx, seat, (slot, 0)) && !warped(cx, seat, slot) && !other {
        return true;
    }
    let prog = cx.env.derive.prog;
    let Some(mut spell) = prog.spell(card, 0) else {
        return true;
    };
    // CR 609.4b: under a held permission that lets mana of any type pay, the cast says so.
    let own = rows(cx, seat, (slot, 0));
    let any = own.and_then(|t| t.own).unwrap_or(Spend::No);
    let fixed = own.is_some_and(|t| t.two);
    if fixed {
        // CR 107.3b, 118.9: {2} instead of the mana cost leaves X no choice but 0.
        spell.x = 0;
        spell.cost = pay_two(spell.cost);
    }
    memo.held = any;
    // CR 118.9a: {2} instead of the mana cost is an alternative cost, and no second one is paid.
    let castable = if fixed {
        super::printed_testable(cx, seat, (slot, card), &spell, memo, true, 0).unwrap_or(false)
    } else {
        super::own_ways(cx, seat, (slot, card, 0), &spell, memo)
    };
    memo.held = Spend::No;
    if !castable {
        return true;
    }
    let face = match any {
        _ if fixed => HELD_FACE_TWO,
        Spend::No => 0,
        Spend::Colour => HELD_FACE_COLOUR,
        Spend::Type => HELD_FACE,
    };
    sink.push(code(class::CAST, operand(slot, face, super::EXILE_PERMIT)))
}

/// The cost rather than its mana cost, or beside it, that a permission names for the card in `slot` as its face `face`
/// (CR 118.8, 118.9).
pub(super) fn cost_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Option<RecAt> {
    rows(cx, seat, at)?.cost
}

/// Pushes the cast of `(slot, card)` as its face `face`, with the face nibble `nibble`, for the cost that a permission
/// names, when it is castable now (CR 118.9, 601.3); `false` when the sink is full. A card with no mana cost is cast so
/// too (CR 118.6a).
pub(super) fn for_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    (nibble, face): (u8, u8),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some(at) = cost_of(cx, seat, (slot, face)) else {
        return true;
    };
    let Some(spell) = prog.spell(card, face) else {
        return true;
    };
    let id = (slot, card, face);
    let own = |cx: &mut Ctx<'_, '_, J, L, G, C>,
               memo: &mut Listing<MODS, FLEX>,
               spell: &Spell<'_>| { super::own_ways(cx, seat, id, spell, memo) };
    let castable = cost::castable(
        cx,
        seat,
        (slot, card, face),
        (&spell, false),
        memo,
        (at, own),
    );
    !castable.unwrap_or(false)
        || sink.push(code(
            class::CAST,
            operand(slot, nibble, super::EXILE_PERMIT),
        ))
}

/// Writes in the new `Cast` frame at the top the cost of the permission that `seat` casts the card in `slot` by, as its
/// face `face` ([`price::COST`]).
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn take_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Result<(), StepError> {
    let cost = cost_of(cx, seat, at).ok_or(StepError::OutOfRange)?;
    let f = cx.top().ok_or(StepError::OutOfRange)?;
    cost::take(cx, f, cost)
}

/// Writes in the new `Cast` frame at the top the cost at `at`.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn take_at<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: RecAt,
) -> Result<(), StepError> {
    let f = cx.top().ok_or(StepError::OutOfRange)?;
    cost::take(cx, f, at)
}

/// Whether a permission lets `seat` cast the card in `slot`, which has morph or disguise, face down (CR
/// 702.37c, 708.4: from wherever it may be cast, at a face-down spell's timing). A cast for {2}
/// (CR 701.65a) names its own cost and offers none.
pub(super) fn face_down<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    // Engine point (CR 702.37c): a card in exile cast by a permission is
    // offered no face-down cast.
    !gx_state::mutant::on("exile-permit-face-down-unoffered")
        && !held_two(cx, seat, (slot, 0))
        && names(cx, seat, (slot, 0))
}

/// The cost beside its own of a cast of the card in `slot` by the only permission `seat` has for it (CR 601.2f); `None`
/// where one lets it be cast for its own cost alone.
pub(super) fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Option<RecAt> {
    let at = cost_of(cx, seat, (slot, 0))?;
    let added = at.of(cx.env.derive.prog).is_some_and(|c| c.added());
    (added && !names(cx, seat, (slot, 0))).then_some(at)
}

/// Whether a permission on the card in `slot` lets `seat` cast it as its face `face` for {2} (CR 701.65a).
pub(super) fn held_two<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> bool {
    rows(cx, seat, at).is_some_and(|t| t.two)
}

/// How the permissions on the card in `slot` let `seat` spend mana to cast it as its face `face` (CR
/// 601.3e, 609.4b).
pub(in crate::control::cast) fn held_any<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Spend {
    rows(cx, seat, at).and_then(|t| t.own).unwrap_or(Spend::No)
}

/// The [`price`] (`ANY_TYPE`, `ANY_COLOUR`, or `OWN`) that a held permission gives a cast of
/// `(slot, face)` in `cast_as` when the mode itself does not carry it (CR 609.4b, 702.162a).
/// Listing and cast start both ask [`held_any`] with the same `(slot, face)`.
pub(in crate::control::cast) fn held_price<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, cast_as): (u16, u8, u8),
) -> u16 {
    if matches!(
        cast_as,
        HELD_CAST_AS
            | HELD_CAST_AS_COLOUR
            | HELD_CAST_AS_TWO
            | super::FLASHBACK
            | super::YARD
            | super::TOP
            | super::FREE_HAND
            | super::GRAVE_TYPE
            | super::RETRACE
            | super::JUMP_START
            | super::escape::CAST_AS
            | super::given::CAST_AS
            | super::foretell::CAST_AS
            | super::plot::CAST_AS
    ) {
        return price::OWN;
    }
    let r = cx.g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return price::OWN;
    };
    if s.zone != zone::exile(r.n) && !in_graveyard(s.zone, r.n) {
        return price::OWN;
    }
    // CR 702.146a: disturb is the card's own graveyard permission, not a held permission's cast.
    if cast_as == cast_as::TRANSFORMED
        && s.zone != zone::exile(r.n)
        && super::disturb::record(cx.env.derive.prog, s.card).is_some()
    {
        return price::OWN;
    }
    match held_any(cx, seat, (slot, face)) {
        Spend::Type => price::ANY_TYPE,
        Spend::Colour => price::ANY_COLOUR,
        Spend::No => price::OWN,
    }
}

/// How the spell in `slot` was cast under a held permission that lets mana of
/// any type or colour pay for it (CR 609.4b).
pub(in crate::control::cast) fn paid_any<G: GameStore>(g: &mut G, slot: u16) -> Spend {
    let Some(mode) = g.regions().slots.get(usize::from(slot)).map(|s| s.cast_as) else {
        return Spend::No;
    };
    match mode {
        HELD_CAST_AS => Spend::Type,
        HELD_CAST_AS_COLOUR => Spend::Colour,
        _ => spend_of(priced(g, (slot, mode))),
    }
}

/// How a cast at `price` lets mana be spent on it (CR 609.4b).
pub(super) const fn spend_of(price: u16) -> Spend {
    match price {
        price::ANY_TYPE => Spend::Type,
        price::ANY_COLOUR => Spend::Colour,
        _ => Spend::No,
    }
}

/// Whether the spell in `slot` was cast for {2} instead of its mana cost (CR 701.65a): it
/// has no X to choose, as a spell cast without paying its mana cost has none (CR 107.3b,
/// 118.9).
pub(in crate::control::cast) fn paid_two<G: GameStore>(g: &mut G, slot: u16) -> bool {
    for_two(g, slot) && !gx_state::mutant::on("held-cast-for-two-announces-x")
}

/// Whether the spell in `slot` was cast for {2} instead of its mana cost, or as a half or an inset for the
/// miracle its card was given ([`instead`]).
pub(in crate::control::cast) fn for_two<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let mode = g.regions().slots.get(usize::from(slot)).map(|s| s.cast_as);
    mode.is_some_and(|m| {
        m == HELD_CAST_AS_TWO || matches!(priced(g, (slot, m)), price::TWO | price::MIRACLE)
    })
}

/// What the spell in `slot`, one of [`for_two`], pays in place of its mana cost `cost` (CR 118.9).
pub(super) fn instead<G: GameStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
    cost: Pips,
) -> Pips {
    super::madness::given(g, prog, slot, cost).unwrap_or_else(|| pay_two(cost))
}

/// A held cast with mana of any type (face nibble [`HELD_FACE`] under the
/// impulse mode) is face 0 cast as [`HELD_CAST_AS`]; any other is unchanged.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == super::EXILE_PERMIT && face == HELD_FACE_TWO {
        (0, HELD_CAST_AS_TWO)
    } else if cast_as == super::EXILE_PERMIT && face == HELD_FACE {
        (0, HELD_CAST_AS)
    } else if cast_as == super::EXILE_PERMIT && face == HELD_FACE_COLOUR {
        (0, HELD_CAST_AS_COLOUR)
    } else {
        (face, cast_as)
    }
}

/// The turn sweep (CR 514.2): at a turn's beginning, promotes the rows whose
/// seat has reached its next turn and frees every row whose window has ended
/// or whose card is no longer the object it marked (CR 400.7).
#[cold]
#[inline(never)]
pub(crate) fn sweep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    // Most games hold no such mark: one pass over the used rows says so.
    if !any(cx.g) {
        return Ok(());
    }
    pass(cx, Point::Turn)
}

/// What `at` begins and ends of the active player's permissions (CR 611.2a): one flag of a program
/// without them.
#[inline]
pub(crate) fn at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Point,
) -> Result<(), StepError> {
    if some_permission(cx) {
        pass(cx, at)
    } else {
        Ok(())
    }
}

/// Whether some card has the mark of a permission: one test for a program without them.
#[inline]
pub(crate) fn some_permission<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    cx.env.derive.prog.side_flags() & gx_prog::side::flag(gx_prog::side::PERMIT) != 0
        && crate::marks::any_mark(cx.g, PLAY_PERMIT)
}

/// Frees the rows that are over at `at`, then gives those that go on their new value.
#[cold]
#[inline(never)]
fn pass<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Point,
) -> Result<(), StepError> {
    let mut batch = None;
    let rows = cx.g.regions().links.len();
    // First what is over, then what goes on: a row whose last turn begins now is not over by it.
    // Each pass handles one row, which is due no more after it.
    for ending in [true, false] {
        for _ in 0..rows {
            let Some((row, promote)) = due(cx, (ending, at)) else {
                break;
            };
            let b = match batch {
                Some(b) => b,
                None => {
                    let b = cx.batch()?;
                    batch = Some(b);
                    b
                }
            };
            renew(cx, (row, promote), b)?;
        }
    }
    Ok(())
}

/// Frees row `row`, or gives it the value it goes on with.
fn renew<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (row, promote): (usize, Option<Promoted>),
    b: u16,
) -> Result<(), StepError> {
    let clear = Event::new(K::LinkClear, b).with_c(row as u32);
    cx.emit_with(&clear, &[])?;
    let Some((owner, v)) = promote else {
        return Ok(());
    };
    // A card may have more than one permission: each row is known by its value.
    let set = Event::new(K::LinkSet, b)
        .with_a(owner)
        .with_b(u32::from(PLAY_PERMIT) | u32::from(v) << 16)
        .with_cause(gx_state::event::emit::LINK_BY_VALUE);
    cx.emit_with(&set, &[])?;
    Ok(())
}

/// A permission that goes on with another value: its owner and that value.
type Promoted = (u32, u16);

/// The first row the sweep must act on: its index and, for a promotion, what it
/// becomes; `None` in the second place frees the row. `ending`: only rows that are over, else only
/// those that go on with another value.
fn due<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (ending, at): (bool, Point),
) -> Option<(usize, Option<Promoted>)> {
    let gone = (0..crate::exec::seats(cx.g) as u8).fold(0, |m, s| {
        m | u8::from(crate::exec::each::left(cx.g, s)) << s
    });
    let prog = cx.env.derive.prog;
    let r = cx.g.regions_ref();
    let active = r.turn_plan.active;
    let exile = zone::exile(r.n);
    for i in used_rows(r.links_free, r.links.len()) {
        let rec = r.links.get(i)?;
        let o = ObjRef::from_u32(rec.owner);
        let there = r.slots.get(usize::from(o.slot)).is_some_and(|s| {
            s.incarnation == o.incarnation && (s.zone == exile || in_graveyard(s.zone, r.n))
        });
        let next = match rec.link {
            PLAY_PERMIT if at != Point::Turn => super::permit::passed(&r, prog, rec, at),
            PLAY_PERMIT => super::permit::turned(prog, rec, there, (active, gone)),
            _ if at != Point::Turn => Turned::Stays,
            // A foretold, plotted or warped card that moved is a new object (CR 400.7).
            FORETOLD | PLOTTED | WARPED if !there => Turned::Ends,
            _ => Turned::Stays,
        };
        match next {
            Turned::Ends if ending => return Some((i, None)),
            Turned::Last(v) if !ending => return Some((i, Some((rec.owner, v)))),
            _ => {}
        }
    }
    None
}

/// Whether the links pool holds an impulse permission, a foretold mark or a
/// plotted one (`origin::list`'s quick test).
/// One pass over the pool's used rows, as `marks::any_mark` makes for one id.
pub(in crate::control) fn any<G: GameStore>(g: &mut G) -> bool {
    let r = g.regions();
    !step::none_used(r.links_free, r.links.len())
        && used_rows(r.links_free, r.links.len()).any(|i| {
            r.links.get(i).is_some_and(|rec| {
                matches!(
                    rec.link,
                    PLAY_PERMIT | FORETOLD | PLOTTED | WARPED | PREPARED_COPY
                )
            })
        })
}

/// Adds the lands in exile a mark lets `seat` play to `walk` (CR 305.1); one bitmap
/// test when no card holds a permission.
pub(in crate::control) fn lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    if crate::marks::any_mark(cx.g, PLAY_PERMIT) {
        super::permit::slots(cx, seat, true, walk);
    }
}
