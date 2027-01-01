//! `gx-core::control::rad`: the rad counters' inherent triggered ability
//! (CR 122.1i).
//!
//! At the beginning of a seat's precombat main phase a seat with rad counters
//! has an inherent triggered ability (CR 729.1, [`crate::trigger::inherent::rad_precombat_main`],
//! pended by the step's turn-based actions): "mill that many cards. For each
//! nonland card milled this way, you lose 1 life and remove a rad counter from
//! yourself." The ability is sourceless and its controller is that seat. Its
//! condition ("if that player has one or more rad counters") is tested again
//! as it resolves (CR 603.4) and the number of cards is read then (CR 608.2h):
//! [`rows`] reads the seat's rad counters from the store at resolution and
//! stages nothing when it holds none. The amount the trigger pended with
//! (`counters_1` of its stack object) is no longer read.
//!
//! Its rows are the store's, not a stub table's ([`rows`]): one `ZoneMove` per
//! card milled (CR 701.17a; as many as the library holds, 701.17b), then one
//! `LoseLife` and one `RemoveCounters` of that many rad counters when any
//! nonland card was among them. The rows go to `Env::staged`, the batch area
//! `MILL` and the step's turn-based actions use, so a batch that waits on a
//! replacement choice loses nothing (the `Replace` frame holds it whole).
//!
//! Cost: one library walk of the milled cards, one face read per card.

use super::step;
use gx_prog::subtype_kinds::ty::LAND;
use gx_state::event::counter;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::FullLog;
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Buffer;

use super::{Ctx, GameStore, StepError};
use crate::replace::{ReplError, Rows, milled};
use crate::trigger::inherent::RAD_MILL;

/// The seat that controls ability object `o`, when `o` is the rad ability's stack object (`stack_source`
/// is `SOURCELESS` for an inherent trigger, so `stack_ability` alone names it).
fn about<G: GameStore + ?Sized>(g: &mut G, o: ObjRef) -> Option<u8> {
    let r = g.regions();
    let si = store::resolve(r.slots, o)?;
    let s = r.slots.get(usize::from(si))?;
    (s.stack_ability == RAD_MILL).then(|| s.controller())
}

/// Whether ability object `o` on the stack is the rad trigger's.
pub fn is_rad<G: GameStore + ?Sized>(g: &mut G, o: ObjRef) -> bool {
    about(g, o).is_some()
}

/// Stages the rad ability `o`'s rows in the env's batch area and returns how
/// many: the mill, then the nonland payoff (CR 122.1i). Nothing for a seat
/// that left the game (CR 800.4a: it mills nothing and loses no life).
pub fn rows<J: gx_state::journal::Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<usize, StepError> {
    let Some(seat) = about(cx.g, o) else {
        return Ok(0);
    };
    // CR 603.4, 608.2h: the seat's rad counters as the ability resolves.
    let n =
        cx.g.regions()
            .seats
            .get(usize::from(seat))
            .map_or(0, |s| s.rad);
    if n == 0 || crate::exec::each::left(cx.g, seat) {
        return Ok(0);
    }
    let graveyard = zone::graveyard(usize::from(seat));
    // The top cards now, then the mill's rows: the library list is read with
    // the store borrowed, so the cards are collected first (never allocated:
    // one pass, staged as it goes).
    let mut k = 0usize;
    let mut nonlands = 0u16;
    let mut i = 0u32;
    while i < u32::from(n) {
        let (obj, land) = {
            let r = cx.g.regions();
            let lib = (zone::library(usize::from(seat)), r.n);
            let mut lib = zone::cards(r.order, r.zones, r.index, r.slots, lib);
            let Some(si) = lib.nth(i as usize) else {
                break;
            };
            let Some(slot) = r.slots.get(usize::from(si)) else {
                break;
            };
            let land = is_land(cx.env.derive.prog, slot);
            let obj = ObjRef {
                slot: si,
                incarnation: slot.incarnation,
            };
            (obj, land)
        };
        let ev = Event::zone_move(0, obj.to_u32(), pack_dest(graveyard, Pos::Top), Cause::Mill);
        step::stage(cx, k, ev)?;
        k += 1;
        if !land {
            nonlands = nonlands.saturating_add(1);
        }
        i += 1;
    }
    if nonlands != 0 {
        let gains = cx.env.derive.prog.has_player_rules() && {
            cx.pull(gx_view::derive::ViewId::Chars)?;
            gains(cx.env.derive.prog, cx.g, &cx.d.view(), seat)
        };
        for ev in payoff((0, gains), seat, (nonlands, nonlands)) {
            step::stage(cx, k, ev)?;
            k += 1;
        }
    }
    Ok(k)
}

