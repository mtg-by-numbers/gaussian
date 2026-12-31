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
//! - The mark of a permission over the cards exiled with its source ([`Permit::exiled_with`]) names that
//!   source, there or gone, and the cards are asked for each time: one that it exiles later is covered
//!   too (CR 611.2c, 607.2a).
//! - "One of them" ([`Permit::one`]) is one mark for one play: [`used`] says which the play uses up, and
//!   its row is freed as the cast begins, under the cast's own mark, or as the land is played.
//! - A row over cards named one by one has the same mark on each, so the play of one frees them all.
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
use gx_state::event::emit::dur;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::{SlotWalk, costmods};
use super::ruled::RecAt;
use super::spend::Spend;
use crate::control::land::land_faces;
use crate::control::{Ctx, GameStore, StepError, step};
use crate::marks::link::{PLAY_PERMIT, play_permit};

/// The mark's bit that says its last turn has begun.
const LAST: u16 = 1 << 15;
/// The bits of the row index, above the seat's three.
const ROW: u16 = 0xFFF;
/// Each index a program may hold has room in the mark: a program with more rows is not built.
const _: () = assert!(gx_prog::side::PERMIT_ROWS == ROW as usize + 1);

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

/// Whether the marks `a` and `b` are of one player and one row, whether or not its last turn has begun.
pub(crate) const fn alike(a: u16, b: u16) -> bool {
    a & !LAST == b & !LAST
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
        until::END_OF_COMBAT_ON_YOUR_NEXT_TURN => !last || cursor < step::id::CLEANUP,
        until::DURING_YOUR_NEXT_TURN => last && cursor < step::id::CLEANUP,
        // Engine point (CR 611.2a): wrong, no attack is asked for.
        until::TURNS_ITS_EXILER_ATTACKED => {
            last || gx_state::mutant::on("permit-needs-no-attack-of-its-exiler")
        }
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
    // The row is older than the turn that begins.
    let own = dur::is_your_next_turn(seat, active, false);
    let last = rec.value & LAST != 0;
    match p.until {
        // The wrong engine (`held-permit-ends-with-turn`) ends it with the turn.
        until::WHILE_THERE if gx_state::mutant::on("held-permit-ends-with-turn") => Turned::Ends,
        until::WHILE_THERE
        | until::YOUR_NEXT_UPKEEP
        | until::ANOTHER_IS_EXILED
        | until::ITS_EXILER_IS_CONTROLLED => Turned::Stays,
        // The turn of the attack is over.
        until::TURNS_ITS_EXILER_ATTACKED if last => Turned::Last(rec.value & !LAST),
        until::TURNS_ITS_EXILER_ATTACKED => Turned::Stays,
        until::YOUR_NEXT_TURN if own => Turned::Ends,
        _ if last => Turned::Ends,
        until::YOUR_NEXT_TURN => Turned::Stays,
        // The wrong engine (`permit-row-ends-as-its-last-turn-begins`) ends it here.
        _ if own && gx_state::mutant::on("permit-row-ends-as-its-last-turn-begins") => Turned::Ends,
        _ if own => Turned::Last(rec.value | LAST),
        _ => Turned::Stays,
    }
}

/// What can begin or end a permission of the active player in the course of a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Point {
    /// The turn begins: [`turned`].
    Turn,
    /// The upkeep step begins (CR 503.1); one that is skipped doesn't (CR 500.11).
    Upkeep,
    /// The combat phase ends (CR 511.3).
    CombatEnds,
    /// This creature was declared as an attacker (CR 508.1k).
    Attack(u32),
}

