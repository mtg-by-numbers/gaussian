//! `gx-core::control::cast::origin::top_permit::down`: the face-down cast of
//! the library's top card, or of a card of the graveyard, under a permission to
//! cast from there (CR 708.4, 702.37c, 702.168b).
//!
//! A card with morph or disguise may be cast face down from any zone it may be
//! cast from. What the permission is asked about is the face-down spell, a 2/2
//! creature with no name, subtypes, colour or mana cost, not the card's printed
//! face (CR 601.3e, 708.4): a permission for creature spells covers a land card
//! with disguise, one for colourless spells covers every such card, and one for
//! a creature type or for power 4 or greater covers none.
//!
//! The cast is the one a hand offers (mode `FACE_DOWN`), so it costs {3}. Mana
//! of any type changes nothing in it: a generic cost takes any mana already
//! (CR 609.4b, 107.4b).
//!
//! **From the graveyard** the permission is used up by the cast: one spell of
//! each permanent type each turn, or one spell each turn ([`each_turn`]). The
//! face-down spell's one type is creature, so it uses the creature allowance and
//! no other, whatever the card's printed types are (CR 601.3e, 205.2a). The cast
//! is mode `FACE_DOWN` with the rule it uses in the operand's face nibble,
//! [`TYPE_FACE`] or [`TURN_FACE`]; [`begin`] reads it off, and the frame and the
//! spell hold face 0 like every face-down cast.
//!
//! Cost: one program read for an offered card with no face-down cast.

use core::mem::offset_of;
use core::ops::ControlFlow;

use gx_prog::player_rule::{kind, permit};
use gx_prog::spell::Spell;
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::derive::Program;

use super::super::ruled::RecAt;
use super::{
    Kinds, Src, TYPES_OF, cost, each_listed, each_turn, header_byte, open_types_listed, passes,
    passes_as,
};
use crate::control::cast::{Listing, costmods, facedown, operand};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// Pushes the face-down cast of the library's top card `(slot, card)` when a
/// `PLAY_FROM_TOP` permission covers the face-down spell and its cost is
/// payable now; `false` when the sink is full. It sorts before the cast of the
/// printed face (mode `FACE_DOWN` under [`super::TOP`]'s).
///
/// A permission that grants a keyword to what is cast by it is not read: the
/// grant is the cast's mode ([`super::grant`]), which here is `FACE_DOWN`. Its
/// one card asks for power 4 or greater, which no face-down spell has.
///
/// A once-each-turn rule, or one whose spells cost something, has the operand's face nibble [`TURN_FACE`], as from the
/// graveyard.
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
    kinds: Kinds,
) -> bool {
    let prog = cx.env.derive.prog;
    // Engine point (CR 708.4, wrong): the top card is offered no face-down cast.
    if !prog.has_face_down_cast(card) || gx_state::mutant::on("top-permit-face-down-unoffered") {
        return true;
    }
    let would = entry(cx, seat, (slot, card));
    // Engine point (CR 601.3e, wrong): the permission is asked about the
    // printed face, not the face-down spell.
    let printed = gx_state::mutant::on("top-permit-face-down-reads-printed");
    let covered = kinds.has(Kinds::TOP)
        && each_listed(
            cx,
            memo,
            seat,
            |r| r.kind == kind::PLAY_FROM_TOP && r.n & permit::GRANT_HASTE == 0,
            |g, s| {
                let ok = if printed {
                    passes(prog, g, seat, card, None, s)
                } else {
                    passes_down(prog, g, seat, (card, would), s)
                };
                if ok {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        )
        .is_break();
    let (own, by_turn) = castable(cx, seat, (slot, card), memo, (kinds, covered));
    let down = |face| code(class::CAST, operand(slot, face, cast_as::FACE_DOWN));
    (!(own && covered) || sink.push(down(0))) && (!by_turn || sink.push(down(TURN_FACE)))
}

/// The face-down spell of `card`, for {3}.
pub(super) fn spell(prog: &dyn Program, card: u16) -> Option<Spell<'_>> {
    let mut s = facedown::spell_of(prog, card, 0)?;
    (s.cost, s.additional) = (facedown::COST, [0; 8]);
    Some(s)
}

/// Whether the card `(slot, card)` can be cast face down for {3} and the cost `c` of a permission ([`cost::castable`]).
pub(in crate::control::cast::origin) fn for_cost<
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
    memo: &mut Listing<MODS, FLEX>,
    c: RecAt,
) -> Result<bool, StepError> {
    let Some(spell) = spell(cx.env.derive.prog, card) else {
        return Ok(false);
    };
    let test = |cx: &mut Ctx<'_, '_, J, L, G, C>, memo: &mut Listing<MODS, FLEX>, _: &Spell<'_>| {
        facedown::castable(cx, seat, (slot, card), memo)
    };
    cost::castable(cx, seat, (slot, card, 0), (&spell, true), memo, (c, test))
}

