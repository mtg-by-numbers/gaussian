//! `gx-core::act::entering::chosen`: the "as this enters, choose a creature
//! type, a colour or a word" rows of an entering batch (CR 614.1c, 614.12,
//! 607.2, 607.2f, 205.3m, 105.1).
//!
//! A face whose [`Entry::choose`] names a kind of value ([`gx_prog::chosen`])
//! makes its controller choose as the permanent enters, so the
//! choice exists from the moment it is on the battlefield (614.12) and the
//! abilities that read "the chosen type" find it (607.2), or the anchored
//! abilities of the word it chose (607.2m, 614.12b). Staging inserts one `LinkSet` row per kind
//! right after the move and its `Attach`/`TurnFaceDown` rows, naming the
//! object the move makes (the counter rows go after it): the row holds
//! [`MARK_PENDING`] until the controller answers, and the batch waits in a
//! `Replace` frame's entry stage until then (`crate::control::replace`), so
//! no row is ever written before the answer.
//!
//! A staged mark row is one of the rows that name the object a move makes
//! ([`super::made`], [`super::resolves`]), so it leaves with a move that a
//! replacement dropped or redirected (CR 614.5, 616.1f). The choice of the
//! permanent's controller-to-be is the seat it will have (`chooser`), read
//! before the move: a spell resolving keeps its controller (CR 110.2a,
//! 609.3), anything else enters under its owner's control.

use gx_prog::chosen::{self as table, kind};
use gx_prog::enter::Entry;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone;

use crate::chosen::{
    AMPLIFY_LINK, CHOSEN_NUMBER_LINK, CHOSEN_PLAYER_LINK, CHOSEN_TYPE_LINK, COUNTER_CHOICE_LINK,
    DEVOUR_LINK, ENTER_PRICE_LINK, ENTERS_UNDER_LINK, ENTERS_WHEN_LINK, ENTRY_COPY_LINK,
    MARK_PENDING, RIOT_LINK, TRIBUTE_ASKING, TRIBUTE_LINK, UNLEASH_LINK,
};

/// The link ids the entry `e` asks for, one row each, in the order they are
/// asked (CR 614.1c, 614.12): its kinds of chosen value, and the size choice of
/// CR 208.2b (614.12a) when the entry lists sizes.
pub(crate) fn links(e: &Entry) -> impl Iterator<Item = u16> {
    let size = (e.chooses_size() || e.chooses_becomes())
        .then_some(kind::SIZE)
        .into_iter();
    (e.choose.into_iter().chain(size))
        .filter_map(table::row)
        .map(|r| r.link)
}

/// The `LinkSet` row of a staged mark: object `me` (the one the move makes)
/// and link `link`, holding [`MARK_PENDING`] until the controller answers.
pub(crate) fn mark_row(batch: u16, me: u32, link: u16) -> Event {
    Event::new(K::LinkSet, batch)
        .with_a(me)
        .with_b(u32::from(link) | u32::from(MARK_PENDING) << 16)
}

/// The mark link `ev` carries, if it is one of ours (a `LinkSet` row with the
/// link of a chosen value or of another entry choice).
pub(crate) fn link_of(ev: &Event) -> Option<u16> {
    if ev.kind != K::LinkSet as u8 {
        return None;
    }
    let link = ev.b as u16;
    (matches!(
        link,
        super::chapter::READ_AHEAD_LINK
            | RIOT_LINK
            | ENTER_PRICE_LINK
            | UNLEASH_LINK
            | DEVOUR_LINK
            | AMPLIFY_LINK
            | TRIBUTE_LINK
            | ENTRY_COPY_LINK
            | ENTERS_WHEN_LINK
            | COUNTER_CHOICE_LINK
            | ENTERS_UNDER_LINK
            | crate::marks::link::ENTERED_KEYWORD
    ) || table::of_link(link).is_some())
    .then_some(link)
}

/// Whether `ev` is a mark row still waiting for its controller's answer, or
/// an Aura's host row still waiting for its choice (CR 303.4f), what an entering creature attacks (508.4), or a card's
/// place in a library (401.4).
#[inline(always)]
pub(crate) fn pending(ev: &Event) -> bool {
    (ev.kind == K::LinkSet as u8
        || ev.kind == K::Attach as u8
        || ev.kind == K::DeclareAttacker as u8
        || ev.kind == K::Shuffle as u8)
        && waits(ev)
}

fn waits(ev: &Event) -> bool {
    let v = (ev.b >> 16) as u16;
    // CR 702.104a: tribute asks twice, the opponent to ask and then that opponent.
    let asking = link_of(ev) == Some(TRIBUTE_LINK) && v & 0xFF00 == TRIBUTE_ASKING;
    (link_of(ev).is_some() && v == MARK_PENDING) || asking || super::aura::object_pending(ev)
}

/// Whether `ev` is a read-ahead or riot mark row still waiting for its
/// answer, the marks asked before phase 1 runs: each sets the counters the
/// permanent enters with, which the counter replacements then modify, or the
/// life paid for it, which those of a loss of life do
/// (CR 702.155b, 702.136a, 119.4, 614.12, 616.1).
pub(crate) fn ahead_pending(ev: &Event) -> bool {
    pending(ev) && is_ahead(ev)
}

/// Operand `c` of the mark of a creature type, a player or a number that is asked before phase 1 runs (`super::retype`).
pub(super) const EARLY: u32 = 1;

