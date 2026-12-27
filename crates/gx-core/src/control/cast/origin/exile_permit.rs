//! `gx-core::control::cast::origin::exile_permit`: a card in exile its
//! controller may play for a time (CR 406.1, 601.2, 305.1, 611.2a, 513.1).
//!
//! A resolving "exile the top cards of your library; you may play them
//! until ..." marks each exiled card (`IMPULSE_EXILE`,
//! `marks::link::EXILE_PERMIT`): the row's owner is the card's `ObjRef`, so
//! the permission dies with the object (CR 400.7: a card that leaves exile
//! and comes back is a new one), and its value packs the seat that may play
//! it, the window and the turn it opened in ([`value`]):
//!
//! | mode | meaning | valid |
//! |---|---|---|
//! | [`THIS_TURN`] | until the end of turn `t` | while the turn is `t` |
//! | [`NEXT_TURN`] | until the end of the seat's next turn | now, until the turn sweep promotes it to `THIS_TURN` when the seat's next turn begins |
//! | [`NEXT_END`] | until the seat's next end step | now, until the sweep promotes it to `TURN_END` when the seat's next turn begins |
//! | [`TURN_END`] | until the end step of turn `t` begins (CR 513.1) | while the turn is `t` and its step is before the end step |
//!
//! A window that opens during the seat's own turn before its end step and
//! says "your next end step" is that turn's end step, so [`window`] opens it
//! as `TURN_END`. A turn that begins is any turn (an extra one, a seat that
//! skipped one): the sweep promotes at the first turn of the seat after the
//! row's own, and frees every row whose window has ended or whose card has
//! left exile.
//!
//! **A permission held while the card stays in exile** (CR 611.2a, 400.7): its
//! own mark, `marks::link::EXILE_HELD` (`IMPULSE_EXILE` window 3), holds the
//! seat that may play, `cast only` and `mana of any type` ([`held_value`]) and
//! no window: the sweep frees it when the card is no longer the object it
//! marked. A card with both marks is listed once; `cast only` is never a land
//! play. A cast under `any type` is listed with every coloured pip made
//! generic, with face nibble [`HELD_FACE`] that [`begin`] turns into cast-as
//! mode [`HELD_CAST_AS`], so the payment prices this cast alone (CR 609.4b;
//! "spend this mana only on" stays, CR 106.6).
//!
//! A held row may also name one of the program's watches (#4402, "during any
//! turn you attacked with a token"): it is offered only while the seat's tally
//! of that watch (`act::tally`, cleared as a turn begins) is at least 1, asked
//! for a row that names one; a row that names none costs nothing more.
//!
//! The listing offers a permitted nonland card as a cast at its own mana
//! cost with its normal timing (cast-as mode [`super::EXILE_PERMIT`]; the
//! same printed tests as a graveyard permission, CR 601.2f, 601.3) and a
//! permitted land as the turn's land play (`control::land`, CR 305.1, 305.2:
//! it uses a land drop, so none is offered when none is left).
//!
//! Cost: nothing when the links pool holds no `EXILE_PERMIT` row (one bitmap
//! test per listing); else one pass over the pool's used rows.

use gx_prog::spell::impulse_bits::held;
use gx_prog::spell::tally::WATCH_FROM;
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

use super::super::{Listing, SlotWalk, operand};
use super::permit::Turned;
use super::spend::Spend;
use super::top_permit::generic;
use crate::control::land::land_faces;
use crate::control::{Ctx, GameStore, StepError, step};
use crate::legal::{Sink, class, code};
use crate::marks::link::{
    EXILE_HELD, EXILE_PERMIT, FORETOLD, PLAY_PERMIT, PLOTTED, PREPARED_COPY, WARPED,
};
use crate::marks::used_rows;

/// Until the end of the turn the row opened in.
pub const THIS_TURN: u8 = 0;
/// Until the end of the seat's next turn, which has not begun.
pub const NEXT_TURN: u8 = 1;
/// Until the seat's next end step, which has not begun.
pub const NEXT_END: u8 = 2;
/// Until the end step of the turn the row opened in begins.
pub const TURN_END: u8 = 3;

