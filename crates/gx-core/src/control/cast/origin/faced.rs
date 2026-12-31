//! `gx-core::control::cast::origin::faced`: the casts of a card whose layout is
//! not the plain one, from a zone where a permission lets it be cast.
//!
//! The face a card shows (face 0) is cast by every permission as a plain card's
//! is, so [`codes`] leaves it to `others`: a transforming card's front (CR
//! 712.8), a modal card's (712.8b), an Adventurer or Omen card itself (716.3),
//! a card with bestow or a prototype card cast the normal way (702.103a, 719.3).
//! What it adds, before those, are the other ways to cast the card:
//!
//! - under a permission to play the card (`exile_permit`) or a rule of the turn
//!   to cast from the graveyard (`turn_permit`), each further face a cast from the
//!   hand offers ([`faces::options`]) but a fused one, which only a hand allows
//!   (CR 702.102a): the other face of a modal card unless it is a
//!   land, either half of a split card (709.3) or of a Room, the Adventure or
//!   Omen, the card bestowed or prototyped. Their operand is the hand cast's, face
//!   and cast-as mode, since the spell is the same one;
//! - the aftermath half of a split card in a graveyard (702.127a);
//! - the copy of a prepared permanent's prepare spell (`prepared`).
//!
//! A face cast without paying its mana cost, by such a permission or as a plotted
//! card's (118.9, 702.170d), has the permission's operand with a face nibble of
//! its own ([`FREE`]), which [`begin`] turns into the face, its mode and the
//! frame's flag.
//!
//! So has one under a permission that changes how the cost is paid (mana of any
//! type or colour, {2} instead of the mana cost): the cast frame says which
//! ([`price`]), where the cast-as mode is the face's own.
//!
//! Cost: one layout read a card a permission names; the rest is out of line and
//! runs for a card of another layout alone.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::spell::Spell;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::layout;
use gx_view::derive::Program;

use super::super::{Listing, UNCASTABLE, faces, operand, price};
use super::printed_testable;
use super::spend::Spend;
use super::top_permit::faces::{at_own_cost, option};
use super::top_permit::unpaid;
use super::{
    AFTERMATH, EXILE_PERMIT, aftermath, exile_permit, given, permit, plot, prepared, turn_permit,
};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};

/// The operand's face nibble under [`EXILE_PERMIT`] of a card's option 0 ([`faces::options`]) cast
/// without paying its mana cost; option 1 follows, then the two for each other [`price`] in turn.
/// The third option, the fused spell, is for a hand alone.
const FREE: u8 = 8;
const OPTIONS: u8 = 2;

/// The face, cast-as mode and frame flags that a cast operand `(slot, face nibble, mode)` opens a
/// frame with: a plotted card's or a free permission's cast ([`plot::begin`]), as another face where
/// the nibble names one. Any other operand is unchanged with no flag.
pub(in crate::control::cast) fn begin<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
) -> (u8, u8, u8, u16) {
    if mode == EXILE_PERMIT && face == exile_permit::HELD_FACE_COST {
        return (0, mode, 0, price::COST);
    }
    // CR 601.2f, 702.37c: a face-down cast costs more too by a permission that says so.
    if (face, mode) == (0, cast_as::FACE_DOWN) && exile_permit::beside(cx, seat, slot).is_some() {
        return (0, mode, 0, price::COST);
    }
    if mode != EXILE_PERMIT || face < FREE {
        let (face, mode, flags) = plot::begin(face, mode);
        return (face, mode, flags, price::OWN);
    }
    let prog = cx.env.derive.prog;
    let card = (cx.g.regions().slots.get(usize::from(slot))).map(|s| s.card);
    let yard = exile_permit::from_graveyard(cx.g, slot);
    let (i, price) = ((face - FREE) % OPTIONS, u16::from((face - FREE) / OPTIONS));
    let (paid, flags) = match price {
        price::ANY_TYPE => (exile_permit::HELD_CAST_AS, 0),
        price::ANY_COLOUR => (exile_permit::HELD_CAST_AS_COLOUR, 0),
        price::TWO => (exile_permit::HELD_CAST_AS_TWO, 0),
        _ => {
            let (_, paid, flags) = plot::begin(plot::FACE, mode);
            (paid, flags)
        }
    };
    // A back face has no mode of its own: the permission's stays, and says the price.
    let named = card.and_then(|c| option(prog, (c, yard), i));
    // The nibbles for {2} serve another cost where no permission is for {2} ([`others`]).
    if price == price::TWO
        && let Some((f, own)) = named
        && !exile_permit::held_two(cx, seat, (slot, f))
    {
        // The frame says the price, so the mode is the face's own. Engine point (CR 601.2a, 702.143a): wrong, the back
        // face keeps the permission's, which reads as a foretold card's.
        let back =
            own == cast_as::NORMAL && gx_state::mutant::on("permit-cost-back-face-is-foretold");
        return (f, if back { mode } else { own }, 0, price::COST);
    }
    match named {
        Some((f, own)) if own != cast_as::NORMAL => (f, own, flags, price),
        at => (at.map_or(0, |(f, _)| f), paid, flags, price::OWN),
    }
}