/// What `at`, any point but the turn's beginning, does to the row `rec` of the active player.
pub(super) fn passed(
    r: &gx_state::event::RegionsRef<'_>,
    prog: &dyn Program,
    rec: &LinkedAbilityRecord,
    at: Point,
) -> Turned {
    let (seat, row) = parts(rec.value);
    let Some(p) = prog.permit(row).filter(|_| seat == r.turn_plan.active) else {
        return Turned::Stays;
    };
    let last = rec.value & LAST != 0;
    match (p.until, at) {
        // Engine point (CR 611.2a): wrong, the upkeep doesn't end it.
        (until::YOUR_NEXT_UPKEEP, Point::Upkeep)
            if !gx_state::mutant::on("permit-row-outlives-upkeep") =>
        {
            Turned::Ends
        }
        // Engine point (CR 511.3): wrong, it lasts to the end of that turn.
        (until::END_OF_COMBAT_ON_YOUR_NEXT_TURN, Point::CombatEnds)
            if last && !gx_state::mutant::on("permit-row-outlives-combat") =>
        {
            Turned::Ends
        }
        (until::TURNS_ITS_EXILER_ATTACKED, Point::Attack(source)) if !last => {
            // Engine point (CR 607.2a): wrong, any creature that attacks will do.
            if gx_state::mutant::on("permit-for-any-attacker") || exiler(r, source, rec.owner) {
                Turned::Last(rec.value | LAST)
            } else {
                Turned::Stays
            }
        }
        _ => Turned::Stays,
    }
}

/// Whether `seat` controls the permanent `source` now (CR 611.2b): one phased out is nobody's (CR 702.26d).
pub(crate) fn controls(r: &gx_state::event::RegionsRef<'_>, seat: u8, source: u32) -> bool {
    gx_state::store::resolve(r.slots, ObjRef::from_u32(source))
        .and_then(|s| r.slots.get(usize::from(s)))
        .is_some_and(|s| {
            s.zone == zone::battlefield(r.n)
                && s.status & zone::status::PHASED_OUT == 0
                && s.controller() == seat
        })
}

/// Whether the permanent `source` exiled the card `card`, whatever text it has now: a copy of another until
/// end of turn is still the one that did (CR 113.7).
fn exiler(r: &gx_state::event::RegionsRef<'_>, source: u32, card: u32) -> bool {
    let cells = (r.slots, r.links, r.links_free, r.n);
    // Engine point (CR 508.1k): wrong, only while it has the ability that did.
    let origin = if gx_state::mutant::on("permit-asks-the-attackers-present-text") {
        crate::exec::origin(crate::chosen::choices_ref(r), (0, source))
    } else {
        gx_view::ce::linked::origin_of(cells, card)
    };
    let by = gx_view::ce::linked::Asker {
        source,
        link: LINK,
        origin,
    };
    let card = ObjRef::from_u32(card);
    gx_state::store::resolve(r.slots, card).is_some()
        && crate::exec::exiled_by(cells, by, card.slot)
}

