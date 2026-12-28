//! `gx-core::control::cast::origin::permit`: the permissions to play one card that the program
//! describes (CR 601.3, 611.2a, 305.1).
//!
//! A resolving effect's `PERMIT` marks a card in exile or a graveyard for a seat with one link row
//! ([`PLAY_PERMIT`]): the seat, the index of the permission (`Program::permit`) and whether its last
//! turn has begun. Everything else is a field of [`Permit`]; this file is the one reader of both.
//! `exile_permit`, which makes the pass over the marks, asks here for the cards ([`slots`]), for the
//! terms of one ([`terms`]) and for what a new turn does to a row ([`turned`]).
//!
//! - A mark names an object: a card that left and came back is another (CR 400.7).
//! - Each permission on a card counts by itself: two players may each have one, and one player two.
//!   A free cast is offered beside one at the card's own cost (CR 118.9a).
//! - "Until end of turn" is over in the cleanup step, also when a player gets priority there
//!   (CR 514.2, 514.3a). An extra turn is a turn (CR 500.7).
//! - The spells a permission covers are asked of the face that is cast (CR 601.3e).
//!
//! Cost: nothing for a game without such a row but one compare a used link row in
//! `exile_permit::slots`.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::side::{Permit, price, until};
use gx_prog::spell::cond;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::SlotWalk;
use super::spend::Spend;
use crate::control::land::land_faces;
use crate::control::{Ctx, GameStore, step};
use crate::marks::link::{PLAY_PERMIT, play_permit};

/// The mark's bit that says its last turn has begun.
const LAST: u16 = 1 << 15;
/// The bits of the row index, above the seat's three.
const ROW: u16 = 0xFFF;
/// Each index a program may hold has room in the mark: a program with more rows is not built.
const _: () = assert!(gx_prog::side::PERMIT_ROWS == ROW as usize + 1);

/// The land card type bit (02-signature order).
const LAND: u16 = 1 << 8;

/// The mark of row `at` for `seat`, given now: at step `cursor` of the turn of seat `active`.
pub(crate) fn mark(p: &Permit, at: u16, seat: u8, (active, cursor): (u8, u8)) -> u16 {
    let last = match p.until {
        until::END_OF_TURN => true,
        // CR 611.2a: "your next end step" is this turn's while that is still to come.
        until::YOUR_NEXT_END_STEP => active == seat && cursor < step::id::END,
        _ => false,
    };
    play_permit(seat, at, last)
}

/// The seat and the row index of a mark.
const fn parts(v: u16) -> (u8, u16) {
    ((v & 7) as u8, v >> 3 & ROW)
}

/// The wrong engine (`permit-row-outlives-turn`): each permission lasts for good.
#[inline(always)]
fn for_good() -> bool {
    gx_state::mutant::on("permit-row-outlives-turn")
}

/// Whether a permission of mark `v` is open at step `cursor`.
fn open(p: &Permit, v: u16, cursor: u8) -> bool {
    if for_good() {
        return true;
    }
    let last = v & LAST != 0;
    match p.until {
        until::END_OF_TURN | until::END_OF_YOUR_NEXT_TURN => !last || cursor < step::id::CLEANUP,
        until::YOUR_NEXT_END_STEP => !last || cursor < step::id::END,
        until::DURING_YOUR_NEXT_TURN => last && cursor < step::id::CLEANUP,
        _ => true,
    }
}

/// What the beginning of a turn does to a row.
pub(super) enum Turned {
    /// It goes on.
    Stays,
    /// It is over.
    Ends,
    /// Its last turn begins: its new value.
    Last(u16),
}

/// What the beginning of a turn of `active` does to the row `rec`; `there`: its card is still the
/// one it marked, `gone`: the seats that left the game (CR 800.4a).
pub(super) fn turned(
    prog: &dyn Program,
    rec: &LinkedAbilityRecord,
    there: bool,
    (active, gone): (u8, u8),
) -> Turned {
    let (seat, at) = parts(rec.value);
    let Some(p) = prog.permit(at).filter(|_| there && gone >> seat & 1 == 0) else {
        return Turned::Ends;
    };
    if for_good() {
        return Turned::Stays;
    }
    let (last, own) = (rec.value & LAST != 0, seat == active);
    match p.until {
        // The wrong engine (`held-permit-ends-with-turn`) ends it with the turn.
        until::WHILE_THERE if gx_state::mutant::on("held-permit-ends-with-turn") => Turned::Ends,
        until::WHILE_THERE => Turned::Stays,
        until::YOUR_NEXT_TURN if own => Turned::Ends,
        _ if last => Turned::Ends,
        until::YOUR_NEXT_TURN => Turned::Stays,
        // The wrong engine (`permit-row-ends-as-its-last-turn-begins`) ends it here.
        _ if own && gx_state::mutant::on("permit-row-ends-as-its-last-turn-begins") => Turned::Ends,
        _ if own => Turned::Last(rec.value | LAST),
        _ => Turned::Stays,
    }
}