/// The faces of `card` that a permission is asked about: the card itself and, for one of another
/// layout, the other face; a half of a split card or a Room may be its face 2 (CR 601.3e, 709.3).
pub(super) fn faces_of(prog: &dyn Program, card: u16) -> core::ops::Range<u8> {
    match prog.layout(card) {
        layout::NORMAL => 0..1,
        layout::SPLIT | layout::ROOM => 0..3,
        _ => 0..2,
    }
}

/// The faces of `card` that are cast as a spell: a permission to cast it is asked of each, whatever the
/// others are (CR 601.3e, 716.3). A land is played, never cast (CR 305.9), but its Adventure is cast.
pub(super) fn spells_of(prog: &dyn Program, card: u16) -> impl Iterator<Item = u8> + '_ {
    // Engine point (CR 716.3): wrong, a card whose own face is a land is never cast.
    let hidden = prog.face(card, 0).types & UNCASTABLE != 0
        && gx_state::mutant::on("land-hides-its-adventure");
    faces_of(prog, card).filter(move |&f| !hidden && prog.face(card, f).types & UNCASTABLE == 0)
}

/// Pushes the casts of `(slot, card)` that a card of another layout has beside
/// its face 0: `Some(false)` when the sink is full, `Some(true)` when the card is
/// done, `None` when `others` goes on to list its face 0. `recorded` is whether
/// the walk of the seat's own graveyard named it, `permitted` the walk of
/// `exile_permit`, `turned` that of `turn_permit`.
#[cold]
#[inline(never)]
pub(super) fn codes<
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
    (recorded, permitted, turned): (bool, bool, bool),
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> Option<bool> {
    let prog = cx.env.derive.prog;
    let lay = prog.layout(card);
    if permitted && lay == layout::PREPARE && prepared::offered(cx.g, seat, slot) {
        return Some(prepared::push(cx, seat, (slot, card), sink, memo));
    }
    // Engine point (CR 702.103a, 702.160a, 709.3, 716.3): a permission lists no
    // card of another layout.
    if gx_state::mutant::on("permits-list-plain-cards-only") {
        return Some(
            !(recorded && aftermath::has(prog, card))
                || aftermath::push(cx, seat, (slot, card), sink, memo),
        );
    }
    let named = permitted && faces_of(prog, card).any(|f| exile_permit::names(cx, seat, (slot, f)));
    // Engine point (CR 709.3, 716.3): a rule of the turn lists the printed face alone.
    let turned = turned && !gx_state::mutant::on("turn-rule-lists-the-printed-face");
    if (permitted || turned) && !others(cx, seat, (slot, card), lay, sink, memo) {
        return Some(false);
    }
    // A half has no printed face to list it with (CR 709.3).
    if recorded
        && matches!(lay, layout::SPLIT | layout::ROOM)
        && !(given::own_others(cx, seat, (slot, card), (&mut *sink, &mut *memo))
            && given::costed::push(cx, seat, (slot, card), sink, memo)
            && given::push(cx, seat, (slot, card), sink, memo)
            && given::ways(cx, seat, (slot, card), true, (&mut *sink, &mut *memo)))
    {
        return Some(false);
    }
    let yard = recorded || (named && exile_permit::from_graveyard(cx.g, slot));
    if yard && aftermath::has(prog, card) {
        return Some(aftermath::push(cx, seat, (slot, card), sink, memo));
    }
    // CR 709.3: a split card is cast as a half, never as its face 0.
    matches!(lay, layout::SPLIT | layout::ROOM).then_some(true)
}