/// Whether `seat` controls the permanent that exiled `card`: one that left and came back is another
/// (CR 400.7).
#[cold]
fn exiler_is_controlled(r: &gx_state::event::RegionsRef<'_>, seat: u8, card: u32) -> bool {
    // Engine point (CR 611.2b): wrong, the permission stays when the permanent has gone.
    gx_state::mutant::on("permit-outlives-its-exiler")
        || r.slots.iter().enumerate().any(|(i, s)| {
            let source = ObjRef {
                slot: i as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            controls(r, seat, source) && exiler(r, source, card)
        })
}

/// The first row of the link pool whose permission is over for good as `source` is no longer its seat's: it
/// goes to the player `to`, or phases out (`None`; CR 611.2b).
pub(crate) fn lost(
    r: &gx_state::event::RegionsRef<'_>,
    prog: &dyn Program,
    (source, to): (u32, Option<u8>),
) -> Option<usize> {
    crate::marks::used_rows(r.links_free, r.links.len()).find(|&i| {
        r.links.get(i).is_some_and(|rec| {
            let (seat, row) = parts(rec.value);
            rec.link == PLAY_PERMIT
                && to != Some(seat)
                && prog
                    .permit(row)
                    .is_some_and(|p| p.until == until::ITS_EXILER_IS_CONTROLLED)
                && exiler(r, source, rec.owner)
        })
    })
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
    /// For another cost rather than its mana cost, life equal to the mana value (CR 118.9), or for mana beside its own
    /// (CR 601.2f): the front end reads no other (`gx-front::lower::player_rule::named`). Known gap: of two such
    /// permissions for one card the first is listed.
    pub cost: Option<RecAt>,
}

/// The slot and card of `owner` while it is still the same object in exile or a graveyard (CR 400.7).
fn marked<G: GameStore>(g: &mut G, owner: u32) -> Option<(u16, u16)> {
    let (o, r) = (ObjRef::from_u32(owner), g.regions());
    let s = r.slots.get(usize::from(o.slot))?;
    let public = s.zone == zone::exile(r.n) || super::exile_permit::in_graveyard(s.zone, r.n);
    (s.incarnation == o.incarnation && public).then_some((o.slot, s.card))
}

/// The link of "exiled with this" on a face that tells no two of them apart; the compile makes no such
/// permission on another face (`gx-compile::routine::cast_permit`).
const LINK: u16 = 0;

/// The card in `slot` when the permission `p` of a mark on `owner` is for it (CR 400.7, 607.2a).
fn names<G: GameStore>(g: &mut G, p: &Permit, owner: u32, slot: u16) -> Option<u16> {
    if !p.exiled_with {
        return marked(g, owner).filter(|m| m.0 == slot).map(|m| m.1);
    }
    let r = g.regions_ref();
    let s = r.slots.get(usize::from(slot));
    let card = s.filter(|s| s.zone == zone::exile(r.n))?.card;
    let any = gx_state::mutant::on("exiled-with-permit-takes-any-card");
    let by = gx_view::ce::linked::Asker {
        source: owner,
        link: LINK,
        origin: crate::exec::origin(crate::chosen::choices_ref(&r), (0, owner)),
    };
    (any || crate::exec::exiled_by((r.slots, r.links, r.links_free, r.n), by, slot)).then_some(card)
}

/// Whether row `i` is a permission for the card in `slot`, whoever has it, open or not.
fn on<G: GameStore>(g: &mut G, prog: &dyn Program, i: usize, slot: u16) -> bool {
    let rec = (g.regions().links.get(i)).filter(|rec| rec.link == PLAY_PERMIT);
    rec.copied().is_some_and(|rec| {
        let with = prog.permit(parts(rec.value).1).filter(|p| p.exiled_with);
        with.map_or(ObjRef::from_u32(rec.owner).slot == slot, |p| {
            names(g, p, rec.owner, slot).is_some()
        })
    })
}

/// The permission of row `i` of the link pool with the object its mark names, when it is `seat`'s and
/// open, and its condition holds.
fn held<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'a, '_, J, L, G, C>,
    seat: u8,
    i: usize,
) -> Option<(&'a Permit, u32)> {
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
    if !p.exiled_with && !p.one {
        let (slot, _) = marked(cx.g, rec.owner)?;
        // CR 109.5, 400.3: a permission for the card itself from a graveyard exists only where the
        // card is in the graveyard of the player who gets it. A permission for one card among those
        // a move put in graveyards (CR 701.17a, `Permit::one`) covers its own owner's graveyard too.
        // Engine point (CR 109.5): wrong, the card in another seat's graveyard is still offered.
        let r = cx.g.regions_ref();
        let here = r.slots.get(usize::from(slot));
        if let Some(s) = here
            && super::exile_permit::in_graveyard(s.zone, r.n)
            && s.zone != zone::graveyard(usize::from(who))
            && !gx_state::mutant::on("permit-grave-grant-of-another")
        {
            return None;
        }
    }
    if p.until == until::ITS_EXILER_IS_CONTROLLED
        && !exiler_is_controlled(&cx.g.regions_ref(), who, rec.owner)
    {
        return None;
    }
    // The wrong engine (`held-permit-condition-ignored`) never asks.
    let asked = p.cond.kind != cond::NONE && !gx_state::mutant::on("held-permit-condition-ignored");
    (!asked || holds(cx, p, (seat, rec.owner))).then_some((p, rec.owner))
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

/// Whether `p` covers the spell that face `face` of `card`, in `slot`, would be (CR 601.3e).
fn covers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Permit,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
) -> bool {
    let prog = cx.env.derive.prog;
    // Engine point (CR 716.3): wrong, the main face may be cast by an Adventure-only permission.
    if p.price == price::ADVENTURE
        && !gx_state::mutant::on("adventure-permit-allows-main-face")
        && (prog.layout(card) != gx_view::ce::part::layout::ADVENTURE || face != 1)
    {
        return false;
    }
    // The wrong engine (`permit-row-covers-any-spell`) asks nothing of it.
    let Some(f) =
        (p.spells.as_ref()).filter(|_| !gx_state::mutant::on("permit-row-covers-any-spell"))
    else {
        return true;
    };
    let would = costmods::as_spell(cx, seat, (slot, face), None);
    let cand = costmods::filter_candidate(prog, seat, (card, face), would, f);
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
    for i in 0..cx.g.regions().links.len() {
        let Some((p, owner)) = held(cx, seat, i) else {
            continue;
        };
        let all = if p.exiled_with {
            0..cx.g.regions().slots.len() as u16
        } else {
            let slot = ObjRef::from_u32(owner).slot;
            slot..slot + 1
        };
        for slot in all {
            if let Some(card) = names(cx.g, p, owner, slot)
                && plays(cx, p, seat, (slot, card), lands)
            {
                walk.insert(slot);
            }
        }
    }
}