fn is_land(
    prog: &dyn gx_view::ce::part::Program,
    slot: &store::d01_store_identity_zones::Slot,
) -> bool {
    let face = gx_view::chars::printed_face(prog, slot.card, slot.face);
    prog.face(slot.card, face).types & LAND != 0
        && !gx_state::mutant::on("rad-pays-for-every-milled-card")
}

/// Whether `seat` gains the life that the ability would take (`kind::RADIATION_GAINS`).
#[cold]
#[inline(never)]
fn gains<G: gx_state::event::EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn gx_view::ce::part::Program,
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    seat: u8,
) -> bool {
    let mut any = false;
    let kind = gx_prog::player_rule::kind::RADIATION_GAINS;
    super::player_rules::each_of(prog, g, v, (seat, kind), |_| any = true);
    // Engine point (CR 122.1i): wrong, the life is lost all the same.
    any && !gx_state::mutant::on("radiation-always-takes-life")
}

/// CR 122.1i: 1 life and one rad counter per nonland card milled that way, as one row that takes life, or
/// gives it when `gains`, and one counter-removal row.
fn payoff((batch, gains): (u16, bool), seat: u8, (life, rads): (u16, u16)) -> [Event; 2] {
    let what = if gains { K::GainLife } else { K::LoseLife };
    let lose = Event::new(what, batch).with_seat(seat);
    let take = Event::new(K::RemoveCounters, batch).with_seat(seat);
    [
        lose.with_b(u32::from(life)),
        take.with_c(u32::from(counter::RAD) | u32::from(rads) << 8),
    ]
}

/// The mill at row `at` has become one of another number of cards (CR 614.1a). If it is the rad ability's,
/// which is resolving then, the ability pays off for every nonland card of it (CR 122.1i).
#[cold]
#[inline(never)]
pub(crate) fn recount<G: gx_state::event::EmitStore + gx_view::derive::Source + ?Sized>(
    (g, prog, v): (
        &mut G,
        &dyn gx_view::ce::part::Program,
        &gx_view::derive::View<'_>,
    ),
    rows: &mut Rows<'_>,
    at: usize,
) -> Result<(), ReplError> {
    let r = g.regions();
    let top = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first();
    let Some(seat) = top
        .and_then(|&si| r.slots.get(usize::from(si)))
        .filter(|s| s.stack_ability == RAD_MILL)
        .map(|s| s.controller())
    else {
        return Ok(());
    };
    // Engine point (CR 122.1i, wrong): only the cards it asked for itself count.
    if gx_state::mutant::on("rad-counts-its-own-number") {
        return Ok(());
    }
    let mut nonlands = 0u16;
    for ev in rows.rows() {
        let card = store::resolve(r.slots, ObjRef::from_u32(ev.a))
            .filter(|_| milled::mills(ev))
            .and_then(|si| r.slots.get(usize::from(si)));
        nonlands += u16::from(card.is_some_and(|s| !is_land(prog, s)));
    }
    let rads = r.seats.get(usize::from(seat)).map_or(0, |s| s.rad);
    let batch = rows.rows().get(at).map_or(0, |ev| ev.batch);
    while (rows.rows().last()).is_some_and(|ev| ev.event_kind() != Some(K::ZoneMove)) {
        rows.remove(rows.rows().len() - 1);
    }
    if nonlands != 0 {
        let gains = prog.has_player_rules() && gains(prog, g, v, seat);
        for ev in payoff((batch, gains), seat, (nonlands, nonlands.min(rads))) {
            rows.push(ev)?;
        }
    }
    Ok(())
}
