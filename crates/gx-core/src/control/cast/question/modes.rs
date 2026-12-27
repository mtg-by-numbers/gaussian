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
use gx_prog::spell::Leg;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::Program;

use super::super::super::question::{Asked, Skip};
use super::super::super::{Ctx, GameStore, commander};
use super::super::{mode_cost, origin, required_cost};
use super::listed::priced;

/// The face and the mode the spell has for those a cast code names.
pub(in crate::control) const fn named(face: u8, mode: u8) -> (u8, u8) {
    let (face, mode) = origin::escape::begin(face, mode);
    let (face, mode) = origin::given::begin(face, mode);
    let (face, mode) = origin::retrace::begin(face, mode);
    origin::jumpstart::begin(face, mode)
}

/// What more than its mana cost a cast as `mode` asks for, beside its record (CR 702.81a, 702.133a).
fn beside(mode: u8) -> Option<Leg> {
    match mode {
        origin::RETRACE => Some(origin::retrace::land_leg()),
        origin::JUMP_START => Some(origin::jumpstart::DISCARD_CARD),
        _ => None,
    }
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
        (f, origin::escape::CAST_AS) if yard => (Some(active(f, Casting::legged)?), f, false),
        (f, cast_as::TRANSFORMED) if yard => {
            let c = origin::disturb::record(prog, card).ok_or(Skip::NoPlay)?;
            (Some(c), f, false)
        }
        (0, origin::RETRACE) if yard => {
            active(0, Casting::retrace)?;
            (None, 0, true)
        }
        (0, origin::JUMP_START) if yard => {
            active(0, Casting::jump_start)?;
            (None, 0, true)
        }
        _ => return Err(Skip::Special),
    })
}

/// The cast of the card in `slot` as `mode`, with the `face` its action names (`faces::arg`);
/// [`Skip::Special`] for a mode not read here.
pub(in crate::control) fn other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
    a: &mut Asked,
) -> Result<(), Skip> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied();
    let s = s.ok_or(Skip::NoPlay)?;
    let (card, n) = (s.card, usize::from(seat));
    let place = (s.zone == zone::hand(n), s.zone == zone::graveyard(n));
    let from = (face, mode);
    let (rec, face, printed) = by(prog, card, from, place)?;
    let mut spell = prog.spell(card, face).ok_or(Skip::NoPlay)?;
    if printed {
        a.add_symbols(prog.flex_pips(card, face).iter().copied(), &mut spell.cost)?;
    }
    let special = record::FLASH_FOR | record::PER_TARGET;
    let more = prog.casting(card, face);
    if more.iter().any(|c| c.flags & special != 0 || c.choice())
        || (cx.env.has_mode_costs && mode_cost::face(prog, card, face))
        || (printed && prog.face(card, face).no_cost)
    {
        return Err(Skip::Special);
    }
    if rec.is_some_and(|c| c.harmonize()) {
        a.spent = origin::harmonize::given_up(cx, slot);
    }
    let mut own = required_cost::additional_leg(prog, cx.g, slot, face);
    if let Some(l) = beside(named(from.0, from.1).1) {
        // Two parts at once: the engine asks for one of them.
        if own.is_some() {
            return Err(Skip::Special);
        }
        own = Some(l);
    }
    if let Some(c) = rec {
        spell.cost = if c.legged() {
            c.pips
        } else {
            c.cost(spell.cost)
        };
        if c.alt.kind != 0 {
            if own.is_some() {
                return Err(Skip::Special);
            }
            own = Some(c.alt);
        }
    }
    priced(
        cx,
        seat,
        (slot, card, face),
        (&spell, 0, None),
        (own, false),
        a,
    )
    .map(|_| ())
}

/// The cast of face `face` of the card in `slot` by its alternative cost (CR 118.9): that cost's mana,
/// no `{X}` in it (CR 107.3b), and its other part as the cast's own cost.
pub(in crate::control) fn alternative<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    a: &mut Asked,
) -> Result<(), Skip> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied();
    let s = s.ok_or(Skip::NoPlay)?;
    let (card, command) = (s.card, commander::from_command(cx.g, seat, slot));
    let hand = s.zone == zone::hand(usize::from(seat));
    let rec = origin::alt_record(prog, card, face).filter(|_| hand || command);
    let (_, rec) = rec.ok_or(Skip::NoPlay)?;
    let mut spell = prog.spell(card, face).ok_or(Skip::NoPlay)?;
    // Another part of the cost, or one that depends on the targets, is not read beside it.
    let special = record::FLASH_FOR | record::PER_TARGET;
    let recs = prog.casting(card, face);
    if recs.iter().any(|c| c.flags & special != 0 || c.choice())
        || rec.has_alt_targets()
        || (cx.env.has_mode_costs && mode_cost::face(prog, card, face))
        || !prog.flex_pips(card, face).is_empty()
        || required_cost::additional_leg(prog, cx.g, slot, face).is_some()
    {
        return Err(Skip::Special);
    }
    (spell.cost, spell.x) = (rec.cost(spell.cost), 0);
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    let own = (rec.alt.kind != 0).then_some(rec.alt);
    priced(
        cx,
        seat,
        (slot, card, face),
        (&spell, tax, None),
        (own, false),
        a,
    )
    .map(|_| ())
}
