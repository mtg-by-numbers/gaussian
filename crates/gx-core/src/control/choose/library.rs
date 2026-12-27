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
//! A **pair** search (CR 701.23b) sets [`PAIR`] and `n` in the `filter` byte;
//! [`mark_filter`] keeps each filter's cards in a set register of the
//! destination frame, and [`member`] offers a card only while the picks and it
//! fit ([`fit`], Hall's condition; picks in any order, `DONE` always legal).
//! A shared land type search ([`SHARED`]) is a pair whose registers are the
//! five basic land types: the picks fit while one register holds them all
//! ([`share`]). A search for cards with different names ([`NAMES`]) offers a card only while no
//! pick has its name ([`new_name`]).
//!
//! Cost: one `pf::test` per card of the library when a search is posed (a
//! resolution-time cost, not a per-priority one), and one `FrameSet` per
//! 64 slots that hold a candidate.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::emit::set_tail;
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};

pub(crate) mod zones;

use super::{CKIND, DEST, FILTER, Pick, REG, SEAT, SET, byte, has, set_bytes};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};

/// `ckind` bit on a `LIBRARY` choice: a pair search, `n` in the `filter` byte.
/// It is [`super::UNLESS`]'s value, a bit only a `PAY` ask reads.
pub const PAIR: u8 = 0x10;

/// Set in the `filter` byte beside `n`: a shared land type search. Its set
/// registers hold the cards of each basic land type, and the picks must have
/// one in common (CR 205.3i, 305.6, 701.23b).
pub const SHARED: u8 = 0x80;

/// The `filter` byte of a search for cards with different names (CR 201.2c): it has one filter and
/// no set register of its own.
pub const NAMES: u8 = 0x40;

/// The most cards a pair choice holds: one per filter, at most five.
const PAIR_MAX: usize = 5;

/// The kind's picks are objects, not answers.
pub(super) const ANSWERS: bool = false;

/// Unused: the table's slot test has no frame. `choose::candidate` asks
/// [`member`] for this kind instead.
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// Whether slot `i` is a candidate of the frame at `at` for `seat`: marked
/// by [`begin`] and still in a zone of a player (CR 701.23a): the seat's own library for a search;
/// a look's set may be another seat's revealed cards, which that seat separates (CR 700.3c), and a
/// search of several zones marks graveyards and hands too ([`zones`]).
#[inline]
pub(super) fn member<G: EmitStore>(g: &mut G, at: usize, seat: u8, i: usize) -> bool {
    let _ = seat;
    let s = g.regions().slots.len();
    let marked = byte(g, at + SET + set_bytes(s) + i / 8) & (1 << (i % 8)) != 0;
    let n = g.regions().n;
    let here = marked
        && g.regions()
            .slots
            .get(i)
            .is_some_and(|sl| sl.zone < zone::battlefield(n));
    here && (byte(g, at + CKIND) & PAIR == 0 || fits(g, at, s, i))
}

/// The pair's filters card `slot` passes, one bit each ([`mark_filter`]'s registers).
fn passes<G: EmitStore>(g: &mut G, dest: usize, n: usize, s: usize, slot: usize) -> u8 {
    let sets = dest + FrameResolve::SIZE + set_tail::SETS;
    (0..n).fold(0, |m, f| {
        m | (byte(g, sets + (1 + f) * (s / 8) + slot / 8) >> (slot % 8) & 1) << f
    })
}

/// Whether the picks of the pair frame at `at`, and slot `i`, fit (CR 701.23b).
#[cold]
#[inline(never)]
fn fits<G: EmitStore>(g: &mut G, at: usize, s: usize, i: usize) -> bool {
    let head = byte(g, at + FILTER);
    if head & NAMES != 0 {
        return new_name(g, at, s, i);
    }
    let n = usize::from(head & 7);
    let dest = usize::from(byte(g, at + DEST)) | usize::from(byte(g, at + DEST + 1)) << 8;
    let mut slots = [i; PAIR_MAX + 1];
    let mut k = 0;
    // A card already picked is one of the picks, not a second card beside them.
    for j in (0..s).filter(|&j| j != i && byte(g, at + SET + j / 8) >> (j % 8) & 1 != 0) {
        let Some(c) = slots.get_mut(k) else {
            return false;
        };
        (*c, k) = (j, k + 1);
    }
    let Some(last) = slots.get_mut(k) else {
        return false;
    };
    (*last, k) = (i, k + 1);
    let mut cards = [0u8; PAIR_MAX + 1];
    for (c, &j) in cards.iter_mut().zip(&slots).take(k) {
        *c = passes(g, dest, n, s, j);
    }
    if head & SHARED != 0 {
        return share(cards.get(..k).unwrap_or(&[]));
    }
    // Engine point `search-pair-takes-two-of-one-kind`: any candidate fits, so
    // two cards may stand for one filter (the wrong engine for CR 701.23b).
    gx_state::mutant::on("search-pair-takes-two-of-one-kind") || cards.get(..k).is_some_and(fit)
}

