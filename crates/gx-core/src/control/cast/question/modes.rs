//! `gx-core::control::cast::question::modes`: a cast that is not begun yet and is not the plain
//! one, read into a question for the payment judge: one half of a split card, a flashback, an aftermath half, an
//! escape, a retrace, a jump-start (CR 709.3, 702.34a, 702.81a, 702.127a, 702.133a, 702.138a, 118.9,
//! 601.2b, 601.2f).
//!
//! The mana cost can be another one, and all but the halves can ask for more than mana: that part
//! is the cast's own cost, so what it takes pays for no mana ability too (CR 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::casting::{Casting, flag as record};
use gx_prog::spell::{FlexPip, Leg, Spell};
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::Program;

use super::super::super::question::{Asked, Skip, packed};
use super::super::super::{Ctx, GameStore, commander};
use super::super::{flex, mode_cost, origin, required_cost};
use super::listed::priced;

/// The face and the mode the spell has for those a cast code names.
pub(in crate::control) const fn named(face: u8, mode: u8) -> (u8, u8) {
    // An escape, harmonize or mayhem the card was given costs that face's mana cost (CR 113.10).
    if let Some((_, face)) = origin::given::costed::split(face, mode) {
        return (face, origin::given::CAST_AS);
    }
    let (face, mode) = origin::escape::begin(face, mode);
    let (face, mode) = origin::given::begin(face, mode);
    let (face, mode) = origin::retrace::named(face, mode);
    let (face, mode) = origin::exile_permit::begin(face, mode);
    origin::jumpstart::begin(face, mode)
}

/// The hybrid and Phyrexian symbols of the cost that the cast code `(face, mode)` of the card in `slot` pays, paid
/// the `way`-th way ([`packed::OTHER`]: its alternative cost, and after it those that a rule gives; CR 107.4e,
/// 107.4f, 118.9).
pub(in crate::control) fn symbols<
    'e,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
    way: u8,
) -> Option<&'e [FlexPip]> {
    let prog = cx.env.derive.prog;
    let card = cx.g.regions().slots.get(usize::from(slot))?.card;
    let (face, mode) = named(face, mode);
    if let Some(n) = packed::of_other(way).and_then(|(n, _)| n.checked_sub(1)) {
        let (at, _) = origin::ruled::nth(cx, (seat, None), (slot, card, face), n).ok()??;
        return Some(origin::ruled::symbols(prog, at));
    }
    Some(flex::symbols(
        prog,
        (card, face, mode),
        packed::of_other(way).is_some(),
    ))
}

/// The way a cast code names for `card`, in its player's hand or graveyard: its record, the face the
/// spell has, and whether the printed cost is paid.
fn by(
    prog: &dyn Program,
    card: u16,
    (face, mode): (u8, u8),
    (hand, yard): (bool, bool),
) -> Result<(Option<Casting>, u8, bool), Skip> {
    let active = |f: u8, is: fn(&Casting) -> bool| {
        let c = chars::casting_active(prog, card, f).find(|c| is(c));
        c.copied().ok_or(Skip::NoPlay)
    };
    Ok(match named(face, mode) {
        (f, cast_as::HALF) if hand && f != 0 => (None, f, true),
        (0, origin::FLASHBACK) if yard => {
            let c = active(0, Casting::flashback)?;
            (Some(c), 0, c.flags & record::PRINTED != 0)
        }
        (2, origin::AFTERMATH) if yard && origin::aftermath::has(prog, card) => (None, 2, true),
        (f, origin::given::CAST_AS) if yard => (None, f, true),
        (f, origin::escape::CAST_AS) if yard => {
            (Some(active(f, |c| c.legged() && !c.beside())?), f, false)
        }
        (_, cast_as::TRANSFORMED) if yard => {
            let c = origin::disturb::record(prog, card)
                .or_else(|| origin::disturb::converted_record(prog, card))
                .ok_or(Skip::NoPlay)?;
            (Some(*c), origin::disturb::FACE, false)
        }
        (_, cast_as::TRANSFORMED) => {
            let c = origin::disturb::converted_record(prog, card).ok_or(Skip::NoPlay)?;
            (Some(*c), origin::disturb::FACE, false)
        }
        (f, origin::RETRACE | origin::JUMP_START) if yard => (None, f, true),
        _ => return Err(Skip::Special),
    })
}