/// How the permissions of a card let it be cast now, together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Terms {
    /// At its own cost, and how mana may be spent on it.
    pub own: Option<Spend>,
    /// Without paying its mana cost.
    pub free: bool,
    /// For {2} rather than its mana cost, which is then its own cost (CR 701.65a).
    pub two: bool,
}

/// The card a row marks while it is still the same object in exile or a graveyard (CR 400.7).
fn marked<G: GameStore>(g: &mut G, rec: &LinkedAbilityRecord) -> Option<(u16, u16)> {
    let (o, r) = (ObjRef::from_u32(rec.owner), g.regions());
    let s = r.slots.get(usize::from(o.slot))?;
    let public = s.zone == zone::exile(r.n) || super::exile_permit::in_graveyard(s.zone, r.n);
    (s.incarnation == o.incarnation && public).then_some((o.slot, s.card))
}

/// The permission of row `i` of the link pool with its mark's card, when it is `seat`'s and open,
/// and its condition holds.
fn held<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'a, '_, J, L, G, C>,
    seat: u8,
    i: usize,
) -> Option<(&'a Permit, (u16, u16))> {
    let r = cx.g.regions();
    let rec = *r.links.get(i).filter(|rec| rec.link == PLAY_PERMIT)?;
    let cursor = r.turn_plan.cursor;
    let (who, at) = parts(rec.value);
    let prog = cx.env.derive.prog;
    let p = prog.permit(at)?;
    // The wrong engine (`permit-row-for-every-seat`) does not ask whose it is.
    let mine = who == seat || gx_state::mutant::on("permit-row-for-every-seat");
    if !mine || !open(p, rec.value, cursor) {
        return None;
    }
    let card = marked(cx.g, &rec)?;
    // The wrong engine (`held-permit-condition-ignored`) never asks.
    let asked = p.cond.kind != cond::NONE && !gx_state::mutant::on("held-permit-condition-ignored");
    (!asked || holds(cx, p, (seat, rec.owner))).then_some((p, card))
}

/// Whether the condition of `p` holds for `seat` (CR 611.2a). Views that can't be made now hold
/// back the offer, as every permission's listing does.
#[cold]
fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Permit,
    (seat, card): (u8, u32),
) -> bool {
    if cx.pull(ViewId::Chars).is_err() {
        return false;
    }
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    crate::trigger::cond::holds_view(cx.g, &v, prog, &p.cond, seat, card)
}

/// Whether `p` covers the spell that face `face` of `card` is (CR 601.3e).
fn covers(prog: &dyn Program, p: &Permit, seat: u8, (card, face): (u16, u8)) -> bool {
    // The wrong engine (`permit-row-covers-any-spell`) asks nothing of it.
    let Some(f) =
        (p.spells.as_ref()).filter(|_| !gx_state::mutant::on("permit-row-covers-any-spell"))
    else {
        return true;
    };
    let cand = super::super::costmods::filter_candidate(prog, seat, (card, face), None, f);
    let fx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::default()
    };
    gx_prog::filter::test(f, &cand, &fx)
}

/// Adds to `walk` the cards `seat` may play by these permissions: the lands (`lands`), or those
/// with a face it may cast.
#[cold]
#[inline(never)]
pub(super) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lands: bool,
    walk: &mut SlotWalk,
) {
    let prog = cx.env.derive.prog;
    for i in 0..cx.g.regions().links.len() {
        let Some((p, (slot, card))) = held(cx, seat, i) else {
            continue;
        };
        let ok = if lands {
            land_faces(prog, prog.features().faces, card) != 0
                && (!p.cast_only || gx_state::mutant::on("permit-row-cast-only-plays-lands"))
        } else {
            prog.face(card, 0).types & LAND == 0
                && super::faced::faces_of(prog, card).any(|f| covers(prog, p, seat, (card, f)))
        };
        if ok {
            walk.insert(slot);
        }
    }
}

/// How `seat` may cast face `face` of the card in `slot` by these permissions; `None` when it has
/// none on that card, open or not.
#[cold]
#[inline(never)]
pub(super) fn terms<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Option<Terms> {
    let prog = cx.env.derive.prog;
    let mut out = None;
    for i in 0..cx.g.regions().links.len() {
        // The wrong engine (`held-permit-any-mana-everywhere`) gives the terms of one card to every
        // card of the seat.
        let here = (cx.g.regions().links.get(i)).is_some_and(|r| {
            r.link == PLAY_PERMIT
                && (ObjRef::from_u32(r.owner).slot == slot
                    || gx_state::mutant::on("held-permit-any-mana-everywhere"))
        });
        if !here {
            continue;
        }
        let t: &mut Terms = out.get_or_insert_default();
        let Some((p, (_, card))) = held(cx, seat, i) else {
            continue;
        };
        if !covers(prog, p, seat, (card, face)) {
            continue;
        }
        let how = match p.price {
            price::FREE if !gx_state::mutant::on("permit-row-free-pays") => {
                t.free = true;
                continue;
            }
            price::TWO => {
                t.two = true;
                Spend::No
            }
            price::ANY_TYPE => Spend::Type,
            price::ANY_COLOUR => Spend::Colour,
            _ => Spend::No,
        };
        t.own = t.own.max(Some(how));
    }
    out
}

