//! `gx-core::control::cast::origin::top_permit::faces`: the casts of a card of another layout as
//! a face beside its printed one, under a static play permission: a half of a split card or a Room
//! (CR 709.3), an Adventure or an Omen (716.3, 721.3), the back face of a modal card (712.8b), a
//! prototyped (719.3) or bestowed (702.103a) spell, and from the hand the fused spell (702.102a).
//! From the graveyard under a rule for one spell of each permanent type it is each permanent type of
//! each such face (205.2a).
//!
//! The faces are those the hand's cast offers ([`options`]), and the permission is asked about the
//! face the spell would have (CR 601.3e). The operand keeps the permission's mode; its face nibble
//! names the option by its place in that list, and [`begin`] reads the face and the way the card is
//! cast off the card. Once the cast begins, its mode is the face's own (a half, an inset, fused),
//! as in a cast from the hand: what the permission gave is in the frame's flags.
//!
//! Cost: one layout read for a card a permission offers; a card of one face stops there.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::mem::offset_of;
use core::ops::ControlFlow;

use gx_prog::player_rule::{kind, permit};
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::layout;
use gx_view::derive::Program;

use super::{
    FREE_HAND, GRAVE_TYPE, Kinds, TOP, TYPES_OF, castable, each_listed, each_turn, grant,
    header_byte, open_types_listed, passes_face, types_as, unpaid,
};
use crate::control::cast::faces::options;
use crate::control::cast::{Listing, costmods, operand};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};

/// The operand's face nibble of option 0 under [`TOP`] or [`FREE_HAND`]; the next two follow.
const OPTION: u8 = 4;
/// The same under [`TOP`] of the back face of a modal card or the prototyped spell, cast by a
/// permission that grants a keyword ([`super::grant`]): its option.
const GRANTED: u8 = 2;
const GRANTED_OPTION: u8 = 1;
/// The operand's face nibbles under [`GRAVE_TYPE`] of the permanent types of a card's other faces,
/// by their place in [`typed`]: a card has [`TYPED_MAX`] at most.
const TYPED: u8 = TYPES_OF.len() as u8;
const TYPED_MAX: u8 = each_turn::FACE - TYPED;
/// The same of a once-each-turn rule's cast, two for each option: for its cost, and free.
const LIMITED: u8 = 10;
/// Where a limited cast's mark for `burn` keeps one more than the option.
const MARK: u32 = 1;

/// The nibble of option `i` under a once-each-turn rule.
pub(super) const fn limited(i: u8, free: bool) -> u8 {
    LIMITED + 2 * i + free as u8
}

/// Whether `card` is cast as one of its halves, never as the card its row 0 is (CR 709.3).
pub(in crate::control::cast::origin) fn only_halves(prog: &dyn Program, card: u16) -> bool {
    matches!(prog.layout(card), layout::SPLIT | layout::ROOM)
}

/// Option `i` of `card`, which lies in a graveyard or not: its face and its cast-as mode.
pub(in crate::control::cast::origin) fn option(
    prog: &dyn Program,
    (card, yard): (u16, bool),
    i: u8,
) -> Option<(u8, u8)> {
    let lay = prog.layout(card);
    let flags = if lay == layout::SPLIT {
        prog.split_flags(card)
    } else {
        0
    };
    options(lay, flags, yard).get(usize::from(i)).copied()?
}

/// The options of `card` beside its printed cast, each with its place, face and mode.
pub(in crate::control::cast::origin) fn others(
    prog: &dyn Program,
    card: (u16, bool),
) -> impl Iterator<Item = (u8, u8, u8)> {
    // Engine point (CR 709.3, 716.3, 712.8b): a play permission lists the printed face alone.
    let none = gx_state::mutant::on("play-permit-lists-the-printed-face");
    let all = (0..3).filter_map(move |i| option(prog, card, i).map(|(f, m)| (i, f, m)));
    all.filter(move |&(_, f, m)| !none && (f, m) != (0, cast_as::NORMAL))
}