/// What [`other`] reads of the way a cast code names.
struct How {
    /// Its record, where the card prints it.
    rec: Option<Casting>,
    /// The face the spell has.
    face: u8,
    /// Whether that face's mana cost is paid.
    printed: bool,
    /// The part of the cost that the way adds and no record has.
    beside: Option<Leg>,
    /// Whether a creature may be tapped for harmonize (CR 702.180a).
    harmonize: bool,
}

/// How the card `(slot, card)`, in its player's hand or graveyard, is cast as the code `from` says: by a way it
/// prints or by one it was given (CR 113.10).
fn how<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, card): (u16, u16),
    from: (u8, u8),
    (hand, yard): (bool, bool),
) -> Result<How, Skip> {
    use origin::given::costed;
    // An escape, harmonize or mayhem it was given, at its own mana cost, or a flashback at a written one.
    if let Some((way, face)) = costed::split(from.0, from.1).filter(|_| yard) {
        let how = costed::how(cx, slot, way).ok_or(Skip::NoPlay)?;
        let rec = (how == costed::How::Flashback)
            .then(|| costed::written(cx, slot).map(|w| w.1))
            .flatten();
        return Ok(How {
            rec,
            face,
            printed: rec.is_none(),
            beside: how.leg(),
            harmonize: how == costed::How::Harmonize,
        });
    }
    let beside = beside(cx, (slot, card), named(from.0, from.1).1)?;
    let (rec, face, printed) = by(cx.env.derive.prog, card, from, (hand, yard))?;
    Ok(How {
        rec,
        face,
        printed,
        beside,
        harmonize: rec.is_some_and(|c| c.harmonize()),
    })
}

/// The cast of the card in `slot` as `mode`, with the `face` its action names (`faces::arg`);
/// [`Skip::Special`] for a mode not read here.
pub(in crate::control) fn other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ((slot, face, mode), choice): ((u16, u8, u8), u8),
    a: &mut Asked,
) -> Result<(), Skip> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied();
    let s = s.ok_or(Skip::NoPlay)?;
    let (card, (hand, yard, command)) = (s.card, super::cast_from(cx.g, seat, slot, a));
    let from = (face, mode);
    let How {
        rec,
        face,
        printed,
        beside,
        harmonize,
    } = how(cx, (slot, card), from, (hand, yard))?;
    let mut spell = prog.spell(card, face).ok_or(Skip::NoPlay)?;
    let special = record::FLASH_FOR | record::PER_TARGET;
    let more = prog.casting(card, face);
    if more.iter().any(|c| c.flags & special != 0)
        || (cx.env.has_mode_costs && mode_cost::face(prog, card, face))
        || (printed && prog.face(card, face).no_cost)
    {
        return Err(Skip::Special);
    }
    if harmonize {
        a.spent = origin::harmonize::given_up(cx, slot);
    }
    let mut own = [
        beside,
        None,
        required_cost::leg_of(prog, cx.g, (slot, face), choice),
    ];
    if let Some(c) = rec {
        spell = c.price(spell);
        own[1] = part(&c);
        // CR 601.2h: the second part of a cost with two; nothing else is beside such a cast.
        if c.yard_cost() {
            own[0] = more.iter().find(|c| c.beside()).and_then(part);
        }
    }
    spell = chosen(more, choice, spell)?;
    // A given cost has its own symbols, not those of the face.
    match rec.filter(Casting::given) {
        Some(c) => a.add_symbols(c.symbols.all().iter().copied(), &mut spell.cost)?,
        None => {
            let symbols = symbols(cx, seat, (slot, from.0, from.1), 0).ok_or(Skip::NoPlay)?;
            a.add_symbols(symbols.iter().copied(), &mut spell.cost)?;
        }
    }
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    let id = (slot, card, face);
    required_cost::as_paid(cx, slot, (more, choice), |cx| {
        priced(cx, seat, id, (&spell, tax, None), (&own, false), a)
    })
    .map(|_| ())
}

