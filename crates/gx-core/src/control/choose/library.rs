//! `gx-core::control::choose::library`: the library family's `Choose` kind
//! ([`super::kind::LIBRARY`]): the cards a search finds (CR 701.23).
//!
//! `SEARCH` (`exec::library`) suspends the `Resolve` frame and
//! `exec::choice::library_resolve` pushes a frame of this kind above it. The
//! frame holds two slot bitsets after its record: the picks (as every
//! `Choose` frame) and the **candidates**, which [`begin`] marks once, when
//! the choice is posed: the cards in the searcher's library that pass the
//! search's filter, each tested with `pf::test` on its `chars` entry. A pick
//! is one `CHOOSE | slot` among the candidates and `DONE` once `min` picks are
//! made, so a search for "up to N" cards may find none (CR 701.23b: a search
//! for a card with a stated quality may fail to find, even if it could).
//!
//! The picks are not rows: [`deliver_picks`] writes them, whole, into the
//! destination `Resolve` frame's set register `reg` (`resolve::put_set`), where
//! `FOR_EACH_IN` and `MOVE_SET` read them as "the chosen cards" (608.2c). A seat
//! that left before choosing delivers nothing and the register stays empty
//! (CR 800.4a).
//!
//! Cost: one `pf::test` per card of the library when a search is posed (a
//! resolution-time cost, not a per-priority one), and one `FrameSet` per
//! 64 slots that hold a candidate.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};

use super::{DEST, Pick, REG, SEAT, SET, byte, has, set_bytes};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};

/// The kind's picks are objects, not answers.
pub(super) const ANSWERS: bool = false;

/// Unused: the table's slot test has no frame. `choose::candidate` asks
/// [`member`] for this kind instead.
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// Whether slot `i` is a candidate of the frame at `at` for `seat`: marked
/// by [`begin`] and still in the seat's library (CR 701.23a).
pub(super) fn member<G: EmitStore>(g: &mut G, at: usize, seat: u8, i: usize) -> bool {
    let s = g.regions().slots.len();
    let marked = byte(g, at + SET + set_bytes(s) + i / 8) & (1 << (i % 8)) != 0;
    marked
        && g.regions()
            .slots
            .get(i)
            .is_some_and(|sl| sl.zone == zone::library(usize::from(seat)))
}

/// The row an object pick of `seat` becomes at a destination of kind
/// `dest`: none, a library pick is delivered whole ([`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// Hands `seat`'s answer to the destination: none, the picks are objects.
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// Marks the candidates of the frame at `at`: the cards of `seat`'s library
/// that pass `f` (tested for controller `ctl` and `source`, CR 701.23a).
pub(crate) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    f: &pf::Filter,
    fcx: &FilterCx,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let s = cx.g.regions().slots.len();
    let base = usize::from(at) + SET + set_bytes(s);
    let prog = cx.env.derive.prog;
    let lib = zone::library(usize::from(seat));
    let mut word = 0u64;
    for i in 0..s {
        let hit = {
            let v = cx.d.view();
            cx.g.regions().slots.get(i).is_some_and(|sl| {
                let o = ObjRef {
                    slot: i as u16,
                    incarnation: sl.incarnation,
                };
                sl.zone == lib
                    && chars::get(&v, i).is_some_and(|e| {
                        pf::test(f, &chars::candidate(prog, &e, o.to_u32(), f), fcx)
                    })
            })
        };
        word |= u64::from(hit) << (i % 64);
        if i % 64 == 63 || i + 1 == s {
            if word != 0 {
                cx.set(base + i / 64 * 8, 8, word)?;
            }
            word = 0;
        }
    }
    look_at_candidates(cx, at, seat)
}

/// The searcher looks at the cards it may find (CR 701.23a, 401.2): one
/// `LookAt` row per candidate, in one batch, so the seat view shows it its
/// own library's cards for the choice and no other seat sees them.
fn look_at_candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
) -> Result<(), StepError> {
    let s = cx.g.regions().slots.len();
    let mut batch = None;
    for i in 0..s {
        if !member(cx.g, usize::from(at), seat, i) {
            continue;
        }
        let Some(inc) = cx.g.regions().slots.get(i).map(|x| x.incarnation) else {
            continue;
        };
        let b = match batch {
            Some(b) => b,
            None => {
                let b = cx.batch()?;
                batch = Some(b);
                b
            }
        };
        let o = ObjRef {
            slot: i as u16,
            incarnation: inc,
        };
        cx.emit(
            &Event::new(EventKind::LookAt, b)
                .with_a(o.to_u32())
                .with_b(1 << seat),
        )?;
    }
    Ok(())
}

/// Marks the candidates of the frame at `at` for a scry or surveil: the
/// cards of `seat`'s library at the positions in `mask` (bit `p`: the `p`th
/// card from the top; CR 701.22a, 701.25a).
pub(crate) fn begin_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    mask: u8,
) -> Result<(), StepError> {
    let s = cx.g.regions().slots.len();
    let base = usize::from(at) + SET + set_bytes(s);
    for p in 0..8usize {
        if mask >> p & 1 == 0 {
            continue;
        }
        let slot = {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)))
                .get(p)
                .copied()
        };
        let Some(slot) = slot.map(usize::from).filter(|&i| i < s) else {
            continue;
        };
        let w = base + slot / 64 * 8;
        let v = cx.read(w, 8) | 1 << (slot % 64);
        cx.set(w, 8, v)?;
    }
    Ok(())
}

/// Delivers the frame's picks at once into set register `reg` of the
/// destination `Resolve` frame; a seat that left delivers nothing (CR
/// 800.4a). Any other destination is `Unbuilt`.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let dest = cx.read(at + DEST, 2) as u16;
    let (seat, reg) = (byte(cx.g, at + SEAT), byte(cx.g, at + REG));
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if kind != FrameKind::Resolve {
        return Err(StepError::Unbuilt(kind));
    }
    if !has(cx.live_mask(), seat) {
        return Ok(());
    }
    crate::control::resolve::put_set(cx, dest, reg, Some(at + SET))
}
