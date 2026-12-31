//! `gx-core::control::cast::origin::given::costed`: escape, harmonize and mayhem that a card in a graveyard was
//! given, each for the card's own mana cost (CR 702.138a, 702.180a, 702.187b, 113.10), and flashback for a
//! written cost (702.34a).
//!
//! A written cost is a given cost like any other (`ruled`): the cast frame keeps the place of its record, so it is
//! priced and paid from there though the card has the ability no more.
//! Each is a cost in place of the mana cost that happens to be the same mana, so no other alternative cost is
//! paid with it (CR 118.9a), and each face the card is cast as from a hand is offered at that face's cost (CR
//! 709.3a). Escape exiles other cards of the graveyard besides, harmonize may tap a creature for less, mayhem
//! asks that the card was discarded this turn.
//!
//! On the stack the card has the ability no more (CR 400.7), so the frame says what it is cast for
//! (`price::how_bits`): how many cards escape exiles, or which of the other two.
//!
//! Listed as `operand(slot, FIRST + 3 * way + face, FLASHBACK)`: escape with the fewest cards to exile, escape
//! with more (each effect gives its own, and the caster picks one), harmonize, mayhem, the written flashback.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::{Casting, alt};
use gx_prog::filter::Filter;
use gx_prog::spell::Leg;
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::super::super::{Listing, UNCASTABLE, Way, operand, price};
use super::super::ruled::{self, RecAt};
use super::super::top_permit::faces::{at_own_cost, only_halves, others};
use super::super::{FLASHBACK, YARD, alt_cast, escape, harmonize, own_mode, printed_testable};
use super::any;
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// The first face nibble of such a cast under [`FLASHBACK`], whose own is 0.
const FIRST: u8 = 1;
/// The faces a way has a nibble for.
const FACES: u8 = 3;
/// The ways, in the order of their nibbles; the first two are escape's.
const WAYS: u8 = 5;
const _: () = assert!(FIRST + WAYS * FACES <= 16);

/// What a spell was cast for by an ability its card was given.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::control::cast) enum How {
    /// Escape, with so many other cards of the graveyard exiled (CR 702.138a).
    Escape(u16),
    /// Harmonize (CR 702.180a).
    Harmonize,
    /// Mayhem (CR 702.187b).
    Mayhem,
    /// Flashback for a written cost (CR 702.34a).
    Flashback,
}

/// The most cards such an escape exiles: [`How::code`] has no number past it.
pub(in crate::control::cast) const MOST: u16 = 5;
const _: () = assert!(MOST == gx_prog::casting::GIVEN_ESCAPE_MOST);

impl How {
    /// The greatest number a way has.
    pub(in crate::control::cast) const LAST: u16 = Self::Flashback.code();

    /// Its number in the frame, 1 to [`Self::LAST`].
    pub(in crate::control::cast) const fn code(self) -> u16 {
        match self {
            Self::Escape(n) => n,
            Self::Mayhem => MOST + 1,
            Self::Harmonize => MOST + 2,
            Self::Flashback => MOST + 3,
        }
    }

    /// What the number `code` in a frame says: none for 0.
    pub(in crate::control::cast) const fn of(code: u16) -> Option<Self> {
        const MAYHEM: u16 = How::Mayhem.code();
        const HARMONIZE: u16 = How::Harmonize.code();
        const FLASH: u16 = How::Flashback.code();
        match code {
            1..=MOST => Some(Self::Escape(code)),
            MAYHEM => Some(Self::Mayhem),
            HARMONIZE => Some(Self::Harmonize),
            FLASH => Some(Self::Flashback),
            _ => None,
        }
    }

    /// The part of its cost that is no mana (CR 702.138a). The spell itself is on the stack, so every card of
    /// the graveyard is another one; a listing leaves the card out (`costs::fits`).
    pub(in crate::control::cast) fn leg(self) -> Option<Leg> {
        match self {
            Self::Escape(n) if !gx_state::mutant::on("given-escape-exiles-none") => Some(Leg {
                kind: spell_legs::EXILE_FROM_GRAVEYARD,
                n,
                filter: Filter::ANY,
            }),
            _ => None,
        }
    }
}

/// The way and the face that a cast code's face nibble and mode name, if it is such a cast.
pub(in crate::control::cast) const fn split(face: u8, mode: u8) -> Option<(u8, u8)> {
    if mode != FLASHBACK || face < FIRST || face >= FIRST + WAYS * FACES {
        return None;
    }
    let i = face - FIRST;
    Some((i / FACES, i % FACES))
}

/// What the way `way` of the card in `slot` is, if the card was given it (CR 113.10).
pub(in crate::control::cast) fn how<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    way: u8,
) -> Option<How> {
    if !any(cx) {
        return None;
    }
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let (head, n) = chars::grants_at(v.chars, usize::from(slot));
    let given = || {
        let all = chars::granted_routines(v.chars_spill, head, n);
        all.filter_map(|r| prog.granted_static(r)?.casting)
    };
    let escapes = || given().filter(|c| c.escape()).map(|c| c.alt.n);
    match way {
        0 => escapes().min().map(How::Escape),
        // Of three numbers the middle one is not offered: the most and the fewest are.
        1 => (escapes().max())
            .filter(|m| escapes().min() != Some(*m))
            .map(How::Escape),
        2 => given().any(|c| c.harmonize()).then_some(How::Harmonize),
        3 => given().any(|c| c.mayhem()).then_some(How::Mayhem),
        _ => written(cx, slot).map(|_| How::Flashback),
    }
}