/// `spell` with the mana of the `choice`-th way to pay the cost choice among `recs` (CR 601.2b, 118.9d); without a
/// choice there is way 0 alone. [`required_cost::UNSAID`]: the asker has one answer for all of them, so a choice is not read.
fn chosen<'p>(recs: &[Casting], choice: u8, spell: Spell<'p>) -> Result<Spell<'p>, Skip> {
    match required_cost::nth_way(recs, choice) {
        Some(c) => Ok(required_cost::with_mana(&spell, &c)),
        None if choice == required_cost::UNSAID && recs.iter().any(Casting::choice) => {
            Err(Skip::Special)
        }
        None if matches!(choice, 0 | required_cost::UNSAID) => Ok(spell),
        None => Err(Skip::NoPlay),
    }
}

/// The part of the cost `c` that is no mana.
fn part(c: &Casting) -> Option<Leg> {
    (c.alt.kind != 0).then_some(c.alt)
}

/// What the mode `as_` of a cast of the card `(slot, card)` asks for besides its cost (CR 702.81a, 702.133a).
fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    id: (u16, u16),
    as_: u8,
) -> Result<Option<Leg>, Skip> {
    let l = origin::given::beside(as_);
    if l.is_some() && !origin::given::discards(cx, id, as_) {
        return Err(Skip::NoPlay);
    }
    Ok(l)
}

/// The cast of the card in `slot` by its alternative cost, with the `face` and the `mode` its action names (CR
/// 118.9): that cost's mana, its X at 0 (CR 107.3b), and its other part as the cast's own cost. From a graveyard it
/// is paid with retrace or jump-start, beside the card that they discard (CR 118.9d, 702.81a, 702.133a). With `nth`
/// not 0 it is that one of the costs that a rule gives, wherever the card is.
pub(in crate::control) fn alternative<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
    (nth, choice): (u8, u8),
    a: &mut Asked,
) -> Result<(), Skip> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied();
    let s = s.ok_or(Skip::NoPlay)?;
    let (card, (hand, yard, command)) = (s.card, super::cast_from(cx.g, seat, slot, a));
    let from = (face, mode);
    let (face, as_) = named(face, mode);
    let beside = beside(cx, (slot, card), as_)?;
    // Where a permission lets it be cast it can be cast for this cost (CR 118.9, 118.9d): the caller has seen one.
    let here = hand
        || command
        || yard && beside.is_some()
        || origin::ruled::beside(cx, slot).is_some()
        || !super::elsewhere_unasked();
    let rec = if let Some(n) = nth.checked_sub(1) {
        let id = (slot, card, face);
        let way = origin::ruled::nth(cx, (seat, None), id, n)?;
        way.and_then(|(at, _)| origin::ruled::cost(prog, at, (card, face)))
    } else {
        origin::alt_record(prog, card, face)
            .filter(|_| here)
            .map(|(_, r)| *r)
    };
    let rec = rec.ok_or(Skip::NoPlay)?;
    let mut spell = prog.spell(card, face).ok_or(Skip::NoPlay)?;
    // Another part of the cost, or one that depends on the targets, is not read beside it. Targets that go with this cost
    // alone (CR 702.96b) change no price: [`priced`] says what a target can do to one.
    let special = record::FLASH_FOR | record::PER_TARGET;
    let recs = prog.casting(card, face);
    if recs.iter().any(|c| c.flags & special != 0)
        || (cx.env.has_mode_costs && mode_cost::face(prog, card, face))
    {
        return Err(Skip::Special);
    }
    spell = chosen(recs, choice, rec.price(spell))?;
    let way = packed::other(nth, choice);
    let symbols = symbols(cx, seat, (slot, from.0, from.1), way).ok_or(Skip::NoPlay)?;
    a.add_symbols(symbols.iter().copied(), &mut spell.cost)?;
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    let own = [
        beside,
        part(&rec),
        required_cost::leg_of(prog, cx.g, (slot, face), choice),
    ];
    let id = (slot, card, face);
    required_cost::as_paid(cx, slot, (recs, choice), |cx| {
        priced(cx, seat, id, (&spell, tax, None), (&own, false), a)
    })
    .map(|_| ())
}
