//! `gx-core::control::choose::library::zones`: a search of several zones of one player in one
//! pick list (CR 701.23a): the library, the graveyard and the hand its header names
//! (`exec::library::zones_head`).
//!
//! The searcher looks at every card of a hidden zone they search ([`look`]) and at nothing else: a
//! library that is not searched stays unseen (CR 400.2, 401.2). The candidates of all the zones are
//! marked once, in the frame's own candidate set, so a seat view drops the hidden ones as for any
//! search. A match in a hidden zone may be left there (CR 701.23b); one in a graveyard is public,
//! so `PUBLIC` makes it count towards the fewest cards found.
//!
//! Cost: that of a search of one library, for the slots of three zones.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::{MAX, MIN, SET, byte, clamp_bounds, set_bytes};
use super::{Zones, look_at_library, look_at_zone, mark};
use crate::control::{Ctx, GameStore, StepError};
use crate::exec::zones_head as head;

/// Where a search looks, and who does.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    /// The zone numbers, the first one repeated for a zone that is not searched.
    pub(crate) zones: Zones,
    /// The player who searches.
    seat: u8,
    /// The player whose zones they are.
    owner: u8,
    /// The header's bits.
    head: u32,
}

impl Area {
    /// The area of `owner`'s zones that a header word names for the searcher `seat`; `None` when it
    /// names no zone (a search of a library alone).
    pub(crate) fn of(w: u32, (seat, owner): (u8, u8)) -> Option<Self> {
        if w & head::ZONES == 0 {
            return None;
        }
        let s = usize::from(owner);
        let all = [
            (head::LIBRARY, zone::library(s)),
            (head::GRAVEYARD, zone::graveyard(s)),
            (head::HAND, zone::hand(s)),
        ];
        let first = all.iter().find(|(b, _)| w & b != 0)?.1;
        Some(Self {
            zones: all.map(|(b, z)| if w & b != 0 { z } else { first }),
            seat,
            owner,
            head: w,
        })
    }
}

/// Poses the choice of the frame at `at`: marks the cards of `a` that pass the filter, shows the
/// searcher the hidden zones, and sets how many must be found.
pub(crate) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    a: &Area,
    (f, fcx): (&pf::Filter, &FilterCx),
    search_top: Option<usize>,
) -> Result<(), StepError> {
    mark(cx, at, a.zones, (f, fcx), None, None, search_top)?;
    look(cx, a, search_top)?;
    let base = usize::from(at);
    if a.head & head::PUBLIC != 0 {
        let n = public(cx, base, a.owner);
        let max = byte(cx.g, base + MAX);
        cx.set(base + MIN, 1, u64::from(n.min(max)))?;
    }
    clamp_bounds(cx, at)
}

/// The searcher looks at the library if it is searched, and at another player's hand (CR 701.23a,
/// 400.2); their own hand and a graveyard they know already.
pub(crate) fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Area,
    search_top: Option<usize>,
) -> Result<(), StepError> {
    if a.head & head::HAND != 0 && a.owner != a.seat {
        look_at_zone(
            cx,
            a.seat,
            (a.owner, zone::hand(usize::from(a.owner))),
            usize::MAX,
        )?;
    }
    // Engine point `search-looks-though-declined`: a library not searched is looked at.
    if a.head & head::LIBRARY == 0 && !gx_state::mutant::on("search-looks-though-declined") {
        return Ok(());
    }
    look_at_library(cx, a.seat, a.owner, search_top)
}

/// How many candidates of the frame at `base` are in `seat`'s graveyard (at most 255).
fn public<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    base: usize,
    seat: u8,
) -> u8 {
    let yard = zone::graveyard(usize::from(seat));
    let cands = base + SET + set_bytes(cx.g.regions().slots.len());
    let n = (0..cx.g.regions().slots.len())
        .filter(|&i| {
            cx.g.regions()
                .slots
                .get(i)
                .is_some_and(|sl| sl.zone == yard)
                && byte(cx.g, cands + i / 8) & 1 << (i % 8) != 0
        })
        .count();
    n.min(255) as u8
}