/// The held mark's `cast only` and `mana of any type` bits.
const HELD_CAST_ONLY: u16 = held::CAST_ONLY.mask();
const HELD_ANY: u16 = held::ANY_TYPE.mask();
const HELD_COLOUR: u16 = held::ANY_COLOUR.mask();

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

/// An airbent card's held value: its owner `seat` may cast it, never play it as a
/// land, paying {2} (CR 701.65a). The positions are `impulse_bits::held`.
pub(crate) const fn airbend_value(seat: u8) -> u16 {
    held_value(seat, true, Spend::No, 0) | held::PAY_TWO.mask()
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

/// Whether zone `z` is a graveyard at `n` seats: a card `MAY_PLAY` marked there
/// is played from it as a card in exile is (CR 305.1, 601.3). A mark names one
/// object, so a card that moved on is never read as this one (CR 400.7).
pub(super) const fn in_graveyard(z: u8, n: usize) -> bool {
    (z as usize) < 3 * n && z % 3 == 2
}

/// The land card type bit (02-signature order).
const LAND: u16 = 1 << 8;

/// The bit of a timed row's value that lets the card be cast but never played
/// as a land ("you may cast spells from among those cards", CR 601.2, 305.1).
const CAST_ONLY: u16 = 1 << 15;

/// A row's value: the `seat` (3 bits) that may play the card, its `mode` (2
/// bits), the low 10 bits of the `turn` it is valid in and, in the top bit,
/// whether it is cast only ([`CAST_ONLY`]).
pub const fn value(seat: u8, mode: u8, turn: u32) -> u16 {
    (seat & 7) as u16 | ((mode & 3) as u16) << 3 | ((turn & 0x3FF) as u16) << 5
}

/// A held row's value: the `seat` (3 bits), `cast_only`, how mana is spent, and
/// the `watch` (0 none, else the program's watch plus one: the permission holds
/// only in a turn the seat's tally of that watch is at least 1, #4402). The
/// positions are `gx_prog::spell::impulse_bits::held`.
pub(crate) const fn held_value(seat: u8, cast_only: bool, spend: Spend, watch: u8) -> u16 {
    let how = match spend {
        Spend::No => 0,
        Spend::Type => HELD_ANY,
        Spend::Colour => HELD_COLOUR,
    };
    held::SEAT.put(seat as u16)
        | held::CAST_ONLY.put(cast_only as u16)
        | how
        | held::WATCH.put(watch as u16)
}

/// Whether a held row's value `v` holds in this turn for its seat: it names no
/// watch, or the seat's tally of it (`history`, one row a seat) is at least 1.
fn held_now(v: u16, history: &[[u16; 64]]) -> bool {
    let w = usize::from(held::WATCH.get(v));
    // The wrong engine (`held-permit-condition-ignored`) never asks.
    if w == 0 || gx_state::mutant::on("held-permit-condition-ignored") {
        return true;
    }
    history
        .get(usize::from(held::SEAT.get(v)))
        .and_then(|row| row.get(usize::from(WATCH_FROM) + w - 1))
        .is_some_and(|&n| n >= 1)
}

/// The mode and turn bits of a row's value.
const fn parts(v: u16) -> (u8, u32) {
    (((v >> 3) & 3) as u8, ((v >> 5) & 0x3FF) as u32)
}

/// The value a window opens with (CR 611.2a, 513.1): `until` is the
/// `IMPULSE_EXILE` window operand (0 this turn, 1 the end of the seat's next
/// turn, 2 its next end step), opened for `seat` in turn `turn` (the active
/// seat `active`, at step `cursor`).
pub const fn window(
    until: u8,
    seat: u8,
    (turn, active, cursor): (u32, u8, u8),
    cast_only: bool,
) -> u16 {
    let mode = match until {
        1 => NEXT_TURN,
        2 if active == seat && cursor < step::id::END => TURN_END,
        2 => NEXT_END,
        _ => THIS_TURN,
    };
    value(seat, mode, turn) | if cast_only { CAST_ONLY } else { 0 }
}

/// Whether a row's value `v` is a permission for `seat` now, in turn `turn`
/// at step `cursor`.
fn valid(v: u16, seat: u8, turn: u32, cursor: u8) -> bool {
    if (v & 7) as u8 != seat {
        return false;
    }
    if outlives() {
        return true;
    }
    let (mode, t) = parts(v);
    match mode {
        THIS_TURN => t == turn & 0x3FF,
        TURN_END => t == turn & 0x3FF && cursor < step::id::END,
        _ => true,
    }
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

/// Inserts `owner`'s slot into `walk` when it is still in exile or a graveyard
/// with its current incarnation and matches `lands`.
#[inline(always)]
fn insert_permit_slot(
    prog: &dyn gx_view::derive::Program,
    slots: &[Slot],
    (exile, n_seats, lands): (u8, usize, bool),
    owner: u32,
    walk: &mut SlotWalk,
) {
    let o = ObjRef::from_u32(owner);
    if let Some(s) = slots.get(usize::from(o.slot))
        && s.incarnation == o.incarnation
        && (s.zone == exile || in_graveyard(s.zone, n_seats))
        && (if lands {
            land_faces(prog, prog.features().faces, s.card) != 0
        } else {
            prog.face(s.card, 0).types & LAND == 0
        })
    {
        walk.insert(o.slot);
    }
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

/// Whether an `EXILE_PERMIT` row is live for `seat` and allowed as `lands` (CR 305.1).
#[inline(always)]
fn permit_valid(value: u16, seat: u8, (turn, cursor): (u32, u8), lands: bool) -> bool {
    // Engine point (CR 305.1): wrong, a cast-only timed permission plays lands.
    valid(value, seat, turn, cursor)
        && !(lands
            && value & CAST_ONLY != 0
            && !gx_state::mutant::on("cast-only-timed-permit-plays-lands"))
}

/// Processes one link row inside [`slots`], returning its id when other files read it: a
/// `PREPARED_COPY` or a `PLAY_PERMIT`; else 0.
#[inline(always)]
fn visit_slot_link<M>(
    prog: &dyn gx_view::derive::Program,
    r: &gx_state::event::Regions<'_, M>,
    (seat, exile, lands, check_warped): (u8, u8, bool, bool),
    (link, value, owner): (u16, u16, u32),
    walk: &mut SlotWalk,
) -> u16 {
    let (turn, cursor) = (r.turn_plan.turn_no, r.turn_plan.cursor);
    match link {
        EXILE_PERMIT if permit_valid(value, seat, (turn, cursor), lands) => {
            insert_permit_slot(prog, r.slots, (exile, r.n, lands), owner, walk);
        }
        EXILE_HELD
            if (value & 7) as u8 == seat
                && !(lands && value & HELD_CAST_ONLY != 0)
                && held_now(value, &*r.history) =>
        {
            insert_permit_slot(prog, r.slots, (exile, r.n, lands), owner, walk);
        }
        FORETOLD if !lands && super::foretell::later(value, seat, turn) => {
            insert_exile_slot(r.slots, exile, owner, walk);
        }
        PLOTTED if !lands && super::plot::later(value, seat, turn) => {
            insert_exile_slot(r.slots, exile, owner, walk);
        }
        WARPED if check_warped && warped_later(value, seat, turn) => {
            insert_exile_slot(r.slots, exile, owner, walk);
        }
        PREPARED_COPY if !lands => return PREPARED_COPY,
        PLAY_PERMIT => return PLAY_PERMIT,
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
    let has_any = {
        let r = cx.g.regions();
        !step::none_used(r.links_free, r.links.len())
    };
    if !has_any {
        return;
    }
    let prog = cx.env.derive.prog;
    let check_warped = !lands && prog.has_alt_riders();
    let (mut has_prepared, mut has_rows) = (false, false);
    {
        let r = cx.g.regions();
        let exile = zone::exile(r.n);
        for i in used_rows(r.links_free, r.links.len()) {
            if let Some(rec) = r.links.get(i) {
                let other = visit_slot_link(
                    prog,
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

/// [`slots`] of the impulse permissions alone.
fn permitted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lands: bool,
) -> SlotWalk {
    let mut walk = SlotWalk::empty();
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let (turn, cursor) = (r.turn_plan.turn_no, r.turn_plan.cursor);
    let exile = zone::exile(r.n);
    for i in used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        let ok = match rec.link {
            EXILE_PERMIT => permit_valid(rec.value, seat, (turn, cursor), lands),
            // CR 611.2a: no window; a land play only without `cast only`.
            EXILE_HELD => {
                (rec.value & 7) as u8 == seat
                    && !(lands && rec.value & HELD_CAST_ONLY != 0)
                    && held_now(rec.value, &*r.history)
            }
            _ => false,
        };
        if ok {
            insert_permit_slot(prog, r.slots, (exile, r.n, lands), rec.owner, &mut walk);
        }
    }
    walk
}

/// Whether a permission to play the card itself at its own cost, timed or held, names face `face`
/// of the nonland card in `slot` for `seat` now: not a foretold, plotted or warped card's own.
pub(super) fn names<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> bool {
    super::foretell::holds(permitted(cx, seat, false), slot)
        || rows(cx, seat, (slot, face)).is_some_and(|t| t.own.is_some())
}

/// What the program's permissions on the card in `slot` let `seat` do with its face `face`
/// ([`super::permit::terms`]). One bitmap test when no link row is used.
fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Option<super::permit::Terms> {
    (crate::marks::any_mark(cx.g, PLAY_PERMIT))
        .then(|| super::permit::terms(cx, seat, at))
        .flatten()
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
    if !face_down(cx, seat, (slot, card), sink, memo) {
        return false;
    }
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
        if !names(cx, seat, (slot, 0)) && !warped(cx, seat, slot) {
            return true;
        }
    }
    let prog = cx.env.derive.prog;
    if prog.face(card, 0).no_cost {
        return true;
    }
    let Some(mut spell) = prog.spell(card, 0) else {
        return true;
    };
    // CR 609.4b: a held permission that lets mana of any type pay prices every
    // coloured pip as generic, and its cast says so.
    let any = held_any(cx, seat, slot);
    let fixed = held_two(cx, seat, slot);
    spell.cost = if fixed {
        // CR 107.3b, 118.9: {2} instead of the mana cost leaves X no choice but 0.
        spell.x = 0;
        pay_two(spell.cost)
    } else {
        generic(spell.cost, any)
    };
    let castable = super::printed_testable(cx, seat, (slot, card), &spell, memo, true, 0)
        .unwrap_or(false)
        || (prog.has_casting()
            && super::alt_cast::alt_castable(cx, seat, slot, (card, true), 0, memo, false)
                .unwrap_or(false));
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

/// Pushes the face-down cast of the permitted card `(slot, card)` when its
/// program says it has one and the {3} is payable now (CR 702.37c, 708.4: a
/// card with morph may be cast face down from wherever it may be cast, so from
/// exile under an impulse permission too, at the card's normal timing); `false`
/// when the sink is full. It sorts before the cast at the card's own cost
/// (mode `FACE_DOWN` under [`super::EXILE_PERMIT`]'s). A cast for {2}
/// (CR 701.65a) names its own cost and offers none.
fn face_down<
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
    // Engine point (CR 702.37c): a card in exile cast by a permission is
    // offered no face-down cast.
    if !cx.env.derive.prog.has_face_down_cast(card)
        || gx_state::mutant::on("exile-permit-face-down-unoffered")
        || held_two(cx, seat, slot)
    {
        return true;
    }
    if !names(cx, seat, (slot, 0)) {
        return true;
    }
    !super::super::facedown::castable(cx, seat, (slot, card), memo)
        || sink.push(code(
            class::CAST,
            operand(slot, 0, gx_state::event::emit::cast_as::FACE_DOWN),
        ))
}

/// Whether a live `EXILE_HELD` row of the card in `slot` lets `seat` cast it for
/// {2} (CR 701.65a). One bitmap test when none is held.
pub(super) fn held_two<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    if !crate::marks::any_mark(cx.g, EXILE_HELD) {
        return false;
    }
    let r = cx.g.regions();
    let exile = zone::exile(r.n);
    used_rows(r.links_free, r.links.len()).any(|i| {
        r.links.get(i).is_some_and(|rec| {
            let o = ObjRef::from_u32(rec.owner);
            rec.link == EXILE_HELD
                && (rec.value & 7) as u8 == seat
                && rec.value & held::PAY_TWO.mask() != 0
                && o.slot == slot
                && r.slots
                    .get(usize::from(o.slot))
                    .is_some_and(|s| s.incarnation == o.incarnation && s.zone == exile)
        })
    })
}

/// How a live `EXILE_HELD` row of the card in `slot` lets `seat` spend mana to
/// cast it (CR 609.4b). One bitmap test when none is held.
pub(in crate::control::cast) fn held_any<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Spend {
    let row = rows(cx, seat, (slot, 0))
        .and_then(|t| t.own)
        .unwrap_or(Spend::No);
    if !crate::marks::any_mark(cx.g, EXILE_HELD) {
        return row;
    }
    let r = cx.g.regions();
    let exile = zone::exile(r.n);
    used_rows(r.links_free, r.links.len()).fold(row, |best, i| {
        let how = r.links.get(i).map_or(Spend::No, |rec| {
            let o = ObjRef::from_u32(rec.owner);
            let live = rec.link == EXILE_HELD
                && (rec.value & 7) as u8 == seat
                // The wrong engine (`held-permit-any-mana-everywhere`) gives the
                // bit of one card to every card of the seat.
                && (o.slot == slot || gx_state::mutant::on("held-permit-any-mana-everywhere"))
                && r.slots
                    .get(usize::from(o.slot))
                    .is_some_and(|s| s.incarnation == o.incarnation && s.zone == exile);
            if live {
                Spend::of(rec.value & HELD_ANY != 0, rec.value & HELD_COLOUR != 0)
            } else {
                Spend::No
            }
        });
        best.max(how)
    })
}

/// How the spell in `slot` was cast under a held permission that lets mana of
/// any type or colour pay for it (CR 609.4b).
pub(in crate::control::cast) fn paid_any<G: GameStore>(g: &mut G, slot: u16) -> Spend {
    match g.regions().slots.get(usize::from(slot)).map(|s| s.cast_as) {
        Some(HELD_CAST_AS) => Spend::Type,
        Some(HELD_CAST_AS_COLOUR) => Spend::Colour,
        _ => Spend::No,
    }
}

/// Whether the spell in `slot` was cast for {2} instead of its mana cost (CR 701.65a): it
/// has no X to choose, as a spell cast without paying its mana cost has none (CR 107.3b,
/// 118.9).
pub(in crate::control::cast) fn paid_two<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let s = g.regions().slots.get(usize::from(slot));
    s.is_some_and(|s| s.cast_as == HELD_CAST_AS_TWO)
        && !gx_state::mutant::on("held-cast-for-two-announces-x")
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
    let mut batch = None;
    let rows = cx.g.regions().links.len();
    // First what is over, then what goes on: a row whose last turn begins now is not over by it.
    // Each pass handles one row, which is due no more after it.
    for ending in [true, false] {
        for _ in 0..rows {
            let Some((row, promote)) = due(cx, ending) else {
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
    let Some((id, owner, v)) = promote else {
        cx.emit_with(&clear, &[])?;
        return Ok(());
    };
    let set = Event::new(K::LinkSet, b)
        .with_a(owner)
        .with_b(u32::from(id) | u32::from(v) << 16);
    if id == PLAY_PERMIT {
        // A card may have more than one: each row is known by its value.
        cx.emit_with(&clear, &[])?;
        cx.emit_with(&set.with_cause(gx_state::event::emit::LINK_BY_VALUE), &[])?;
    } else {
        cx.emit_with(&set, &[])?;
    }
    Ok(())
}

/// Whether a foretold, plotted, warped or held row is over: its card left exile
/// and is a new object (CR 400.7); a held one ends on that alone (CR 611.2a).
fn over(link: u16, there: bool) -> bool {
    matches!(link, FORETOLD | PLOTTED | WARPED | EXILE_HELD) && !there
        || link == EXILE_HELD && gx_state::mutant::on("held-permit-ends-with-turn")
}

/// A row that goes on with another value: its id, its owner and that value.
type Promoted = (u16, u32, u16);

/// The first row the sweep must act on: its index and, for a promotion, what it
/// becomes; `None` in the second place frees the row. `ending`: only rows that are over, else only
/// those that go on with another value.
fn due<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ending: bool,
) -> Option<(usize, Option<Promoted>)> {
    let gone = (0..crate::exec::seats(cx.g) as u8).fold(0, |m, s| {
        m | u8::from(crate::exec::each::left(cx.g, s)) << s
    });
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let (turn, active) = (r.turn_plan.turn_no, r.turn_plan.active);
    let exile = zone::exile(r.n);
    for i in used_rows(r.links_free, r.links.len()) {
        let rec = r.links.get(i)?;
        let o = ObjRef::from_u32(rec.owner);
        let there = r.slots.get(usize::from(o.slot)).is_some_and(|s| {
            s.incarnation == o.incarnation && (s.zone == exile || in_graveyard(s.zone, r.n))
        });
        let next = match rec.link {
            EXILE_PERMIT => timed(rec.value, there, (turn, active)),
            PLAY_PERMIT => super::permit::turned(prog, rec, there, (active, gone)),
            link if over(link, there) => Turned::Ends,
            _ => Turned::Stays,
        };
        match next {
            Turned::Ends if ending => return Some((i, None)),
            Turned::Last(v) if !ending => return Some((i, Some((rec.link, rec.owner, v)))),
            _ => {}
        }
    }
    None
}

/// What the beginning of turn `turn` of `active` does to an `EXILE_PERMIT` row of value `v`; `there`:
/// its card is still the one it marked (CR 400.7).
fn timed(v: u16, there: bool, (turn, active): (u32, u8)) -> Turned {
    if !there {
        return Turned::Ends;
    }
    let ((mode, t), seat) = (parts(v), (v & 7) as u8);
    let earlier = t != turn & 0x3FF;
    let to = |mode| Turned::Last(value(seat, mode, turn) | v & CAST_ONLY);
    match mode {
        THIS_TURN | TURN_END if earlier && !outlives() => Turned::Ends,
        NEXT_TURN if earlier && seat == active => to(THIS_TURN),
        NEXT_END if earlier && seat == active => to(TURN_END),
        _ => Turned::Stays,
    }
}

/// Whether the links pool holds an impulse permission, a foretold mark or a
/// plotted one (`origin::list`'s quick test).
/// One pass over the pool's used rows, as `marks::any_mark` makes for one id.
pub(in crate::control) fn any<G: GameStore>(g: &mut G) -> bool {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    used_rows(r.links_free, r.links.len()).any(|i| {
        r.links.get(i).is_some_and(|rec| {
            matches!(
                rec.link,
                EXILE_PERMIT
                    | EXILE_HELD
                    | PLAY_PERMIT
                    | FORETOLD
                    | PLOTTED
                    | WARPED
                    | PREPARED_COPY
            )
        })
    })
}

/// Adds `seat`'s permitted lands in exile to `walk` (CR 305.1); one bitmap
/// test when no card holds a permission.
pub(in crate::control) fn lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    if ![EXILE_PERMIT, EXILE_HELD, PLAY_PERMIT]
        .iter()
        .any(|&id| crate::marks::any_mark(cx.g, id))
    {
        return;
    }
    slots(cx, seat, true, walk);
}

/// The engine point of the `ImpulseWindowOutlives` mutant: a window that does
/// not end. One site, read by the listing and the sweep.
fn outlives() -> bool {
    gx_state::mutant::on("impulse-window-outlives")
}
