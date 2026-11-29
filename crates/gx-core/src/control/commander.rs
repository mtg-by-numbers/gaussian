//! `gx-core::control::commander`: the Commander paths of the frames (CR 903).
//!
//! Design: [13-multiplayer.md](../../../../docs/hld/13-multiplayer.md),
//! [09-sba.md](../../../../docs/hld/09-sba.md) ("704.6d is edge-triggered");
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [903](../../../../docs/rules/903-commander.md).
//!
//! - **Casting from the command zone** (CR 903.8): a player may cast a
//!   commander they own from the command zone ([`from_command`]); each cast
//!   from there adds 2 generic for each earlier one, an additional cost
//!   counted in the 601.2f total ([`tax`]). `CastCommitted` with cause
//!   command zone adds one to the count (gx-state's fold, D4).
//! - **The 903.9a return** (CR 704.6d): the `Sba` frame's gather clears the
//!   pending-return bits it offers with one `Undesignate` per seat
//!   ([`clear_offered`]); the choose stage asks each owner in APNAP order,
//!   one commander at a time ([`open_return`]), whether it goes to the
//!   command zone; a declined one's bit leaves the pass's set, so it stays.
//!   The decided commanders are a 2N-bit mask in the frame's two reserve
//!   bytes after the seat masks (09-sba-frame-map "pad"; handoff, doc
//!   conflicts).

use gx_state::event::emit::commander as cmdr;
use gx_state::event::{EmitStore, Event, EventKind as K, cast_zone, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::size::SBA_OBJECT_CHECKS;
use super::{Ctx, FrameRef, GameStore, StepError};
use crate::exec::zone_code;
use crate::legal::{Sink, arg_of, class, class_of, code};
use gx_view::sba_cand::obj;

// The cast-zone code `CastCommitted` carries is gx-core's zone code (03).
const _: () = assert!(zone_code::COMMAND == cast_zone::COMMAND);

/// The tax per earlier cast from the command zone (CR 903.8).
pub const TAX_PER_CAST: u8 = 2;

/// Whether `slot` is a commander `seat` owns in the command zone (CR 903.8:
/// castable from there). A token or a copy never carries the marker (13).
pub fn from_command<G: EmitStore>(g: &mut G, seat: u8, slot: u16) -> bool {
    let r = g.regions();
    r.slots.get(slot as usize).is_some_and(|s| {
        s.zone == zone::command(r.n)
            && s.owner() == seat
            && cmdr::index_of(s.cmdr).is_some()
            && s.status & (zone::status::TOKEN | zone::status::COPY) == 0
    })
}

/// The commander tax of the commander in `slot` (CR 903.8): 2 generic for
/// each time its owner cast it from the command zone; 0 for any other slot.
pub fn tax<G: EmitStore>(g: &mut G, slot: u16) -> u8 {
    let r = g.regions();
    let Some(s) = r.slots.get(slot as usize) else {
        return 0;
    };
    let Some(k) = cmdr::index_of(s.cmdr) else {
        return 0;
    };
    r.seats
        .get(s.owner() as usize)
        .map_or(0, |x| cmdr::casts(x, k).saturating_mul(TAX_PER_CAST))
}

/// The next slot after `last` that `seat` may try to cast from the command
/// zone (ascending; the command zone's segment, never every slot).
pub fn next_in_command<G: EmitStore>(g: &mut G, seat: u8, last: Option<u16>) -> Option<u16> {
    let r = g.regions();
    let n = r.n;
    zone::segment(r.order, r.zones, r.index, zone::command(n))
        .iter()
        .copied()
        .filter(|&s| last.is_none_or(|l| s > l))
        .filter(|&s| {
            r.slots
                .get(s as usize)
                .is_some_and(|x| x.owner() == seat && cmdr::index_of(x.cmdr).is_some())
        })
        .min()
}

/// The frame byte of the decided-commander mask: the two reserve bytes
/// after the seat masks (09-sba-frame-map).
fn decided_at(f: FrameRef, sb: usize) -> usize {
    f.at as usize
        + gx_state::store::d09_sba::SbaFrame::SIZE
        + SBA_OBJECT_CHECKS * sb
        + super::size::SBA_SEAT_MASKS
}

fn set_bit(set: &[u8], i: usize) -> bool {
    set.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)
}