/// The permanent types of the options of `card` beside its printed cast, in a graveyard: for each
/// its face, its mode and the type's place in [`TYPES_OF`] (CR 205.2a). `types` gives a face's.
fn typed(
    prog: &dyn Program,
    card: u16,
    types: impl Fn(u8) -> u16,
) -> impl Iterator<Item = (u8, u8, u8)> {
    let all = others(prog, (card, true));
    let all = all.flat_map(move |(_, f, own)| {
        let types = types(f);
        let has = (0..).zip(TYPES_OF).filter(move |(_, t)| types & t != 0);
        has.map(move |(t, _)| (f, own, t))
    });
    all.take(usize::from(TYPED_MAX + TYPED))
}

/// The card types that each face of the card `(slot, card)` beside its printed one gives the spell
/// `seat` would cast ([`types_as`]).
fn types_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
) -> [u16; 3] {
    let mut out = [0; 3];
    for (_, f, _) in others(cx.env.derive.prog, (card, true)) {
        if let Some(t) = out.get_mut(usize::from(f)) {
            *t = types_as(cx, seat, (slot, card, f));
        }
    }
    out
}

/// The operand's face nibble of place `at` in [`typed`]: past [`TYPED_MAX`] those of the printed
/// face's types, which a card that is cast as a half only does not use ([`only_halves`]). A card of
/// another layout has one further face, of [`TYPED_MAX`] permanent types at most.
const fn typed_nibble(at: u8) -> u8 {
    if at < TYPED_MAX {
        TYPED + at
    } else {
        at - TYPED_MAX
    }
}

/// The place that the nibble `face` names ([`typed_nibble`]), for a card cast as a half only or not.
fn typed_place(face: u8, halves: bool) -> Option<u8> {
    match face {
        TYPED.. => face.checked_sub(TYPED).filter(|&at| at < TYPED_MAX),
        _ if halves => Some(face + TYPED_MAX),
        _ => None,
    }
}

/// Whether `card`, in a graveyard, is a permanent spell in some way: as its printed face, face down
/// or as another face (CR 205.2a, 708.4, 709.3).
pub(super) fn permanent(prog: &dyn Program, card: u16) -> bool {
    prog.face(card, 0).types & TYPES_OF.iter().fold(0, |a, t| a | t) != 0
        || prog.has_face_down_cast(card)
        || prog.layout(card) != layout::NORMAL
            && typed(prog, card, |f| prog.face(card, f).types)
                .next()
                .is_some()
}

/// Whether the other face of `card` is cast for an alternative cost, which a cast without paying
/// the mana cost (`free`) does not take besides (CR 118.9a): the bestowed spell (702.103a), the
/// mutating one (702.140a).
pub(in crate::control::cast::origin) fn at_own_cost(
    prog: &dyn Program,
    card: u16,
    free: bool,
) -> bool {
    // Engine point (CR 118.9a): wrong, a bestowed spell is cast without paying too.
    free && layout::own_cost(prog.layout(card))
        && !gx_state::mutant::on("free-cast-takes-a-second-cost")
}

/// The face the mark `mark` of a limited cast of `card`, in a graveyard or not, names.
pub(super) fn marked(prog: &dyn Program, card: (u16, bool), mark: u8) -> u8 {
    let place = (mark >> MARK & 3).checked_sub(1);
    let at = place.and_then(|i| option(prog, card, i));
    at.map_or(0, |(f, _)| f)
}