/// Whether mark `ev` is asked before phase 1 runs (see [`ahead_pending`]).
pub(crate) fn is_ahead(ev: &Event) -> bool {
    match link_of(ev) {
        Some(RIOT_LINK) => !gx_state::mutant::on("riot-asked-after-replacements"),
        Some(CHOSEN_TYPE_LINK | CHOSEN_PLAYER_LINK | CHOSEN_NUMBER_LINK) => ev.c() == EARLY,
        Some(link) => {
            is_first(link)
                || matches!(
                    link,
                    super::chapter::READ_AHEAD_LINK
                        | ENTER_PRICE_LINK
                        | COUNTER_CHOICE_LINK
                        | UNLEASH_LINK
                        | DEVOUR_LINK
                        | AMPLIFY_LINK
                        | TRIBUTE_LINK
                )
        }
        None => false,
    }
}

/// Whether mark `link` is asked before the rest of the entry is even staged: under whose control it
/// enters, then as a copy of what (CR 616.1b, 616.1c; [`super::copying::restage`]).
pub(crate) fn is_first(link: u16) -> bool {
    link == ENTRY_COPY_LINK || link == ENTERS_UNDER_LINK
}

/// Whether `ev` is the pending mark of a choice of the object the move `mv` makes that is part of
/// its own option of the order (CR 616.1e; [`super::asks`]). Phase 1 stops at that move until it is
/// answered. Devour, amplify, tribute and a copy are asked outside the order.
pub(crate) fn own_asked(mv: &Event, ev: &Event) -> bool {
    mv.kind == K::ZoneMove as u8
        && ObjRef::from_u32(mv.a).slot == ObjRef::from_u32(ev.a).slot
        && link_of(ev).is_some_and(|l| {
            !matches!(
                l,
                DEVOUR_LINK | AMPLIFY_LINK | TRIBUTE_LINK | ENTRY_COPY_LINK | ENTERS_UNDER_LINK
            )
        })
        && pending(ev)
}

/// Whether `ev` is a `LinkSet` that names the object a move of its batch makes:
/// a mark of ours ([`is_mark`]), a cast spell's mana record carried onto its
/// permanent (`mana::spent::is_carry`), or its carried convoke rows
/// (`cost_link::is_convoked_carry`; CR 400.7, 601.2h, 702.51c).
pub(crate) fn names_made_object(ev: &Event) -> bool {
    is_mark(ev)
        || crate::mana::spent::is_carry(ev)
        || crate::control::cast::cost_link::is_convoked_carry(ev)
}

/// Whether `ev` is a mark row of ours, answered or not (CR 614.1c).
#[cold]
#[inline(never)]
pub(crate) fn is_mark(ev: &Event) -> bool {
    link_of(ev).is_some()
}

/// The seat that chooses for the object a mark row names: the controller the
/// object will have entered under (CR 110.2a, 609.3), read from its slot
/// before the move folds (a spell resolving keeps its controller; anything
/// else enters under its owner's control). The row names the object the move
/// makes, whose incarnation does not exist yet, so only the slot is read; a
/// freed slot (`zone::NONE`) returns `None`.
pub(crate) fn chooser<G: EmitStore + ?Sized>(g: &mut G, me: u32) -> Option<u8> {
    let r = g.regions();
    let s = r.slots.get(usize::from(ObjRef::from_u32(me).slot))?;
    if s.zone == zone::NONE {
        return None;
    }
    let seat = if s.zone == zone::stack(r.n) || s.zone == zone::battlefield(r.n) {
        s.controller()
    } else {
        s.owner()
    };
    (usize::from(seat) < r.n).then_some(seat)
}

/// The seat that chooses for staged mark `row` in `rows` naming `me`: looks
/// backwards from `row` for the nearest `ZoneMove` of `me`'s slot so a
/// `Cause::Create` token copy (whose uncommitted slot is still free) returns
/// its controller `(mv.b >> 24) as u8` (CR 707.2, 614.1c, 614.12) and a
/// move that names a seat returns it (`grant::named_seat`; CR 110.2a, 305.1); any other
/// move falls back to [`chooser`].
pub(crate) fn chooser_in<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    row: usize,
    me: u32,
) -> Option<u8> {
    let slot = ObjRef::from_u32(me).slot;
    if let Some(mv) = rows
        .get(..row)
        .unwrap_or(&[])
        .iter()
        .rev()
        .find(|m| m.event_kind() == Some(K::ZoneMove) && ObjRef::from_u32(m.a).slot == slot)
    {
        if mv.cause == zone::Cause::Create as u8 {
            let seat = super::own::create_ctl(mv);
            return (usize::from(seat) < g.regions().n).then_some(seat);
        }
        if let Some(seat) = super::grant::named_seat(g.regions().n, mv) {
            return Some(seat);
        }
    }
    chooser(g, me)
}

/// Phase 1 is over: the answered marks of a price paid to enter, of a choice of counters, and of
/// a copiable entry form go (`control::replace::entry::{price,counters,becomes}` keep them while
/// own effects wait for the order).
pub(crate) fn settled(rows: &mut crate::replace::Rows<'_>) {
    let mut i = 0;
    while let Some(ev) = rows.rows().get(i) {
        let drop = match link_of(ev) {
            Some(ENTER_PRICE_LINK | COUNTER_CHOICE_LINK) => true,
            // Engine point (CR 616.1e): wrong, leaves the answered form mark in the links pool.
            Some(crate::chosen::CHOSEN_SIZE_LINK) => {
                ev.flags() & gx_state::event::emit::CE_ADD_MADE != 0
                    && !gx_state::mutant::on("chosen-size-mark-leaks")
            }
            _ => false,
        };
        if drop && !pending(ev) {
            rows.remove(i);
        } else {
            i += 1;
        }
    }
}