/// Whether `p` lets `seat` play `card` as a land (`lands`), or cast one of its faces.
fn plays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Permit,
    seat: u8,
    (slot, card): (u16, u16),
    lands: bool,
) -> bool {
    let prog = cx.env.derive.prog;
    if lands {
        land_faces(prog, prog.features().faces, card) != 0
            && p.price != price::ADVENTURE
            && (!p.cast_only || gx_state::mutant::on("permit-row-cast-only-plays-lands"))
    } else {
        super::faced::spells_of(prog, card).any(|f| covers(cx, p, seat, (slot, card, f)))
    }
}

/// The price a cast that begins with the cast-as mode `mode`, the frame's price `how` and `free` pays by
/// ([`price`]); `None` for a face-down one, which any permission but a free one allows (CR 702.37c).
fn paid(mode: u8, how: u16, free: bool) -> Option<u8> {
    use super::super::price as frame;
    use super::exile_permit::{HELD_CAST_AS, HELD_CAST_AS_COLOUR, HELD_CAST_AS_TWO};
    match (mode, frame::alone(how)) {
        _ if free => Some(price::FREE),
        (gx_state::event::emit::cast_as::FACE_DOWN, _) => None,
        (HELD_CAST_AS, _) | (_, frame::ANY_TYPE) => Some(price::ANY_TYPE),
        (HELD_CAST_AS_COLOUR, _) | (_, frame::ANY_COLOUR) => Some(price::ANY_COLOUR),
        (HELD_CAST_AS_TWO, _) | (_, frame::TWO) => Some(price::TWO),
        (_, frame::COST) => Some(price::COST),
        _ => Some(price::OWN),
    }
}

/// Whether the card itself gives the leave to cast it from the zone `from` in the cast operand's mode
/// `mode`: the keyword printed on it, not the cast-as mode that a permission to play one card of several
/// shares. Disturb gives leave from its owner's graveyard (CR 702.146a) and aftermath from its owner's
/// graveyard alone (CR 702.127a); More Than Meets the Eye is only an alternative cost (CR 702.162a).
fn printed_leave(prog: &dyn Program, card: u16, from: u8, mode: u8, own: bool) -> bool {
    use super::{AFTERMATH, TRANSFORMED, aftermath, disturb};
    use crate::exec::zone_code::GRAVEYARD;
    match mode {
        AFTERMATH => own && from == GRAVEYARD && aftermath::has(prog, card),
        TRANSFORMED => {
            own && from == GRAVEYARD
                && (disturb::record(prog, card).is_some()
                    || gx_state::mutant::on("one-of-permit-kept-by-a-converted-cast"))
        }
        _ => false,
    }
}

