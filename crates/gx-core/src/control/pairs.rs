//! `gx-core::control::pairs`: a pair of creatures ends (CR 702.95e, 702.26f).
//!
//! A creature becomes unpaired as another player gains control of it or of the other one, as either
//! stops being a creature or leaves the battlefield; and as either phases out, for a "for as long as"
//! no longer sees it then (CR 702.26f). The pair's one link row is freed for good, so that nothing
//! that comes back (a creature stolen for a turn, a land animated again) is paired again.
//!
//! - A change of control is an event, and `control::follow` writes every one of them: [`taken`] frees
//!   the rows of what changed hands, two creatures taken together included.
//! - The rest is looked at where the state-based actions are checked ([`ended`]). Limit: a
//!   creature that stops being one and is one again between two checks, inside one resolution, is
//!   still paired, against CR 702.95e; no card is known that does it.
//!
//! Cost: one flag test for a program that never asks for a pair; else one compare at each check
//! ([`gx_view::derive::links_seen`]), a pass over the live link rows when it does not match, and the
//! characteristics of the two creatures of each pair.
//!
//! Design: [09-sba.md](../../../../docs/hld/09-sba.md).

use super::{Ctx, GameStore, StepError};
use crate::facts::pair_cells;
use crate::marks::{link, used_rows};
use gx_state::event::emit::link_tag;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_view::chars::{self, pairs};
use gx_view::derive::{ViewId, links_seen};

/// Whether the program asks for pairs or links exiled cards: without it no such row is ever written.
#[inline]
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> bool {
    cx.env.derive.prog.rare() & gx_prog::rare::LINKED != 0
}

/// The first pair row from row `from` on that passes `ends`.
fn next<G: GameStore>(
    g: &mut G,
    from: usize,
    ends: impl Fn(&LinkedAbilityRecord) -> bool,
) -> Option<usize> {
    let r = g.regions();
    used_rows(r.links_free, r.links.len())
        .filter(|&i| i >= from)
        .find(|&i| (r.links.get(i)).is_some_and(|l| l.link == link::PAIRED && ends(l)))
}

fn free<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::LinkClear, b).with_c(row as u32), &[])?;
    Ok(())
}

/// The permanents of the `ControlChange` rows `changes` have changed hands: none of them is paired any
/// more (CR 702.95e).
pub(super) fn taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    changes: &[Event],
) -> Result<(), StepError> {
    // Engine point (CR 702.95e): a pair lasts whoever controls the two creatures.
    if !asked(cx) || gx_state::mutant::on("pair-survives-control") {
        return Ok(());
    }
    let mut from = 0;
    while let Some(row) = next(cx.g, from, |l| {
        (changes.iter()).any(|e| e.a == l.owner || link_tag(e.a) == l.value)
    }) {
        free(cx, row)?;
        from = row + 1;
    }
    Ok(())
}

/// What is settled before the state-based actions are checked: who controls each permanent
/// ([`super::follow::sync`], whose answer it gives), then which pairs have [`ended`] and which links to
/// exiled cards ([`super::links::end`]).
#[inline]
pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    let stop = super::follow::sync(cx)?;
    if !stop && asked(cx) {
        if links_seen::fresh(&*cx.d) {
            debug_assert!(super::links::settled(cx.g) && next(cx.g, 0, |_| true).is_none());
        } else {
            settle_links(cx)?;
        }
    }
    Ok(stop)
}

/// Frees the rows that have ended, and stamps what is left ([`links_seen`]).
#[inline(never)]
fn settle_links<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    ended(cx)?;
    super::links::end(cx)?;
    let (mut pair, mut card) = (false, false);
    let r = cx.g.regions();
    for l in used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i)) {
        pair |= l.link == link::PAIRED;
        card |= super::links::is_ours(l.link);
    }
    if !pair {
        links_seen::set(cx.d, !card);
    }
    Ok(())
}

/// Frees the row of every pair whose creatures are not both on the battlefield, phased in and
/// creatures (CR 702.95e, 702.26f).
#[inline]
fn ended<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    // Engine point (CR 702.95e): the row of an ended pair stays.
    if next(cx.g, 0, |_| true).is_none() || gx_state::mutant::on("pair-comes-back") {
        return Ok(());
    }
    look(cx)
}

#[cold]
#[inline(never)]
fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let mut from = 0;
    while let Some(row) = next(cx.g, from, |_| true) {
        let lasts = {
            let v = gx_view::derive::Buffer::view(&*cx.d);
            let r = cx.g.regions();
            (r.links.get(row))
                .and_then(|l| pairs::both(pair_cells(&r), l))
                .is_some_and(|(a, b)| [a, b].iter().all(|&o| creature(&v, o)))
        };
        if !lasts {
            free(cx, row)?;
        }
        from = row + 1;
    }
    Ok(())
}

/// Whether the live permanent `obj` is a creature.
fn creature(v: &gx_view::derive::View<'_>, obj: u32) -> bool {
    let si = usize::from(ObjRef::from_u32(obj).slot);
    chars::get(v, si).is_some_and(|e| {
        chars::types(&e) & gx_prog::subtype_kinds::ty::CREATURE != 0
            || gx_state::mutant::on("pair-keeps-noncreature")
    })
}