/// [`super::begin`] of the operand `(slot, face nibble, mode)`, the nibble of an option read off
/// the card.
pub(in crate::control::cast) fn begin<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
) -> (u8, u8, u8, u8) {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let at = r.slots.get(usize::from(slot));
    let card = at.map(|s| (s.card, zone::kind(s.zone, r.n) == ZoneKind::Graveyard));
    let halves = card.is_some_and(|(c, _)| only_halves(prog, c));
    let place = (mode == GRAVE_TYPE)
        .then(|| typed_place(face, halves))
        .flatten();
    // CR 205.2a: a type of another face, whose allowance `burn` spends.
    if let Some(at) = place {
        let t = card.and_then(|(c, _)| {
            let types = types_of(cx, seat, (slot, c));
            let of = |f: u8| types.get(usize::from(f)).copied().unwrap_or(0);
            typed(prog, c, of).nth(usize::from(at))
        });
        return t.map_or((0, 0, 0, mode), |(f, own, t)| {
            (f, t + 1, 0, if own == cast_as::NORMAL { mode } else { own })
        });
    }
    let (nibble, i) = match mode {
        // CR 611.2c: as the card's other face, by a permission that grants a keyword.
        TOP if face == GRANTED => {
            let other = card.and_then(|c| option(prog, c, GRANTED_OPTION));
            let (f, own) = other.unwrap_or((0, cast_as::NORMAL));
            let mode = if own == cast_as::NORMAL { mode } else { own };
            return (f, grant::GIVES, 0, mode);
        }
        TOP | FREE_HAND if (OPTION..OPTION + 3).contains(&face) => (0, face - OPTION),
        TOP | FREE_HAND | GRAVE_TYPE if face >= LIMITED => {
            (each_turn::FACE + (face & 1), (face - LIMITED) / 2)
        }
        _ => return super::begin(face, mode),
    };
    let (_, burn, flags, mode) = super::begin(nibble, mode);
    let (f, own) = card
        .and_then(|c| option(prog, c, i))
        .unwrap_or((0, cast_as::NORMAL));
    let burn = if burn == 0 { 0 } else { burn | (i + 1) << MARK };
    // A back face or a bestowed spell has no mode of its own: the permission's stays.
    let mode = if own == cast_as::NORMAL { mode } else { own };
    (f, burn, flags, mode)
}

/// [`super::offer`] of a card that is cast as a half only, by the permissions `by`, if any.
pub(in crate::control::cast::origin) fn offer<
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
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
    by: Kinds,
) -> bool {
    by.is_empty()
        || (push(cx, seat, at, sink, memo, by) && each_turn::push(cx, seat, at, sink, memo, by))
}

/// Whether a spell is cast in the mode `own` from a hand only: fused (CR 702.102a).
fn hand_only(own: u8) -> bool {
    // Engine point: from the library too.
    own == cast_as::FUSED && !gx_state::mutant::on("top-permit-offers-fused")
}

/// The spell of the face `face` of `card` cast in the mode `own`, `free` from the hand or for its mana cost from the
/// library's top; `None` where it cannot be cast so.
fn priced(
    prog: &dyn Program,
    (card, face, own): (u16, u8, u8),
    free: bool,
) -> Option<gx_prog::spell::Spell<'_>> {
    // CR 118.6: the top card's face with no mana cost has none to pay.
    if !free && (hand_only(own) || prog.face(card, face).no_cost) {
        return None;
    }
    let mut spell = prog.spell(card, face)?;
    if free {
        spell.cost = unpaid(spell.cost);
    }
    Some(spell)
}

