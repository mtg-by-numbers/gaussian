//! `gx-core::control::links`: the link of an exiled card to what exiled it ends (CR 607.2a, 400.7).
//!
//! A row of the link pool names the exiler, or the card, by a tag: its slot and four bits of its
//! incarnation. So it has to go before sixteen zone changes give the tag to a later object. It lives as
//! long as the card is in exile and something can ask for it: the exiler, while it is that object; once
//! it has left, an ability of it on the stack, a trigger of it that waits to be put there (CR 603.3,
//! 603.10a), a delayed trigger it made (CR 603.7d), or a permission to play the cards exiled with it
//! (CR 608.2h). A copy of an ability and one that changed controllers have the same source.
//!
//! The row that says which card a gained ability is of (`marks::link::LINK_ORIGIN`, CR 607.5) goes with the
//! link it stands beside.
//!
//! That of a token to what created it ([`link::CREATED_WITH`], CR 607.2c) ends likewise, the battlefield in place
//! of exile. So does that of an object its source chose and keeps ([`link::CHOSEN_OBJECT`], CR 607.2d).
//!
//! It is looked at where the state-based actions are checked ([`end`]): never as something resolves, so
//! a text that reads its own exile finds it. Limits: an ability that waits while its source changes zones
//! sixteen times shares the tag with the object its source has become by then; and so do two objects with
//! sixteen zone changes between them and no check, that is inside one resolution.
//!
//! Cost: behind the flag test of a program that writes such rows (`rare::LINKED`) one compare at each
//! check ([`gx_view::derive::links_seen`]), and one pass over the live link rows when something moved
//! that can end a link; what waits is read only for a row whose exiler has left.
//!
//! Design: [09-sba.md](../../../../docs/hld/09-sba.md).

use super::{Ctx, GameStore, StepError};
use crate::act::lki_is_free;
use crate::exec::{is_over, origin_is_over};
use crate::marks::{link, used_rows};
use crate::trigger::link::tag;
use gx_state::event::emit::{Regions, lki_row_spell};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::ce::linked::is_tie;

/// Whether something that waits has an object of tag `by` as its source.
#[cold]
#[inline(never)]
fn named<B: ?Sized>(r: &Regions<'_, B>, by: u16) -> bool {
    // Engine point (CR 113.7a, 607.2a): wrong, a link ends as the exiler leaves.
    if gx_state::mutant::on("links-of-a-gone-exiler-are-freed") {
        return false;
    }
    let is = |raw: u32| raw != 0 && tag(raw) == by;
    let stack = zone::stack(r.n);
    (r.slots.iter()).any(|s| s.zone == stack && is(s.stack_source))
        || used_rows(r.pending_free, r.pending.len())
            .filter_map(|i| r.pending.get(i))
            .any(|p| is(p.source))
        || used_rows(r.delayed_free, r.delayed.len())
            .filter_map(|i| r.delayed.get(i))
            .any(|d| is(d.source))
        || used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .any(|l| l.link == link::PLAY_PERMIT && is(l.owner))
        // A live seat-ability record (CR 607.2a, 611.2a) that reads cards exiled with its source.
        || used_rows(r.ce_free, r.ce.len())
            .filter_map(|i| r.ce.get(i))
            .any(|c| {
                gx_state::event::emit::record_layer(c) == gx_view::ce::part::layer::PLAYER
                    && is(c.src)
            })
        // A spell that left the stack, as something that waits last knew it: a copy of it refers to the
        // cards that paid for it (CR 608.2h, 707.10).
        || !gx_state::mutant::on("paid-cards-of-a-gone-spell-are-freed")
            && (r.lki.iter().enumerate())
                .filter(|&(i, l)| is(l.old) && !lki_is_free(r.lki_free, i))
                .any(|(_, l)| lki_row_spell(l, r.lki_spill).is_some())
}

/// Whether the object `raw` still exists.
fn is_there<B: ?Sized>(r: &Regions<'_, B>, raw: u32) -> bool {
    let o = gx_state::store::ObjRef::from_u32(raw);
    gx_state::store::resolve(r.slots, o).is_some()
}

/// Whether a row `id` is one that [`end`] frees: a link to an exiled card, a token or a chosen object, or what says whose ability made it.
pub(super) fn is_ours(id: u16) -> bool {
    is_tie(id) || matches!(id, link::LINK_ORIGIN | link::MADE_UNLINKED)
}

/// The first row that nothing can read any more.
fn next<G: GameStore>(g: &mut G) -> Option<usize> {
    let r = g.regions();
    let cells = crate::facts::pair_cells(&r);
    used_rows(r.links_free, r.links.len()).find(|&i| {
        (r.links.get(i)).is_some_and(|l| {
            is_tie(l.link) && is_over(cells, l, |by| named(&r, by))
                || matches!(l.link, link::LINK_ORIGIN | link::MADE_UNLINKED)
                        && origin_is_over(cells, l)
                        // That of an object that left is for what triggered as it did: the turn sweep's.
                        && (l.link == link::LINK_ORIGIN || is_there(&r, l.owner))
        })
    })
}

/// Engine point (CR 400.7, 607.2a): wrong, the row stays for a later object of the same tag.
fn ended_stay() -> bool {
    gx_state::mutant::on("ended-links-stay")
}

/// Whether no link has ended whose row is still there: what a check that is skipped relies on.
pub(super) fn settled<G: GameStore>(g: &mut G) -> bool {
    next(g).is_none() || ended_stay()
}

/// Frees the row of every link that has ended.
#[inline]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    if ended_stay() {
        return Ok(());
    }
    // From the first row again: the row of a card's origin may stand before the link it goes with.
    while let Some(row) = next(cx.g) {
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::LinkClear, b).with_c(row as u32), &[])?;
    }
    Ok(())
}