/// Whether the card can be cast face down for {3}, asked where a permission `covered` it for that or one of `kinds`
/// does, and whether it can by such a one, for that or for more.
fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
    (kinds, covered): (Kinds, bool),
) -> (bool, bool) {
    let by = kinds
        .has(Kinds::LIMITED)
        .then(|| each_turn::down_offers(cx, memo, seat, at));
    let turn = by.is_some_and(|b| b.own);
    let own = (covered || turn) && facedown::castable(cx, seat, at, memo);
    let more = !(own && turn) && by.is_some_and(|b| b.any(|c| for_cost(cx, seat, at, memo, c)));
    (own, own && turn || more)
}

/// The operand's face nibble, under mode `FACE_DOWN`, of a cast from the
/// graveyard that uses the creature allowance of a rule for one spell of each
/// permanent type.
pub(super) const TYPE_FACE: u8 = 7;
/// The same of the allowance of [`TYPES_OF`]'s first type, for a face-down spell that an effect gives
/// another permanent type (CR 205.2a, 611.3a); the other types follow.
pub(super) const TYPE_FACES: u8 = 9;
pub(super) const TYPE_LAST: u8 = TYPE_FACES + TYPES_OF.len() as u8 - 1;
// The face-down cast with retrace has a nibble of its own past them.
const _: () = assert!(TYPE_LAST < super::super::retrace::DOWN && super::super::retrace::DOWN < 16);
/// The same of a cast that uses a once-each-turn rule ([`each_turn::FACE`]).
pub(super) const TURN_FACE: u8 = each_turn::FACE;
/// In the mark [`begin`] leaves for `burn`: the spell is cast face down.
pub(super) const MARK: u8 = 0x40;
/// The mark of the creature allowance: one more than its index in [`TYPES_OF`].
const CREATURE: u8 = 3;
const _: () = assert!(matches!(TYPES_OF, [_, _, super::ty::CREATURE, ..]) && CREATURE == 3);

/// Engine point (CR 601.3e, wrong): the rule is asked about the printed card, and
/// the printed card's first type is used up.
fn reads_printed() -> bool {
    gx_state::mutant::on("grave-permit-face-down-reads-printed")
}

/// What a cast operand's face nibble and mode make of the frame, when they name
/// a face-down cast from the graveyard: the face (0), the mark for `burn`, the
/// frame's first flags (none) and the mode.
pub(super) const fn begin(face: u8, mode: u8) -> Option<(u8, u8, u8, u8)> {
    match (mode, face) {
        (cast_as::FACE_DOWN, TYPE_FACE) => Some((0, MARK | CREATURE, 0, mode)),
        (cast_as::FACE_DOWN, TYPE_FACES..=TYPE_LAST) => {
            Some((0, MARK | (face - TYPE_FACES + 1), 0, mode))
        }
        (cast_as::FACE_DOWN, TURN_FACE) => Some((0, MARK | each_turn::BURN, 0, mode)),
        _ => None,
    }
}

/// The mark `burn` of a cast as `burn` reads it: a face-down cast's allowance
/// type without [`MARK`], every other mark as it is.
pub(super) fn spends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: ObjRef,
    burn: u8,
) -> u8 {
    if burn & MARK == 0 {
        return burn;
    }
    // Engine point (CR 601.3, wrong): a face-down cast uses nothing up.
    if gx_state::mutant::on("grave-permit-face-down-unspent") {
        return 0;
    }
    if burn & each_turn::BURN != 0 {
        return burn;
    }
    if reads_printed() {
        let card =
            cx.g.regions()
                .slots
                .get(usize::from(obj.slot))
                .map_or(0, |s| s.card);
        let types = cx.env.derive.prog.face(card, 0).types;
        return TYPES_OF
            .iter()
            .position(|t| types & t != 0)
            .map_or(0, |i| i as u8 + 1);
    }
    burn & !MARK
}