/// Whether no other pick of the frame at `at` is a card of slot `i`'s name (CR 201.2c). One card id
/// is one name: a card in a library has its printed name, and no two cards print the same one.
fn new_name<G: EmitStore>(g: &mut G, at: usize, s: usize, i: usize) -> bool {
    // Engine point `search-names-may-repeat`: any two cards fit.
    if gx_state::mutant::on("search-names-may-repeat") {
        return true;
    }
    let card = |g: &mut G, j: usize| g.regions().slots.get(j).map(|sl| sl.card);
    let own = card(g, i);
    (0..s / 8).all(|b| {
        let picked = byte(g, at + SET + b);
        picked == 0
            || (0..8).all(|k| {
                let j = b * 8 + k;
                picked >> k & 1 == 0 || j == i || card(g, j) != own
            })
    })
}

/// Whether the cards (a bit each for the basic land types it has, CR 305.6)
/// have a land type in common; one card alone always fits, one with no land
/// type included, which is found alone and never with another (CR 701.23b).
fn share(cards: &[u8]) -> bool {
    // Engine point `search-shared-type-ignored`: any two cards fit.
    if gx_state::mutant::on("search-shared-type-ignored") {
        return true;
    }
    // Engine point `search-typeless-land-pairs`: cards with no type fit.
    let none = gx_state::mutant::on("search-typeless-land-pairs") && cards.iter().all(|&c| c == 0);
    cards.len() < 2 || none || cards.iter().fold(0xFF, |m, &c| m & c) != 0
}

/// Whether each card (the filters it passes, one bit each) can have a filter
/// of its own: Hall's condition, every group passes as many filters as it has cards.
fn fit(cards: &[u8]) -> bool {
    (1u32..1 << cards.len()).all(|group| {
        let (size, union) = cards
            .iter()
            .enumerate()
            .filter(|&(j, _)| group >> j & 1 != 0)
            .fold((0, 0u8), |(z, u), (_, &c)| (z + 1, u | c));
        union.count_ones() >= size
    })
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

/// Marks the candidates of the frame at `at`: the cards of `owner`'s library
/// that pass `f` (tested for controller `ctl` and `source`, CR 701.23a), and
/// the searcher `seat` looks at the whole library. For a look's choice, `within` is
/// the frame byte offset of the set register of the looked-at cards: only
/// they are candidates, and nothing more is looked at (CR 701.20e: the
/// routine's `LOOK_AT` ops showed them).
pub(crate) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (seat, owner): (u8, u8),
    (f, fcx): (&pf::Filter, &FilterCx),
    within: Option<usize>,
) -> Result<(), StepError> {
    mark(cx, at, own(owner), (f, fcx), within, None)?;
    if within.is_some() {
        return Ok(());
    }
    look_at_library(cx, seat, owner)
}

/// Starts a pair choice: the frame at `at` keeps `n`, its filter count.
pub(crate) fn pair_head<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u8,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + FILTER, 1, u64::from(n))
}

/// Marks filter `j` of the pair choice at `at`: its passing cards go to set
/// register `1 + j` of the destination `Resolve` frame and join the candidates.
pub(crate) fn mark_filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    zones: Zones,
    j: usize,
    (f, fcx): (&pf::Filter, &FilterCx),
) -> Result<(), StepError> {
    let dest = usize::from(cx.read(usize::from(at) + DEST, 2) as u16);
    let tail = dest + FrameResolve::SIZE;
    if cx.read(tail + set_tail::K, 1) as usize <= 1 + j {
        return Err(StepError::BadFrame(dest as u16));
    }
    let reg = tail + set_tail::SETS + (1 + j) * (cx.g.regions().slots.len() / 8);
    mark(cx, at, zones, (f, fcx), None, Some(reg))
}

/// The zone numbers a search looks through (the library's repeated for one that is not searched).
pub(crate) type Zones = [u8; 3];

