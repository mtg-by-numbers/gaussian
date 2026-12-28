//! `gx-core::control::cast::origin::top_permit::each_turn`: the cast of a
//! [`kind::PLAY_LIMITED`] rule, one spell each turn from the graveyard, the
//! hand (for free) or the top of the library (CR 118.9, 601.3, 514.2, 400.7).
//!
//! The cast is the zone's own mode ([`GRAVE_TYPE`], [`FREE_HAND`] or [`TOP`])
//! with the face nibble [`FACE`] (the card's mana cost) or [`FREE_FACE`] (no
//! mana cost paid), past the nibbles the other permissions use.
//!
//! **The use** is a bit of the source permanent's per-turn row ([`TYPES`],
//! `marks::link::PERMIT_TYPES`) above the type bits, one per rule of its face:
//! [`burn`] writes it as the cast begins, under the cast's undo mark, so a
//! reversed cast gives it back; a turn's end frees the row (CR 514.2); a source
//! that left and came back is a new object with a new row (CR 400.7). Two
//! sources give two uses, and the first whose use is unspent and whose filter
//! passes the card spends it. A rule for any number of spells (`limited::ANY_NUMBER`) spends nothing.

use core::mem::offset_of;

use gx_prog::player_rule::{kind, limited};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::ce::part::layout;
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::{
    FREE_HAND, GRAVE_TYPE, Permits, Src, TOP, TYPES, castable, down, faces, gather, header_byte,
    passes_face, spent,
};
use crate::control::cast::{Listing, flag, operand};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// The operand's face nibble of a cast for the card's mana cost.
pub(super) const FACE: u8 = 8;
/// The operand's face nibble of a cast without paying the mana cost (CR 118.9).
pub(super) const FREE_FACE: u8 = 9;
/// The mark `begin` leaves for [`burn`]: this bit, and the free bit below it.
pub(super) const BURN: u8 = 0x80;

/// The use bit of rule `idx` of a face in its source's row.
fn bit(idx: u8) -> u16 {
    1 << (8 + u32::from(idx.min(7)))
}

/// What a cast operand of mode `cast_as` and face nibble `face` makes of its
/// frame, when the face nibble names a limited cast: the face (0), the mark
/// for [`burn`], the frame's first flags and the mode.
pub(super) const fn begin(face: u8, cast_as: u8) -> Option<(u8, u8, u8, u8)> {
    if face < FACE || !matches!(cast_as, GRAVE_TYPE | FREE_HAND | TOP) {
        return None;
    }
    let free = face == FREE_FACE;
    Some((
        0,
        BURN | free as u8,
        if free { flag::FREE } else { 0 },
        cast_as,
    ))
}

/// The permission zone bits of the zone `z` of `seat`, and the cast mode of
/// a card there.
fn zone_of(z: u8, seat: u8) -> Option<(u8, u8)> {
    let n = usize::from(seat);
    if z == zone::library(n) {
        Some((limited::TOP, TOP))
    } else if z == zone::hand(n) {
        Some((limited::HAND, FREE_HAND))
    } else if z == zone::graveyard(n) {
        Some((limited::GRAVE, GRAVE_TYPE))
    } else {
        None
    }
}

/// The source whose use is unspent, or that has any number of them, and covers the card and
/// face `at`, of the entry `entry`, in the zone `zbits` names, cast `free` or not, and face down or not, now; with the
/// row it would write, `None` for a rule that counts no use. Such a rule comes first: the seat keeps
/// the uses it has.
fn pick<G: EmitStore>(
    (prog, g): (&dyn Program, &mut G),
    seat: u8,
    (at, entry): ((u16, u8), Option<gx_state::store::d06_layers::ChEntry>),
    (zbits, free, face_down): (u8, bool, bool),
    used: &[(ObjRef, u16)],
    p: &Permits,
) -> Option<(ObjRef, Option<u16>)> {
    let mine = header_byte(g, offset_of!(SeatHeader, active)) == seat;
    // The wrong engine offers the cast on any turn.
    let any_turn = gx_state::mutant::on("limited-permit-any-turn");
    // The wrong engine counts every cast as a use.
    let counts =
        |s: &Src| s.n & limited::ANY_NUMBER == 0 || gx_state::mutant::on("unlimited-permit-burned");
    let sources = || p.of_kind(kind::PLAY_LIMITED);
    let free_first = sources()
        .filter(|s| !counts(s))
        .chain(sources().filter(|s| counts(s)));
    let mut it = free_first;
    it.find_map(|s| {
        let row = used
            .iter()
            .find(|(o, _)| *o == s.obj)
            .map_or(0, |&(_, v)| v);
        let ok = s.n & limited::ZONE == zbits
            && (s.n & limited::FREE != 0) == free
            && (mine || any_turn || s.n & limited::YOUR_TURN == 0)
            && !(counts(s) && row & bit(s.idx) != 0)
            && if face_down {
                down::covers(prog, g, seat, at.0, s)
            } else {
                passes_face(prog, g, seat, at, entry, s)
            };
        ok.then(|| (s.obj, counts(s).then_some(row | bit(s.idx))))
    })
}