/// What the card `(slot, card)` cast face down by `seat` would be, where the face-down profile does
/// not say it ([`costmods::as_spell`]).
pub(super) fn entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
) -> Option<ChEntry> {
    let profile = cx.env.derive.prog.face_down_profile(card);
    costmods::as_spell(cx, seat, (slot, 0), Some(profile))
}

/// The spell that `card` cast face down by `seat` would be, for the rule `src`: its derived entry `entry` when an
/// effect reaches it, else the face-down profile (CR 708.4).
fn down_spell(
    prog: &dyn Program,
    seat: u8,
    (card, entry): (u16, Option<ChEntry>),
    src: &Src,
) -> gx_prog::filter::Candidate {
    if entry.is_some() {
        let filter = &src.rule(prog).filter;
        return costmods::filter_candidate(prog, seat, (card, 0), entry, filter);
    }
    let profile = Some(prog.face_down_profile(card));
    costmods::face_candidate(prog, seat, (card, 0), profile, None, false, false)
}

/// Whether the face-down spell of `card`, with its entry if it has one ([`entry`]), passes the
/// filter of `src`.
fn passes_down<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (card, entry): (u16, Option<ChEntry>),
    src: &Src,
) -> bool {
    let spell = down_spell(prog, seat, (card, entry), src);
    passes_as(prog, g, seat, spell, src)
}

/// Whether the rule `src` covers `card` cast face down from the graveyard by
/// `seat` (CR 601.3e, 708.4).
pub(super) fn covers<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (slot, card, entry): (u16, u16, Option<ChEntry>),
    src: &Src,
) -> bool {
    if reads_printed() {
        return passes(prog, g, seat, card, None, src);
    }
    let mut spell = down_spell(prog, seat, (card, entry), src);
    let filter = &src.rule(prog).filter;
    crate::facts::fill_turn_history(&mut spell, filter, &g.regions(), usize::from(slot));
    passes_as(prog, g, seat, spell, src)
}

/// Pushes the face-down casts of the card `(slot, card)` of a graveyard,
/// one for each kind of rule with an unspent use that covers the face-down
/// spell, when its cost is payable now; `false` when the sink is full. They sort
/// before the casts of the printed face.
pub(in crate::control::cast::origin) fn yard<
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
    kinds: Kinds,
) -> bool {
    if !kinds.has(Kinds::GRAVE_TYPE | Kinds::LIMITED) {
        return true;
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let z = r.slots.get(usize::from(slot)).map(|s| s.zone);
    if !prog.has_face_down_cast(card) || (0..r.n).all(|p| z != Some(zone::graveyard(p))) {
        return true;
    }
    let own = z == Some(zone::graveyard(usize::from(seat)));
    // CR 601.3: the rule for each type is for the seat's own turns.
    let mine = header_byte(cx.g, offset_of!(SeatHeader, active)) == seat;
    let open = if kinds.has(Kinds::GRAVE_TYPE) && mine && own {
        let types = if reads_printed() {
            prog.face(card, 0).types
        } else {
            entry(cx, seat, (slot, card)).map_or_else(
                || prog.face_down(prog.face_down_profile(card)).types,
                |e| gx_view::chars::types(&e),
            )
        };
        open_types_listed(cx, memo, seat, types)
    } else {
        0
    };
    let (own, by_turn) = castable(cx, seat, (slot, card), memo, (kinds, open != 0));
    let open = if own { open } else { 0 };
    let down = |face| code(class::CAST, operand(slot, face, cast_as::FACE_DOWN));
    let creature = open & 1 << (CREATURE - 1) != 0 || open != 0 && reads_printed();
    if creature && !sink.push(down(TYPE_FACE)) || by_turn && !sink.push(down(TURN_FACE)) {
        return false;
    }
    // CR 205.2a: one operand for each type its caster may choose.
    let others = (0..TYPES_OF.len() as u8).filter(|&i| i + 1 != CREATURE && !reads_printed());
    others
        .filter(|&i| open & 1 << i != 0)
        .all(|i| sink.push(down(TYPE_FACES + i)))
}
