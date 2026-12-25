//! `gx-core::control::choose::library::zones`: a search of several zones of one player in one
//! pick list (CR 701.23a): the library, the graveyard and the hand its header names
//! (`exec::library::zones_head`).
//!
//! The searcher looks at every card of a hidden zone they search ([`look`]) and at nothing else: a
//! library that is not searched stays unseen (CR 400.2, 401.2). The candidates of all the zones are
//! marked once, in the frame's own candidate set, so a seat view drops the hidden ones as for any
//! search. A match in a hidden zone may be left there (CR 701.23b); one in a graveyard is public,
//! so `PUBLIC` makes it count towards the fewest cards found and `EVERY` picks each of them before
//! the searcher chooses.
//!
//! Cost: that of a search of one library, for the slots of three zones.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::{MAX, MIN, PICKED, SET, byte, clamp_bounds, set_bytes};
use super::{Zones, look_at_zone, mark};
use crate::control::{Ctx, GameStore, StepError};
use crate::exec::zones_head as head;

/// Where a search looks, and who does.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    /// The zone numbers, the first one repeated for a zone that is not searched.
    pub(crate) zones: Zones,
    /// The player who searches and chooses.
    pub(crate) searcher: u8,
    /// The player whose zones they are.
    owner: u8,
    /// The header's bits.
    head: u32,
}

impl Area {
    /// The area a header word names for the seat operand `seat` and the ability's controller
    /// `ctl`; `None` when it names no zone (a search of the seat's own library).
    pub(crate) fn of(w: u32, seat: u8, ctl: u8) -> Option<Self> {
        if w & head::ZONES == 0 {
            return None;
        }
        let s = usize::from(seat);
        let all = [
            (head::LIBRARY, zone::library(s)),
            (head::GRAVEYARD, zone::graveyard(s)),
            (head::HAND, zone::hand(s)),
        ];
        let first = all.iter().find(|(b, _)| w & b != 0)?.1;
        Some(Self {
            zones: all.map(|(b, z)| if w & b != 0 { z } else { first }),
            searcher: if w & head::OTHER != 0 { ctl } else { seat },
            owner: seat,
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
) -> Result<(), StepError> {
    mark(cx, at, a.zones, (f, fcx), None, None)?;
    look(cx, a)?;
    let base = usize::from(at);
    if a.head & head::PUBLIC != 0 {
        let n = public(cx, base, a.owner, false)?;
        let max = byte(cx.g, base + MAX);
        cx.set(base + MIN, 1, u64::from(n.min(max)))?;
    }
    clamp_bounds(cx, at)?;
    if a.head & head::EVERY != 0 {
        let n = public(cx, base, a.owner, true)?;
        cx.set(base + PICKED, 1, u64::from(n))?;
    }
    Ok(())
}

/// The searcher looks at each hidden zone of `a` that is searched (CR 701.23a): one's own hand is
/// known already, so its rows are none.
pub(crate) fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Area,
) -> Result<(), StepError> {
    let s = usize::from(a.owner);
    if a.head & head::LIBRARY != 0 || gx_state::mutant::on("search-looks-though-declined") {
        look_at_zone(cx, a.searcher, zone::library(s))?;
    }
    if a.head & head::HAND != 0 {
        look_at_zone(cx, a.searcher, zone::hand(s))?;
    }
    Ok(())
}

/// How many candidates of the frame at `base` are in `owner`'s graveyard (at most 255); with
/// `pick` each becomes a pick.
fn public<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    base: usize,
    owner: u8,
    pick: bool,
) -> Result<u8, StepError> {
    let yard = zone::graveyard(usize::from(owner));
    let s = cx.g.regions().slots.len();
    let mut n = 0u8;
    for i in 0..s {
        let here = cx.g.regions().slots.get(i).is_some_and(|sl| sl.zone == yard);
        let bit = 1u8 << (i % 8);
        if !here || byte(cx.g, base + SET + set_bytes(s) + i / 8) & bit == 0 {
            continue;
        }
        n = n.saturating_add(1);
        if pick {
            let b = byte(cx.g, base + SET + i / 8);
            cx.set(base + SET + i / 8, 1, u64::from(b | bit))?;
        }
    }
    Ok(n)
}