/// Whether `seat` may cast face `face` of the card in `slot` at its own cost by a permission, or a rule
/// of the turn, that lets the spell go where it goes, while another at that cost would exile it: which
/// of the two they use is theirs to say (CR 601.2, 601.3, 614.1a), so the cast by the first is listed
/// beside the other's, in the mode of a rule of the turn ([`super::TURN`]).
pub(super) fn both<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> bool {
    let prog = cx.env.derive.prog;
    // Engine point (CR 601.3): the exiling permission is the one used.
    if prog.side_flags() & gx_prog::side::flag(gx_prog::side::PERMIT) == 0
        || gx_state::mutant::on("exiling-permit-hides-the-other")
    {
        return false;
    }
    let (mut plain, mut exiling) = (false, false);
    for i in 0..cx.g.regions().links.len() {
        let here = (cx.g.regions().links.get(i))
            .is_some_and(|r| r.link == PLAY_PERMIT && ObjRef::from_u32(r.owner).slot == slot);
        if here
            && let Some((p, (_, card))) = held(cx, seat, i)
            && covers(prog, p, seat, (card, face))
        {
            match p.price {
                price::FREE => {}
                price::OWN if p.into_exile => exiling = true,
                price::OWN => plain = true,
                // The cost of the cast is read as this one's, whichever is used.
                _ => return false,
            }
        }
    }
    exiling && (plain || super::turn_permit::names(cx, seat, (slot, face)))
}

/// Whether `seat` cast the spell `o` by a permission that exiles it instead of letting it be put
/// into a graveyard (CR 614.1a). One flag of a program without permissions.
#[inline]
pub(super) fn exiles<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    prog.side_flags() & gx_prog::side::flag(gx_prog::side::PERMIT) != 0
        && exiles_now(cx.g, prog, seat, o)
}

/// [`exiles`] of a program with permissions. The spell is the next object after the card that the
/// row marks (CR 400.7), and how it was cast names the price of the permission it was cast by; of two
/// permissions that fit the one that exiles counts. The other at the card's own cost has an entry of
/// its own in the list ([`both`]). Known gap (CR 601.3): not where one of them has another price, nor
/// for a cast face down or as an inset.
#[cold]
#[inline(never)]
fn exiles_now<G: GameStore>(g: &mut G, prog: &dyn Program, seat: u8, o: ObjRef) -> bool {
    use super::exile_permit::{HELD_CAST_AS, HELD_CAST_AS_COLOUR, HELD_CAST_AS_TWO};
    use gx_state::event::emit::cast_as;
    /// A cast whose mode is a face's says nothing of the price.
    const FACE: u8 = u8::MAX - 1;
    let r = g.regions();
    let paid = match r.slots.get(usize::from(o.slot)).map(|s| s.cast_as) {
        Some(super::plot::CAST_AS) => price::FREE,
        Some(HELD_CAST_AS) => price::ANY_TYPE,
        Some(HELD_CAST_AS_COLOUR) => price::ANY_COLOUR,
        Some(HELD_CAST_AS_TWO) => price::TWO,
        // The other face of a modal card at its own cost has no mode (CR 712.8c).
        Some(super::EXILE_PERMIT | cast_as::NORMAL) => price::OWN,
        // A face-down cast (CR 702.37c) is by any permission but a free one.
        Some(cast_as::FACE_DOWN) => u8::MAX,
        // A further face keeps its own mode at every price (`super::faced`, CR 709.3).
        Some(cast_as::HALF | cast_as::INSET | cast_as::PROTOTYPE | cast_as::TRANSFORMED) => FACE,
        _ => return false,
    };
    let by = |p: &Permit| match paid {
        FACE => true,
        u8::MAX => p.price != price::FREE,
        _ => p.price == paid,
    };
    r.links.iter().any(|rec| {
        let (was, (who, at)) = (ObjRef::from_u32(rec.owner), parts(rec.value));
        rec.link == PLAY_PERMIT
            && who == seat
            && was.slot == o.slot
            && zone::next_incarnation(was.incarnation) == o.incarnation
            && prog.permit(at).is_some_and(|p| p.into_exile && by(p))
    })
}

#[cfg(test)]
mod tests;