/// Where the written cost of a flashback that the card in `slot` was given stands, and its record (CR 702.34a):
/// the first such ability's, for two of them are read as one.
pub(in crate::control::cast) fn written<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<(RecAt, Casting)> {
    if !any(cx) {
        return None;
    }
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let (head, n) = chars::grants_at(v.chars, usize::from(slot));
    let mut all = chars::granted_routines(v.chars_spill, head, n);
    all.find_map(|r| {
        let c = *prog.granted_static(r)?.casting?;
        (c.flashback() && c.given()).then(|| (RecAt::of_given(r), c))
    })
}

/// Writes into the new cast frame of the card in `slot` where the written cost it is cast for stands (CR 601.2b).
pub(in crate::control::cast) fn taken<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<(), StepError> {
    let (at, _) = written(cx, slot).ok_or(StepError::OutOfRange)?;
    // Engine point (CR 118.9): wrong, the card's own mana cost is paid.
    if gx_state::mutant::on("given-flashback-written-cost-unkept") {
        return Ok(());
    }
    ruled::put_top(cx, at)
}

/// Rewrites the operand of such a cast into its face, the cast-as mode of the spell and the frame's word for
/// what it is cast for; every other pair is unchanged. A spell cast with harmonize is exiled as it leaves the
/// stack, as one with a given flashback is ([`super::CAST_AS`]).
pub(in crate::control::cast) fn begin<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, face, cast_as): (u16, u8, u8),
) -> Result<(u8, u8, u16), StepError> {
    let Some((way, f)) = split(face, cast_as) else {
        return Ok((face, cast_as, price::OWN));
    };
    let how = how(cx, slot, way).ok_or(StepError::OutOfRange)?;
    let as_ = match how {
        How::Harmonize | How::Flashback => super::CAST_AS,
        _ => own_mode(cx.env.derive.prog, cx.g, (slot, f)).unwrap_or(YARD),
    };
    Ok((f, as_, price::how_bits(how.code())))
}

/// The alternative cost that the spell `o` of the frame at `at` is designated as cast for, where that is the cost
/// of an ability its card was given (`gx_prog::casting::alt`): 0 for none, and `None` for every other cast.
///
/// Only a card that prints the same keyword asks whether it escaped, or its mayhem cost was paid (CR 702.138b,
/// 702.187b). On a card that prints another cost the mark would say that this one was paid.
pub(in crate::control::cast) fn mark<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    o: ObjRef,
) -> Option<u8> {
    let cost = match price::how(cx, at)? {
        How::Escape(_) => alt::ESCAPE,
        How::Mayhem => alt::MAYHEM,
        How::Harmonize | How::Flashback => return Some(0),
    };
    let s = *cx.g.regions().slots.get(usize::from(o.slot))?;
    let prints =
        chars::casting_active(cx.env.derive.prog, s.card, s.face).any(|c| c.alt_cost() == cost);
    let marked = prints && !gx_state::mutant::on("given-escape-not-marked");
    Some(if marked { cost } else { 0 })
}

/// Pushes the casts of `(slot, card)`, in `seat`'s graveyard, with the escape, harmonize, mayhem and written
/// flashback it was given; `false` when the sink is full.
pub(in crate::control::cast::origin) fn push<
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
    if !any(cx) || chars::grants_at(cx.d.view().chars, usize::from(slot)).1 == 0 {
        return true;
    }
    let prog = cx.env.derive.prog;
    for way in 0..WAYS {
        let Some(how) = how(cx, slot, way) else {
            continue;
        };
        for face in 0..FACES {
            // CR 118.9a: a face that is itself cast for another cost is not cast for this one.
            let there = if face == 0 {
                !only_halves(prog, card)
            } else {
                !at_own_cost(prog, card, true) && others(prog, (card, true)).any(|o| o.1 == face)
            };
            let nibble = FIRST + way * FACES + face;
            if there
                && castable(cx, seat, (slot, card, face), (how, nibble), memo).unwrap_or(false)
                && !sink.push(code(class::CAST, operand(slot, nibble, FLASHBACK)))
            {
                return false;
            }
        }
    }
    true
}

/// Whether `seat` may cast face `face` of `(slot, card)` now for the cost of `how`, listed as `nibble`.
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
    (slot, card, face): (u16, u16, u8),
    (how, nibble): (How, u8),
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let printed = prog.face(card, face);
    // CR 118.6: a face with no mana cost has none to pay; a written cost is another one.
    if printed.no_cost && how != How::Flashback || printed.types & UNCASTABLE != 0 {
        return Ok(false);
    }
    let Some(spell) = prog.spell(card, face) else {
        return Ok(false);
    };
    let way = (nibble, FLASHBACK);
    if how == How::Flashback {
        let Some((at, rec)) = written(cx, slot) else {
            return Ok(false);
        };
        let way = (&rec, Way::Given(at, 0));
        return alt_cast::at_cost(cx, (seat, slot, card, face), way, false, memo, false);
    }
    if let How::Escape(n) = how {
        let leg = how.leg().unwrap_or(Leg {
            n,
            ..Casting::NONE.alt
        });
        return escape::castable_as(
            cx,
            seat,
            (slot, card, face),
            (&spell, &leg),
            way,
            true,
            memo,
        );
    }
    if how == How::Mayhem {
        let o = super::here(cx, slot);
        // Engine point (CR 702.187b): wrong, a card that was milled has it too.
        if !crate::marks::discarded(cx.g, o.to_u32())
            && !gx_state::mutant::on("given-mayhem-of-any-card")
        {
            return Ok(false);
        }
    }
    memo.way = Some(Way::Yard(way.0, way.1));
    let ok = printed_testable(cx, seat, (slot, card), &spell, memo, true, face);
    memo.way = None;
    Ok(ok?
        || how == How::Harmonize
            && harmonize::castable::<_, _, _, _, MODS, FLEX>(
                cx,
                seat,
                (slot, card, face),
                &spell,
                (way, true),
            )?)
}