/// Whether a cast from the zone `from` in the listed mode `mode` may be by a permission of this file: a card
/// in a graveyard is also cast by what it prints or a permanent says, in modes of their own. Disturb and
/// aftermath are such permissions for its owner alone, for whom the card is in their `own` graveyard; another
/// player casts the aftermath half by a permission (CR 702.127a, 702.146a).
pub(in crate::control) fn may_be_by(
    prog: &dyn Program,
    card: u16,
    from: u8,
    mode: u8,
    nibble: u8,
    own: bool,
) -> bool {
    use super::{AFTERMATH, FLASHBACK, FREE_HAND, GRAVE_TYPE, TOP, TRANSFORMED, YARD};
    use crate::exec::zone_code::{EXILE, GRAVEYARD};
    let printed = match mode {
        FLASHBACK | YARD | TOP | FREE_HAND | GRAVE_TYPE => true,
        // Engine point (CR 601.3): wrong, what the card prints uses the other permission up.
        AFTERMATH | TRANSFORMED => {
            !gx_state::mutant::on("one-of-permit-used-by-a-printed-one")
                && (printed_leave(prog, card, from, mode, own)
                    // Engine point (CR 601.3): wrong, a rule's converted cast spends a permit row too.
                    || mode == TRANSFORMED
                        && super::top_permit::converted_rule_face(nibble)
                        && !gx_state::mutant::on("one-of-permit-used-by-a-converted-rule"))
        }
        _ => false,
    };
    from == EXILE
        || from == GRAVEYARD
            && !printed
            // Engine point (CR 601.3): wrong, only a card in exile was one of several.
            && !gx_state::mutant::on("one-of-permit-kept-by-a-cast-from-a-graveyard")
}

/// The effective payment price of `p` (`ADVENTURE` pays the Adventure face's own mana cost).
const fn eff_price(p: &Permit) -> u8 {
    match p.price {
        price::ADVENTURE => price::OWN,
        other => other,
    }
}

/// The permission that a play is by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::control) struct By {
    /// Its row, where the play uses it up: a permission to play one card of several (CR 601.3).
    pub one: Option<u16>,
    /// A land played by it enters tapped (CR 614.1d).
    pub tapped: bool,
}

/// The permission by which `seat` plays the card in `slot`, still where the permission names it, as its
/// face `face`. `cast` is how a cast is paid for (its mode, the cast operand's face
/// nibble, the frame's price, free), `None` for a land play. Nobody is
/// asked: it is one that costs its player least, one without a count that has no land enter tapped, then without a count,
/// then the first.
pub(in crate::control) fn used<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    cast: Option<(u8, u8, u16, bool)>,
) -> By {
    let prog = cx.env.derive.prog;
    if prog.side_flags() & gx_prog::side::flag(gx_prog::side::PERMIT) == 0
        || !crate::marks::any_mark(cx.g, PLAY_PERMIT)
    {
        return By::default();
    }
    let kept = gx_state::mutant::on("one-of-permit-never-used-up");
    let pays = cast.map(|(mode, _nibble, how, free)| paid(mode, how, free));
    let mut best: Option<By> = None;
    for i in 0..cx.g.regions().links.len() {
        let Some((p, owner)) = held(cx, seat, i) else {
            continue;
        };
        let Some(card) = names(cx.g, p, owner, slot) else {
            continue;
        };
        // The cast listed beside that of a permission that exiles is not by it ([`both`]).
        if p.into_exile && cast.is_some_and(|c| c.0 == super::TURN) {
            continue;
        }
        let by = match pays {
            None => plays(cx, p, seat, (slot, card), true),
            Some(None) => eff_price(p) != price::FREE && covers(cx, p, seat, (slot, card, face)),
            Some(Some(how)) => eff_price(p) == how && covers(cx, p, seat, (slot, card, face)),
        };
        // Engine point (CR 601.3): wrong, any play of the card uses the permission for one up.
        let any = p.one && gx_state::mutant::on("one-of-permit-used-up-by-any-play");
        if !by && !any {
            continue;
        }
        let this = By {
            one: (p.one && !kept).then_some(i as u16),
            tapped: p.tapped && cast.is_none(),
        };
        if any {
            return this;
        }
        let rank = |b: &By| (b.one.is_some(), b.tapped);
        if best.is_none_or(|b| rank(&this) < rank(&b)) {
            best = Some(this);
        }
    }
    best.filter(|_| !ruled(cx, seat, (slot, face), cast, pays))
        .unwrap_or_default()
}