/// The one zone of a search of `seat`'s own library.
pub(crate) const fn own(seat: u8) -> Zones {
    [zone::library(seat as usize); 3]
}

/// Writes the slots of `zones` that pass `f` as bits into the
/// candidate set (OR-ed in) and, with `reg` (a frame offset), that register.
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    zones: Zones,
    (f, fcx): (&pf::Filter, &FilterCx),
    within: Option<usize>,
    reg: Option<usize>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    // CR 608.2h: the values the routine computed before the search.
    let mut filled = *fcx;
    let dest = cx.read(usize::from(at) + DEST, 2) as u16;
    crate::filter_cx::regs::fill_frame(cx, &mut filled, f, dest);
    let fcx = &filled;
    let s = cx.g.regions().slots.len();
    let base = usize::from(at) + SET + set_bytes(s);
    let prog = cx.env.derive.prog;
    let seats = cx.g.regions().n;
    let mut word = 0u64;
    for i in 0..s {
        // Most slots hold another seat's card or one that is in no library. A look's set is
        // the cards it names wherever their library is: an opponent may separate the cards
        // of yours that were revealed (CR 700.3, 700.3c).
        let here = cx.g.regions().slots.get(i).is_some_and(|sl| {
            zones.contains(&sl.zone)
                || (within.is_some() && sl.zone < zone::battlefield(seats) && sl.zone % 3 == 0)
        });
        let looked = here && within.is_none_or(|w| byte(cx.g, w + i / 8) & (1 << (i % 8)) != 0);
        // CR 508.1b: a card in a library is not attacking, and the atom is
        // read from the combat table once per slot anyway.
        let defender = if looked && f.reads_defender() {
            let v = cx.d.view();
            crate::control::combat::defender_code(&cx.g.regions(), &v, i, fcx.controller, f)
        } else {
            0
        };
        let hit = looked && {
            let v = cx.d.view();
            let r = cx.g.regions();
            r.slots.get(i).is_some_and(|sl| {
                let o = ObjRef {
                    slot: i as u16,
                    incarnation: sl.incarnation,
                };
                chars::get(&v, i).is_some_and(|e| {
                    let mut c = chars::candidate(prog, &e, o.to_u32(), f, Some(sl));
                    c.defender = defender;
                    crate::facts::fill_turn_history(&mut c, f, &r, i);
                    // CR 122.1: the count of counters on the card.
                    chars::fill_counters(&mut c, f, r.counter_spill, Some(sl));
                    chars::fill_worn(
                        &mut c,
                        f,
                        (&v, prog),
                        (r.slots, r.counter_spill),
                        (i, fcx.controller),
                    );
                    // CR 702.29b: a card in a library "has cycling".
                    chars::fill_printed(&mut c, f, prog, Some(sl));
                    chars::fill_family(&mut c, f, v.chars_spill, prog, &e); // CR 702.51a
                    pf::test(f, &c, fcx)
                })
            })
        };
        word |= u64::from(hit) << (i % 64);
        if i % 64 == 63 || i + 1 == s {
            let w = i / 64 * 8;
            if let Some(r) = reg {
                if cx.read(r + w, 8) != word {
                    cx.set(r + w, 8, word)?;
                }
                let cands = cx.read(base + w, 8);
                if cands | word != cands {
                    cx.set(base + w, 8, cands | word)?;
                }
            } else if word != 0 {
                cx.set(base + w, 8, word)?;
            }
            word = 0;
        }
    }
    Ok(())
}

/// Copies up to `out.len()` object refs `seat` does not know from `owner`'s library starting
/// at `offset`, returning `(written, next_offset, has_more)`.
fn library_unknown_chunk<G: EmitStore>(
    g: &mut G,
    (seat, owner): (u8, u8),
    offset: usize,
    out: &mut [u32],
) -> (usize, usize, bool) {
    let r = g.regions();
    let seg = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(owner)));
    let slice = seg.get(offset..).unwrap_or(&[]);
    let take = slice.len().min(out.len());
    let bit = 1u32 << seat;
    let mut len = 0usize;
    for &si in slice.iter().take(take) {
        let Some(sl) = r
            .slots
            .get(usize::from(si))
            .filter(|sl| u32::from(sl.known) & bit == 0)
        else {
            continue;
        };
        let o = ObjRef {
            slot: si,
            incarnation: sl.incarnation,
        };
        if let Some(dst) = out.get_mut(len) {
            *dst = o.to_u32();
            len += 1;
        }
    }
    let next = offset + take;
    (len, next, next < seg.len())
}