/// Whether a rule with an unspent use lets `seat` cast `card` face down from
/// its graveyard for a cost, now (CR 601.3, 708.4). A rule that lets a card be
/// cast without paying its mana cost is none: that and the {3} of the
/// face-down cast are both alternative costs (CR 118.9a).
pub(super) fn covers_down<G: EmitStore>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    used: &[(ObjRef, u16)],
    p: &Permits,
) -> bool {
    let how = (limited::GRAVE, false, true);
    pick((prog, g), seat, ((card, 0), None), how, used, p).is_some()
}

/// Pushes the limited casts of the offered card `(slot, card)` (CR 118.9,
/// 601.3): the cast for its mana cost and the free one, each when a source's
/// use is unspent. `false` when the sink is full.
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
    p: &Permits,
) -> bool {
    if !p.any(kind::PLAY_LIMITED) {
        return true;
    }
    let prog = cx.env.derive.prog;
    let whole = !faces::only_halves(prog, card);
    if whole
        && !face(
            cx,
            seat,
            (slot, card, 0),
            (FACE, Some(FREE_FACE)),
            sink,
            memo,
            p,
        )
    {
        return false;
    }
    if prog.layout(card) == layout::NORMAL {
        return true;
    }
    let z = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
    let yard = z == Some(zone::graveyard(usize::from(seat)));
    for (i, f, _) in faces::others(prog, (card, yard)) {
        // CR 702.102a: fused only from a hand.
        if f == 0 && z != Some(zone::hand(usize::from(seat))) {
            continue;
        }
        let free = (!faces::at_own_cost(prog, card, true)).then(|| faces::limited(i, true));
        let codes = (faces::limited(i, false), free);
        if !face(cx, seat, (slot, card, f), codes, sink, memo, p) {
            return false;
        }
    }
    true
}

/// [`push`] of the card `(slot, card)` as its face `f`, under the operand's face nibbles `codes`:
/// for its cost, and free where that may be.
fn face<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, f): (u16, u16, u8),
    codes: (u8, Option<u8>),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
    p: &Permits,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some((zbits, mode)) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .and_then(|s| zone_of(s.zone, seat))
    else {
        return true;
    };
    let Some(spell) = prog.spell(card, f) else {
        return true;
    };
    if prog.face(card, f).no_cost {
        return true;
    }
    let entry = (f == 0)
        .then(|| chars::get(&cx.d.view(), usize::from(slot)))
        .flatten();
    let used = spent(cx.g, p);
    for (free, nibble) in [(false, Some(codes.0)), (true, codes.1)] {
        let Some(nibble) = nibble else {
            continue;
        };
        let how = (zbits, free, false);
        if pick((prog, cx.g), seat, ((card, f), entry), how, &used, p).is_none() {
            continue;
        }
        // CR 118.9: no mana cost is paid; additional costs still apply.
        let mut priced = spell;
        if free {
            priced.cost = [0; 8];
        }
        if castable(cx, seat, (slot, card, f), &priced, memo, !free)
            && !sink.push(code(class::CAST, operand(slot, nibble, mode)))
        {
            return false;
        }
    }
    true
}

/// Spends the use of the cast just opened for `seat` of the card `obj` (CR
/// 118.9, 601.3): the first source with an unspent use that covers it takes
/// the mark; a cast that is reversed rolls it back with its undo mark.
pub(super) fn burn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    obj: ObjRef,
    mark: u8,
) -> Result<(), StepError> {
    // The wrong engine never records the use it spends.
    if gx_state::mutant::on("limited-permit-never-burned") {
        return Ok(());
    }
    let p = gather(cx, seat)?;
    let prog = cx.env.derive.prog;
    let Some((card, z)) =
        cx.g.regions()
            .slots
            .get(usize::from(obj.slot))
            .map(|s| (s.card, s.zone))
    else {
        return Ok(());
    };
    let Some((zbits, _)) = zone_of(z, seat) else {
        return Ok(());
    };
    let f = faces::marked(prog, (card, zbits == limited::GRAVE), mark);
    let entry = (f == 0)
        .then(|| chars::get(&cx.d.view(), usize::from(obj.slot)))
        .flatten();
    let used = spent(cx.g, &p);
    let free = mark & 1 != 0;
    let how = (zbits, free, mark & down::MARK != 0);
    let Some((src, Some(value))) = pick((prog, cx.g), seat, ((card, f), entry), how, &used, &p)
    else {
        return Ok(());
    };
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(src.to_u32())
        .with_b(u32::from(TYPES) | (u32::from(value) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