/// Pushes the casts of `(slot, card)` as each face a permission to play the card
/// adds to its face 0; `false` when the sink is full. Each is tested as the
/// printed cast is, at that face's own cost and timing (CR 601.3e, 709.3a,
/// 712.8c, 719.3).
fn others<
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
    lay: u8,
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let prog = cx.env.derive.prog;
    let flags = if lay == layout::SPLIT {
        prog.split_flags(card)
    } else {
        0
    };
    let yard = exile_permit::from_graveyard(cx.g, slot);
    let all = (0..).zip(faces::options(lay, flags, yard));
    for (i, (face, mode)) in all.filter_map(|(i, o)| Some((i, o?))) {
        // Engine point (CR 702.102a): a permission offers the fused cast too.
        let fused = mode == cast_as::FUSED && !gx_state::mutant::on("permit-offers-fused");
        if (face, mode) == (0, cast_as::NORMAL) || fused {
            continue;
        }
        let printed = prog.face(card, face);
        // CR 305.9: a land face is played, not cast.
        if printed.types & UNCASTABLE != 0 {
            continue;
        }
        let Some(mut spell) = prog.spell(card, face) else {
            continue;
        };
        let at = (slot, card, face);
        if i < OPTIONS
            && !free(
                cx,
                seat,
                at,
                &spell,
                code(class::CAST, operand(slot, FREE + i, EXILE_PERMIT)),
                (sink, memo),
            )
        {
            return false;
        }
        if !for_cost(cx, seat, at, i, (sink, memo)) {
            return false;
        }
        // CR 601.3e: the permission may cover some spells only.
        let own = turn_permit::names(cx, seat, (slot, face)).then_some(price::OWN);
        let Some(price) = exile_permit::price_of(cx, seat, (slot, face)).or(own) else {
            continue;
        };
        let Some(as_) = priced(prog, (slot, card), (i, face, mode), &mut spell, price) else {
            continue;
        };
        // CR 609.4b: how mana may be spent is what the permission says of this face.
        memo.held = exile_permit::spend_of(price);
        let castable = if price == price::TWO {
            printed_testable(cx, seat, (slot, card), &spell, memo, true, face).unwrap_or(false)
        } else {
            super::own_ways(cx, seat, at, &spell, memo)
        };
        memo.held = Spend::No;
        if castable && !sink.push(code(class::CAST, as_)) {
            return false;
        }
    }
    lay != layout::SPLIT || second_permission(cx, seat, (slot, card), sink, memo)
}

/// Pushes the cast of option `i` of a card for what a permission says it costs rather than its mana cost (CR 118.9);
/// `false` when the sink is full. A bestowed spell has an alternative cost already (CR 118.9a), and a permission
/// for {2} takes the operand's nibbles.
fn for_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    i: u8,
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    if i >= OPTIONS
        || at_own_cost(cx.env.derive.prog, card, true)
            && exile_permit::beside(cx, seat, slot).is_none()
        || exile_permit::held_two(cx, seat, (slot, face))
        // Engine point (CR 601.3e): wrong, only the printed face is cast for it.
        || gx_state::mutant::on("permit-cost-lists-the-printed-face")
    {
        return true;
    }
    let nibble = FREE + OPTIONS * price::TWO as u8 + i;
    exile_permit::for_cost(cx, seat, (slot, card), (nibble, face), sink, memo)
}

/// Pushes each half of the split card `(slot, card)` that a permission lets be cast without exiling
/// it, beside one that does (CR 709.3, 601.3); `false` when the sink is full. A half with aftermath
/// is exiled whichever lets it be cast (CR 702.127a), and `codes` lists it.
fn second_permission<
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
    let halves = if aftermath::has(cx.env.derive.prog, card) {
        1
    } else {
        2
    };
    (1..=halves).all(|half| {
        !permit::both(cx, seat, (slot, half))
            || turn_permit::push(cx, seat, (slot, card, half), sink, memo)
    })
}

/// The operand of the cast of `(slot, card)` as its option `i`, the face `face` in the mode `mode`,
/// at `price`, which `spell` then costs; `None` when it is not offered so.
fn priced(
    prog: &dyn Program,
    (slot, card): (u16, u16),
    (i, face, mode): (u8, u8, u8),
    spell: &mut Spell<'_>,
    price: u16,
) -> Option<u32> {
    if price == price::OWN {
        // An aftermath half at its own cost is listed by `codes`, from a graveyard.
        return (mode != AFTERMATH).then(|| operand(slot, face, mode));
    }
    // CR 118.9a: a bestowed spell has an alternative cost already. Engine point (CR 709.3): a
    // permission that changes the cost lists the printed face alone.
    if at_own_cost(prog, card, price == price::TWO)
        || i >= OPTIONS
        || gx_state::mutant::on("priced-permit-lists-the-printed-face")
    {
        return None;
    }
    if price == price::TWO {
        // CR 107.3b, 118.9: {2} leaves X no choice but 0.
        spell.x = 0;
        spell.cost = exile_permit::pay_two(spell.cost);
    }
    Some(operand(
        slot,
        FREE + OPTIONS * price as u8 + i,
        EXILE_PERMIT,
    ))
}

/// Pushes `code`, the cast of `(slot, card)` as its other face `face`, `spell`, without paying its
/// mana cost, when a permission or its plot says so and it is castable now: X is 0, additional costs
/// are paid (CR 118.9, 118.9d, 107.3b); `false` when the sink is full. The bestowed spell has an
/// alternative cost already (118.9a).
fn free<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    code: u32,
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    // Engine point (CR 709.3, 716.3): a free permission lists the printed face alone.
    if at_own_cost(cx.env.derive.prog, card, true)
        || gx_state::mutant::on("free-permit-lists-the-printed-face")
        || !exile_permit::frees(cx, seat, (slot, face))
    {
        return true;
    }
    let mut spell = *spell;
    spell.cost = unpaid(spell.cost);
    spell.x = 0;
    !printed_testable(cx, seat, (slot, card), &spell, memo, false, face).unwrap_or(false)
        || sink.push(code)
}