/// The searcher `seat` looks at every card in `owner`'s library (CR 701.23a, 401.2): one
/// `LookAt` row per card in zone order that `seat` does not already know, in
/// one batch, so the seat view shows it the whole library for the choice and
/// no other seat sees it.
pub(crate) fn look_at_library<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    owner: u8,
) -> Result<(), StepError> {
    // Engine point `search-shows-library-to-all`: every seat looks (the wrong engine for CR 701.23a).
    let bit = if gx_state::mutant::on("search-shows-library-to-all") {
        (1u32 << cx.seats()) - 1
    // Engine point `search-owner-looks`: a searched player sees their own library too.
    } else if gx_state::mutant::on("search-owner-looks") {
        1u32 << seat | 1u32 << owner
    } else {
        1u32 << seat
    };
    let mut batch = None;
    let mut offset = 0usize;
    let mut objs = [0u32; 128];
    loop {
        let (len, next, more) = library_unknown_chunk(cx.g, (seat, owner), offset, &mut objs);
        offset = next;
        if len > 0 {
            let b = match batch {
                Some(b) => b,
                None => {
                    let b = cx.batch()?;
                    batch = Some(b);
                    b
                }
            };
            for &obj in objs.get(..len).unwrap_or(&[]) {
                cx.emit(&Event::new(EventKind::LookAt, b).with_a(obj).with_b(bit))?;
            }
        }
        if !more {
            break;
        }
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

/// Marks the cards at `slots` as the candidates of the frame at `at`: the
/// cards a mulligan bottomed, still to be ordered (CR 103.5).
pub(crate) fn begin_slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    slots: &[u16],
) -> Result<(), StepError> {
    let s = cx.g.regions().slots.len();
    let base = usize::from(at) + SET + set_bytes(s);
    for slot in slots.iter().map(|&c| usize::from(c)).filter(|&i| i < s) {
        let w = base + slot / 64 * 8;
        let v = cx.read(w, 8) | 1 << (slot % 64);
        cx.set(w, 8, v)?;
    }
    Ok(())
}

/// Delivers the frame's picks at once into set register `reg` of the
/// destination `Resolve` frame, or as the next position of a mulligan's
/// bottom order to the `Game` frame (CR 103.5); a seat that left delivers
/// nothing (CR 800.4a). Any other destination is `Unbuilt`.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let dest = cx.read(at + DEST, 2) as u16;
    let (seat, reg) = (byte(cx.g, at + SEAT), byte(cx.g, at + REG));
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if !matches!(kind, FrameKind::Resolve | FrameKind::Game) {
        return Err(StepError::Unbuilt(kind));
    }
    if !has(cx.live_mask(), seat) {
        return Ok(());
    }
    if kind == FrameKind::Game {
        return crate::control::game::ordered(cx, dest, seat, at);
    }
    if gx_state::mutant::on("search-reveals-found") {
        reveal_picks(cx, at)?;
    }
    crate::control::resolve::put_set(cx, dest, reg, Some(at + SET))
}

/// Engine point `search-reveals-found`: shows each found card to every seat
/// (the wrong engine for CR 701.23e).
fn reveal_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<(), StepError> {
    let all = (1u32 << cx.seats()) - 1;
    for i in 0..cx.g.regions().slots.len() {
        if byte(cx.g, at + SET + i / 8) & (1 << (i % 8)) == 0 {
            continue;
        }
        let Some(inc) = cx.g.regions().slots.get(i).map(|sl| sl.incarnation) else {
            continue;
        };
        let o = ObjRef {
            slot: i as u16,
            incarnation: inc,
        };
        cx.emit(
            &Event::new(EventKind::Reveal, 0)
                .with_a(o.to_u32())
                .with_b(all),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::fit;

    /// Filters 0 and 1: a card of both, then a card of one, still fit in
    /// either order (a greedy first match would refuse); two of one kind do not.
    #[test]
    fn a_card_of_both_kinds_leaves_room_for_a_card_of_one() {
        assert!(fit(&[0b11, 0b01]) && fit(&[0b11, 0b10]) && fit(&[0b01, 0b11]));
        assert!(!fit(&[0b01, 0b01]) && !fit(&[0b11, 0b01, 0b01]));
        assert!(!fit(&[0b11, 0b11, 0b11]) && fit(&[0b11, 0b110, 0b101]));
    }
}