/// The operand's face nibbles of `card` cast as its option `i`, the face `face` in the mode `own`, by
/// the permissions of kind `k`: one for those that grant a keyword (CR 611.2c), and one for the
/// others. And whether one of the others lets it be cast as though it had flash (CR 601.3e).
fn nibbles<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, (i, face, own)): (u16, u16, (u8, u8, u8)),
    k: u8,
) -> ([Option<u8>; 2], bool) {
    let prog = cx.env.derive.prog;
    // Engine point (CR 601.3e): the permission is asked about the printed face.
    let asked = if gx_state::mutant::on("play-permit-asks-the-printed-face") {
        0
    } else {
        face
    };
    let would = costmods::as_spell(cx, seat, (slot, asked), None);
    // Engine point (CR 601.3e, 719.3): a prototyped spell is not offered by a permission that grants.
    let left_out =
        own == cast_as::PROTOTYPE && gx_state::mutant::on("granting-permit-skips-the-prototype");
    let want_grant = k == kind::PLAY_FROM_TOP && i == GRANTED_OPTION && !left_out;
    let (mut grants, mut covered, mut flash) = (false, false, false);
    let _ = each_listed(
        cx,
        memo,
        seat,
        |r| r.kind == k,
        |g, s| {
            let is_g = k == kind::PLAY_FROM_TOP && s.n & permit::GRANT_HASTE != 0;
            let need = if is_g {
                want_grant && !grants
            } else {
                !covered || !flash && each_turn::flashes(prog, s)
            };
            if need && passes_face(prog, g, seat, (card, asked), would, s) {
                if is_g {
                    grants = true;
                } else {
                    covered = true;
                    flash |= each_turn::flashes(prog, s);
                }
            }
            if covered && flash && (!want_grant || grants) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    let ways = [grants.then_some(GRANTED), covered.then_some(OPTION + i)];
    (ways, flash)
}

/// Pushes the casts of `(slot, card)` as each other face by a rule that is not once each turn: the
/// library's top card for the face's mana cost, a hand card without paying it. `false` when the sink
/// is full.
#[cold]
#[inline(never)]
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
    let z = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
    let n = usize::from(seat);
    let (k, mode, has) = if z == Some(zone::library(n)) {
        (kind::PLAY_FROM_TOP, TOP, kinds.has(Kinds::TOP))
    } else if z == Some(zone::hand(n)) {
        (
            kind::CAST_FROM_HAND_FREE,
            FREE_HAND,
            kinds.has(Kinds::FREE_HAND),
        )
    } else {
        return z != Some(zone::graveyard(n)) || yard(cx, seat, (slot, card), sink, memo, kinds);
    };
    let free = mode == FREE_HAND;
    if !has || at_own_cost(prog, card, free) {
        return true;
    }
    for (i, face, own) in others(prog, (card, false)) {
        let Some(spell) = priced(prog, (card, face, own), free) else {
            continue;
        };
        let (mut ways, flash) = nibbles(cx, memo, seat, (slot, card, (i, face, own)), k);
        if ways == [None; 2] {
            continue;
        }
        if !castable(cx, seat, (slot, card, face), &spell, memo, !free) {
            // CR 601.3e: a rule with flash opens the time of its own cast alone.
            let at = (slot, card, face);
            if !flash || !castable(cx, seat, at, &super::quick(spell), memo, !free) {
                continue;
            }
            ways[0] = None;
        }
        for nibble in ways.into_iter().flatten() {
            if !sink.push(code(class::CAST, operand(slot, nibble, mode))) {
                return false;
            }
        }
    }
    true
}

/// [`push`] of a graveyard card: each permanent type of each other face whose allowance of a rule
/// for one spell of each type is unspent, on the seat's own turn (CR 601.3, 205.2a, 709.3).
fn yard<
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
    if !kinds.has(Kinds::GRAVE_TYPE)
        || header_byte(cx.g, offset_of!(SeatHeader, active)) != seat
        // Engine point (CR 709.3, 712.8b): the rule for each type lists the printed face alone.
        || gx_state::mutant::on("grave-type-lists-the-printed-face")
    {
        return true;
    }
    // The face tested last: a face of two types is tested once.
    let mut last: Option<(u8, u8, bool)> = None;
    let types = types_of(cx, seat, (slot, card));
    let of = |f: u8| types.get(usize::from(f)).copied().unwrap_or(0);
    for (at, (face, _, t)) in (0..).zip(typed(prog, card, of)) {
        let printed = prog.face(card, face);
        // CR 118.6: a face with no mana cost has none to pay.
        if printed.no_cost {
            continue;
        }
        let (open, ok) = match last {
            Some((f, open, ok)) if f == face => (open, ok),
            _ => {
                let open = open_types_listed(cx, memo, seat, of(face));
                let ok = open != 0
                    && prog
                        .spell(card, face)
                        .is_some_and(|s| castable(cx, seat, (slot, card, face), &s, memo, true));
                last = Some((face, open, ok));
                (open, ok)
            }
        };
        if open & 1 << t != 0
            && ok
            && !sink.push(code(
                class::CAST,
                operand(slot, typed_nibble(at), GRAVE_TYPE),
            ))
        {
            return false;
        }
    }
    true
}