/// The gather's 903.9a clear: for every commander in the pass's 704.6d set
/// (`set`, S bits), one `Undesignate` per owner clears the pending-return
/// bits it offers, so a declined return is never offered again (09).
pub fn clear_offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &[u8],
) -> Result<(), StepError> {
    let mut masks = [0u8; 8];
    {
        let r = cx.g.regions();
        for (si, s) in r.slots.iter().enumerate() {
            if !set_bit(set, si) {
                continue;
            }
            if let (Some(k), Some(m)) = (cmdr::index_of(s.cmdr), masks.get_mut(s.owner() as usize))
            {
                *m |= 1 << k;
            }
        }
    }
    for (seat, &m) in masks.iter().enumerate() {
        if m == 0 {
            continue;
        }
        let b = cx.batch()?;
        let ev = Event::new(K::Undesignate, b)
            .with_seat(seat as u8)
            .with_c(u32::from(designation::CMDR_RETURN) | u32::from(m) << 8);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// The open 903.9a offer of the `Sba` frame `f`: the first commander still
/// in its 704.6d set and not yet decided, owners in APNAP order from the
/// active seat, then by slot. Its (owner, slot).
pub fn open_return<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u8, u16)> {
    let live = cx.live_mask();
    let n = cx.seats();
    let (active, sb) = {
        let facts = cx.g.facts();
        (facts.active, facts.slots.len() / 8)
    };
    let decided = cx.read(decided_at(f, sb), 2) as u16;
    let base =
        f.at as usize + gx_state::store::d09_sba::SbaFrame::SIZE + obj::COMMANDER_RETURN * sb;
    let r = cx.g.regions();
    let set = r.frames.get(base..base + sb)?;
    for seat in super::priority::apnap(active, live, n) {
        for (si, s) in r.slots.iter().enumerate() {
            if !set_bit(set, si) || s.owner() != seat {
                continue;
            }
            let Some(k) = cmdr::index_of(s.cmdr) else {
                continue;
            };
            if decided & (1 << (2 * seat as usize + k)) == 0 {
                return Some((seat, si as u16));
            }
        }
    }
    None
}

/// The 903.9a offer's legal list: `CHOOSE | 0` (it stays) then `CHOOSE | 1`
/// (it goes to the command zone).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    if open_return(cx, f).is_some() && sink.push(code(class::CHOOSE, 0)) {
        sink.push(code(class::CHOOSE, 1));
    }
}

/// Answers the 903.9a offer: the commander is decided; `CHOOSE | 0` also
/// takes it out of the pass's set, so it stays where it is.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let go = match (class_of(action), arg_of(action)) {
        (class::CHOOSE, 0) => false,
        (class::CHOOSE, 1) => true,
        _ => return Err(StepError::OutOfRange),
    };
    let (owner, slot) = open_return(cx, f).ok_or(StepError::OutOfRange)?;
    let (k, sb) = {
        let r = cx.g.regions();
        let k = r
            .slots
            .get(slot as usize)
            .and_then(|s| cmdr::index_of(s.cmdr));
        (k.ok_or(StepError::OutOfRange)?, r.slots.len() / 8)
    };
    let at = decided_at(f, sb);
    let decided = cx.read(at, 2) | 1 << (2 * owner as usize + k);
    cx.set(at, 2, decided)?;
    if !go {
        let si = slot as usize;
        let base =
            f.at as usize + gx_state::store::d09_sba::SbaFrame::SIZE + obj::COMMANDER_RETURN * sb;
        let word = base + (si / 64) * 8;
        let w = cx.read(word, 8) & !(1u64 << (si % 64));
        cx.set(word, 8, w)?;
    }
    Ok(())
}

/// The starting life of format row `format` at `seats` seats (CR 103.4,
/// 903.7, 903.12f): the row's multiplayer number above two seats.
pub fn starting_life(format: u8, seats: usize) -> Option<u32> {
    gx_prog::format::format(format)
        .map(|f| u32::from(if seats > 2 { f.life_multi } else { f.life_two }))
}

/// Starts a Commander game (CR 903.6, 408.3): [`super::game::start`], then
/// each seat's commanders (one, or two with partner; 903.3, 702.124) are
/// created in the command zone and marked by `Designate` with
/// [`designation::COMMANDER`], which also records the card in the owner's
/// `cmd_card` (13, D20). `commanders` has one list per deck; a row without
/// commanders, or a seat with more than two, is refused before any write.
pub fn start<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &super::game::Setup<'_>,
    commanders: &[&[u16]],
) -> Result<(), StepError> {
    start_with(cx, setup, commanders, super::game::Options::DEFAULT)
}

/// [`start`] with game options (05 "Automatic payment"; F34: a Commander
/// game keeps them, as [`super::game::start_with`] does).
pub fn start_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &super::game::Setup<'_>,
    commanders: &[&[u16]],
    options: super::game::Options,
) -> Result<(), StepError> {
    let has_rule = gx_prog::format::format(setup.format).is_some_and(|f| f.commander.is_some());
    let want: usize = commanders.iter().map(|c| c.len()).sum();
    let free = {
        let r = cx.g.regions();
        (0..r.slots.len()).filter(|&i| zone::bit(r.free, i)).count()
    };
    let deck_cards: usize = setup.decks.iter().map(|d| d.len()).sum();
    if !has_rule
        || commanders.len() != setup.decks.len()
        || commanders.iter().any(|c| c.len() > 2)
        || deck_cards + want > free
    {
        return Err(StepError::BadSetup);
    }
    super::game::start_with(cx, setup, options)?;
    let n = cx.g.regions().n;
    for (seat, list) in commanders.iter().enumerate() {
        for (k, &card) in list.iter().enumerate() {
            let slot = {
                let r = cx.g.regions();
                (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
            }
            .ok_or(StepError::NoSlot)? as u32;
            let b = cx.batch()?;
            let ev = Event::zone_move(
                b,
                slot | u32::from(card) << 16,
                zone::pack_dest(zone::command(n), zone::Pos::Top),
                zone::Cause::Create,
            )
            .with_b(u32::from(card) | (seat as u32) << 24);
            let o = cx.emit_with(&ev, &[])?;
            let mark = Event::new(K::Designate, b)
                .with_a(o.to_u32())
                .with_c(u32::from(designation::COMMANDER) | (k as u32 + 1) << 8);
            cx.emit_with(&mark, &[])?;
        }
    }
    Ok(())
}