/// Whether a permission without a count that is no row of this file allows the play of [`used`], paid for
/// by `pays` ([`paid`]): a permanent's own rule for the card, or a rule of the turn for a graveyard. In the
/// mode of the rows here a cast is by one of them, which its player chose beside the rule's.
#[cold]
#[inline(never)]
fn ruled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    cast: Option<(u8, u8, u16, bool)>,
    pays: Option<Option<u8>>,
) -> bool {
    let Some(how) = pays else {
        return super::exile_rule::plays_land(cx, seat, slot);
    };
    how != Some(price::FREE) && super::exile_rule::terms(cx, seat, (slot, face)).is_some()
        || how == Some(price::OWN)
            && cast.is_some_and(|c| c.0 != super::EXILE_PERMIT)
            // Engine point (CR 601.3): wrong, the cast by the rule uses the permission up.
            && !gx_state::mutant::on("one-of-permit-used-by-a-rule-of-the-turn")
            && super::turn_permit::names(cx, seat, (slot, face))
}

/// Frees row `row`, which a play used up ([`used`]), and with it the marks of the other cards that its
/// permission named: it was for one of them.
pub(in crate::control) fn use_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: Option<u16>,
) -> Result<(), StepError> {
    let Some(row) = row else {
        return Ok(());
    };
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let value = r.links.get(usize::from(row)).map(|rec| rec.value);
    // Engine point (CR 601.3): wrong, each of them may be played.
    let pair = value.filter(|&v| {
        prog.permit(parts(v).1).is_some_and(|p| !p.exiled_with)
            && !gx_state::mutant::on("one-of-permit-spares-the-others")
    });
    let b = cx.batch()?;
    let clear = gx_state::event::Event::new(gx_state::event::EventKind::LinkClear, b);
    cx.emit_with(&clear.with_c(u32::from(row)), &[])?;
    for i in 0..pair.map_or(0, |_| cx.g.regions().links.len()) {
        let r = cx.g.regions();
        let rec = r.links.get(i).filter(|rec| rec.link == PLAY_PERMIT);
        if rec.is_some_and(|rec| Some(rec.value) == pair) {
            cx.emit_with(&clear.with_c(i as u32), &[])?;
        }
    }
    Ok(())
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
        let all = gx_state::mutant::on("held-permit-any-mana-everywhere")
            && (cx.g.regions().links.get(i)).is_some_and(|r| r.link == PLAY_PERMIT);
        if !all && !on(cx.g, prog, i, slot) {
            continue;
        }
        let t: &mut Terms = out.get_or_insert_default();
        let Some((p, _)) = held(cx, seat, i) else {
            continue;
        };
        let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
            continue;
        };
        if !covers(cx, p, seat, (slot, card, face)) {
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
            // Engine point (CR 118.9): wrong, the card is cast for its mana cost.
            price::COST if !gx_state::mutant::on("permit-row-cost-unread") => {
                let row = cx.g.regions().links.get(i).map(|rec| parts(rec.value).1);
                t.cost = t.cost.or(row.map(RecAt::of_permit));
                continue;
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
        if on(cx.g, prog, i, slot)
            && let Some((p, owner)) = held(cx, seat, i)
            && let Some(card) = names(cx.g, p, owner, slot)
            && covers(cx, p, seat, (slot, card, face))
        {
            match p.price {
                price::FREE | price::COST => {}
                price::OWN | price::ADVENTURE if p.into_exile => exiling = true,
                price::OWN | price::ADVENTURE => plain = true,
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
        price::OWN => matches!(eff_price(p), price::OWN | price::COST),
        _ => eff_price(p) == paid,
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
