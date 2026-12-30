//! `gx-core::act::entering::picks`: what the pick list of a permanent that enters offers: the creatures
//! devour may sacrifice (CR 702.82a), or the permanents of its quality (CR 702.82c), and the cards amplify may reveal (CR 702.38a).
//!
//! The list itself is a frame (`control::replace::entry::devour`). A created token whose list would
//! be empty is not asked at all ([`pass`]): each question suspends the whole batch, and many tokens
//! with nothing to pick would do so one after the other within one answer.

use gx_prog::enter::Entry;
use gx_prog::filter::{Filter, FilterCx};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};

use super::chosen;
use crate::chosen::{AMPLIFY_LINK, DEVOUR_LINK};
use crate::control::activate::SLOT_WORDS;
use crate::replace::{ReplError, Rows};

/// The most picks one list takes (rows in a batch are bounded, `crate::replace::MAX_ROWS`).
pub(crate) const MAX_PICKS: u8 = 64;

/// Whether mark `link` is a pick-list choice.
pub(crate) const fn is_pick(link: u16) -> bool {
    link == DEVOUR_LINK || link == AMPLIFY_LINK
}

/// The list of one mark: what it takes, for whom.
pub(crate) struct Offer {
    link: u16,
    seat: u8,
    /// What a revealed card must share a creature type with (CR 614.12, 702.38a).
    mine: Option<ChEntry>,
    /// What devour sacrifices when that isn't creatures (CR 702.82c).
    of: Option<Filter>,
    /// The slots of the objects the batch moves already.
    moving: [u64; SLOT_WORDS / 2],
}

impl Offer {
    /// The list of mark `link` of `seat`, for the object that enters as `mine`; `e` is the entry of its face.
    pub(crate) fn new(link: u16, seat: u8, mine: Option<ChEntry>, e: Option<&Entry>) -> Self {
        // Engine point (CR 702.82c): wrong, any devour sacrifices creatures.
        let creatures = gx_state::mutant::on("devour-quality-is-creatures");
        let of = e.and_then(Entry::devours).filter(|_| !creatures);
        Self {
            link,
            seat,
            mine,
            of: of.map(|c| c.filter),
            moving: [0; SLOT_WORDS / 2],
        }
    }

    /// Whether devour sacrifices the permanent `s` with the characteristics `e` for what it is.
    fn devoured(&self, prog: &dyn Program, (s, i): (&Slot, usize), e: &ChEntry) -> bool {
        let Some(f) = &self.of else {
            return chars::types(e) & ty::CREATURE != 0;
        };
        let me = ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        };
        let cx = FilterCx {
            controller: self.seat,
            ..FilterCx::EMPTY
        };
        let c = chars::candidate(prog, e, me.to_u32(), f, Some(s));
        gx_prog::filter::test(f, &c, &cx)
    }

    /// Leaves out what staged row `ev` moves: a card that enters in the same batch (CR 702.38a), or
    /// a creature sacrificed for another permanent of it (CR 614.13a).
    pub(crate) fn staged(&mut self, ev: &Event) {
        let slot = ObjRef::from_u32(ev.a).slot;
        if ev.event_kind() == Some(K::ZoneMove)
            && let Some(w) = self.moving.get_mut(usize::from(slot) / 64)
        {
            *w |= 1 << (slot % 64);
        }
    }

    /// Whether the object in slot `i` may be picked.
    pub(crate) fn takes<G: EmitStore + Source + ?Sized>(
        &self,
        g: &mut G,
        (prog, ch): (&dyn Program, &View<'_>),
        i: usize,
    ) -> bool {
        let r = g.regions();
        let (Some(s), Some(e)) = (r.slots.get(i), chars::get(ch, i)) else {
            return false;
        };
        let free = (self.moving.get(i / 64)).is_some_and(|w| w >> (i % 64) & 1 == 0);
        if self.link == AMPLIFY_LINK {
            return s.zone == zone::hand(usize::from(self.seat))
                && !zone::no_card(s, r.n)
                && free
                && self.mine.as_ref().is_some_and(|m| shares(prog, m, &e));
        }
        s.zone == zone::battlefield(r.n)
            && s.status & status::PHASED_OUT == 0
            && e.controller() == self.seat
            && self.devoured(prog, (s, i), &e)
            // Engine point (CR 614.13a): wrong, a creature is chosen for two permanents.
            && (free || gx_state::mutant::on("devour-takes-a-creature-twice"))
    }
}

/// What the pick list of the mark at row `at` of `rows` compares a card with: the permanent the mark is for, as
/// it would exist on the battlefield (CR 614.12, 702.38a), so with the exceptions of what it copies (CR 707.9b)
/// and the effects it meets there.
pub(crate) fn entering<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (prog, ch): (&dyn Program, &View<'_>),
    rows: &[Event],
    at: usize,
) -> Option<ChEntry> {
    let slot = |ev: &Event| ObjRef::from_u32(ev.a).slot;
    let me = rows.get(at).map(slot)?;
    let mv = (rows.get(..at)?.iter().rev())
        .find(|m| m.event_kind() == Some(K::ZoneMove) && slot(m) == me)?;
    Some(super::grant::entering_read(g, prog, ch, rows, mv)?.entry(prog))
}

/// Whether card `b` shares a creature type with card `a` (CR 205.3m, 702.73a).
fn shares(prog: &dyn Program, a: &ChEntry, b: &ChEntry) -> bool {
    // Engine point (CR 702.38a): any card of the hand may be revealed.
    if gx_state::mutant::on("amplify-offers-any-card") {
        return true;
    }
    let all = |e: &ChEntry| e.flags & ch_flag::ALL_CREATURE_TYPES != 0;
    let ids = chars::subtypes(prog, a);
    let kinds = |id: u16| id != 0 && prog.subtype_types(id) & (ty::CREATURE | ty::KINDRED) != 0;
    if all(a) && (all(b) || chars::subtypes(prog, b).iter().any(|&id| kinds(id))) {
        return true;
    }
    ids.iter()
        .any(|&id| kinds(id) && chars::has_subtype(prog, b, id))
}

/// Settles with no pick each pick list of the token that creation row `at` makes, just staged behind
/// it, that has nothing to offer (CR 702.82a, 702.38a) or no room for one row more.
#[cold]
#[inline(never)]
pub(super) fn pass<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    at: usize,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let mut i = at + 1;
    while let Some(mark) = rows.rows().get(i).copied() {
        i += 1;
        let link = chosen::link_of(&mark).filter(|&l| is_pick(l) && chosen::pending(&mark));
        let Some(link) = link.filter(|_| mark.a as u16 == ev.a as u16) else {
            continue;
        };
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let ch = d.view();
        let full = super::late::spare((pcx.prog, g.regions().patches), rows, at) == Some(0);
        let mine = entering(g, (pcx.prog, &ch), rows.rows(), i - 1);
        let entry = super::own::create_entry((pcx.prog, g.regions().patches), rows.rows(), &ev);
        let mut offer = Offer::new(link, super::own::create_ctl(&ev), mine, entry.as_ref());
        rows.rows().iter().for_each(|r| offer.staged(r));
        if full || !(0..g.regions().slots.len()).any(|s| offer.takes(g, (pcx.prog, &ch), s)) {
            settle(rows, i - 1, (0, 0));
            i -= usize::from(link == AMPLIFY_LINK);
        }
    }
    Ok(())
}

/// The most picks the list of the mark at row `row` takes: each is one row more, and a batch holds
/// `crate::replace::MAX_ROWS`.
pub(crate) fn most(prog: super::copying::Texts<'_>, rows: &Rows<'_>, row: usize) -> u8 {
    let left = super::late::spare(prog, rows, row).unwrap_or(0);
    left.min(usize::from(MAX_PICKS)) as u8
}

/// Writes the answer to the pick mark at row `at`: `n` picks, which earn `counters` counters in place of the
/// one the staging held. Devour keeps the number on its permanent (CR 702.82b), amplify nothing.
pub(crate) fn settle(rows: &mut Rows<'_>, at: usize, (n, counters): (u32, u32)) {
    let Some(mark) = rows.rows().get(at).copied() else {
        return;
    };
    set_counters(rows, (at, mark.a), counters);
    if chosen::link_of(&mark) == Some(AMPLIFY_LINK) {
        rows.remove(at);
    } else if let Some(r) = rows.ev.get_mut(at) {
        let n = n.min(u32::from(crate::chosen::MARK_PENDING) - 1);
        *r = mark.with_b(u32::from(DEVOUR_LINK) | n << 16);
    }
}

/// The +1/+1 counter row of the entering permanent `me` after its mark row `mark_at`.
pub(crate) fn plus_row(rows: &Rows<'_>, (mark_at, me): (usize, u32)) -> Option<usize> {
    let plus = u32::from(gx_view::sba_cand::counter::PLUS_ONE);
    (mark_at + 1..rows.n).find(|&i| {
        rows.rows().get(i).is_some_and(|c| {
            c.event_kind() == Some(K::AddCounters) && c.a == me && c.c() & 0xff == plus
        })
    })
}

/// Sets the entering permanent's +1/+1 counter row after mark row `mark_at` (the one the staging held,
/// merged with its other +1/+1 counters) to `earned` in place of that one counter; a row left
/// with none is dropped.
pub(crate) fn set_counters(rows: &mut Rows<'_>, (mark_at, me): (usize, u32), earned: u32) {
    let plus = u32::from(gx_view::sba_cand::counter::PLUS_ONE);
    let found = plus_row(rows, (mark_at, me));
    let Some((i, c)) = found.and_then(|i| Some((i, rows.rows().get(i).copied()?))) else {
        return;
    };
    let amount = (c.c() >> 8).saturating_sub(1).saturating_add(earned);
    if amount == 0 {
        rows.remove(i);
    } else if let Some(r) = rows.ev.get_mut(i) {
        *r = c.with_c(plus | amount.min(0xFFFF) << 8);
    }
}
