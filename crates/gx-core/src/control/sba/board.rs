//! `gx-core::control::sba::board`: the pass's batch rows (CR 704.3), moved out of `sba`.
//!
//! Design: [09-sba.md](../../../../../docs/hld/09-sba.md).

use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit::leave_cause};
use gx_state::facts::id;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone::{self, Cause, pack_dest};
use gx_view::sba_cand::{self, OBJ_BUILT, OBJ_CHECKS, SEAT_CHECKS, SeatCheck, counter, obj};

use super::prepared::Pools;
use super::rows::{DESTROYS, Rows, action_of, bits, destroys, from_elsewhere, stays, word_has};
use super::{FrameRef, MAX_WORDS, StepError, obj_set, protector};

/// The pass's batch (module doc, Propose), staged into `out`: the
/// bookkeeping rows first (the 903.9a `Undesignate` per owner of an offered
/// commander, read from the frame's decided mask `decided`, and
/// `SbaChecked`), then 704.5n, 704.5p and 704.5q's rows, then the moves, then
/// `SeatLeaves` for `losers`. Slots with no zone (a concession between the
/// choice and the batch), and slots in exile for a check that acts on the
/// battlefield (the departure exiled them), are skipped. Returns (rows, bookkeeping rows).
pub(super) fn stage_rows<G: EmitStore>(
    g: &mut G,
    (v, prog): (&gx_view::derive::View<'_>, &dyn gx_view::derive::Program),
    f: FrameRef,
    seats: &[u8; SEAT_CHECKS],
    (decided, losers, live): (u16, u8, u8),
    out: &mut [Event],
) -> Result<(usize, usize), StepError> {
    let r = g.regions();
    let patches = &*r.patches;
    let drew = seats
        .get(SeatCheck::DrewEmpty as usize)
        .copied()
        .unwrap_or(0);
    let kept = (0..r.n.min(8))
        .filter(|&s| decided >> (2 * s) & 3 != 0)
        .count()
        + usize::from(drew != 0);
    let mut rows = Rows { out, n: 0 };
    // 903.9a: the offered returns are cleared in the batch that answers
    // them (09 "Pass"), declined ones included, so none is offered again.
    for seat in 0..r.n.min(8) {
        let m = u32::from(decided >> (2 * seat) & 3);
        if m != 0 {
            rows.push(
                Event::new(K::Undesignate, 0)
                    .with_seat(seat as u8)
                    .with_c(u32::from(designation::CMDR_RETURN) | m << 8),
            )?;
        }
    }
    // 704.5b: every flag the check read is cleared, whether or not the
    // seat's `SeatLeaves` survives (09 "Data").
    if drew != 0 {
        rows.push(Event::new(K::SbaChecked, 0).with_a(u32::from(drew)))?;
    }
    let b = Board {
        v,
        slots: r.slots,
        patches,
        spill: r.counter_spill,
        n: r.n,
        hi: usize::from(r.header.slot_high),
        prog,
        pools: Pools::new(r.slots, r.links, r.links_free, r.facts, r.n),
        seat_facts: r.seat_facts,
    };
    let sb = b.slots.len() / 8;
    // CR 704.5h: the marks this check read are consumed in the same batch,
    // before the moves (a destroyed slot is stale after its move; a replaced
    // destroy keeps its creature with the mark clear either way).
    let seen = b.stage_seen(obj_set(r.frames, f, sb, obj::DEATHTOUCH_SEEN), &mut rows)?;
    let mut moved = [0u64; MAX_WORDS];
    let has_tail = protector::has_tail(f, b.slots.len());
    for leaving in [false, true] {
        // Checks not built yet have no candidates (`OBJ_BUILT`).
        for c in (0..OBJ_CHECKS).filter(|&c| {
            OBJ_BUILT & (1 << c) != 0 && protector::MASK & (1 << c) == 0 && c != obj::START_ENGINES
        }) {
            if stays(c) != leaving && (!leaving || !destroys(c)) {
                b.stage_check(c, obj_set(r.frames, f, sb, c), &mut moved, &mut rows)?;
            }
        }
        if has_tail {
            protector::stage(
                (r.slots, r.frames, r.n),
                (v, prog),
                (f, live, leaving),
                &mut moved,
                &mut rows,
            )?;
        }
    }
    for c in DESTROYS {
        b.stage_check(c, obj_set(r.frames, f, sb, c), &mut moved, &mut rows)?;
    }
    stage_start_engines(
        &r,
        b.hi,
        v,
        obj_set(r.frames, f, sb, obj::START_ENGINES),
        live,
        &mut rows,
    )?;
    let mut m = losers;
    while m != 0 {
        let seat = m.trailing_zeros();
        m &= m - 1;
        rows.push(
            Event::new(K::SeatLeaves, 0)
                .with_b(1u32 << seat)
                .with_cause(leave_cause::LOSE),
        )?;
    }
    Ok((rows.n, kept + seen))
}

/// The store regions [`stage_rows`] reads per candidate.
struct Board<'a> {
    v: &'a gx_view::derive::View<'a>,
    slots: &'a [Slot],
    patches: &'a [gx_state::store::d11_copy_faces::Patch],
    spill: &'a [CounterCell],
    n: usize,
    hi: usize,
    prog: &'a dyn gx_view::derive::Program,
    pools: Pools<'a>,
    seat_facts: &'a [gx_state::store::d01_store_identity_zones::SeatFacts],
}

impl Board<'_> {
    /// Stages check `c`'s rows, one per candidate slot of `set` by slot
    /// (module doc, Propose). A slot that ceased since the gather (its
    /// owner left while a choice was open: 13 "Leave"), that the departure
    /// exiled from the battlefield, or that an earlier check moves, is not
    /// acted on: its candidacy ended.
    fn stage_check(
        &self,
        c: usize,
        set: &[u8],
        moved: &mut [u64; MAX_WORDS],
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        let exile = zone::exile(self.n);
        for si in bits(set, self.hi) {
            let Some(s) = self.slots.get(si).filter(|s| {
                !word_has(moved, si)
                    && s.zone != zone::NONE
                    && !(s.zone == exile && !from_elsewhere(c))
            }) else {
                continue;
            };
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            // CR 723.3c, 707.10: the copy of a prepared permanent's prepare spell stays.
            if c == obj::COPY_GONE
                && s.zone == exile
                && super::prepared::holds(self.pools, ObjRef::from_u32(o))
            {
                continue;
            }
            if c == obj::COUNTERS {
                let k = sba_cand::counters_in(self.spill, s, counter::PLUS_ONE)
                    .min(sba_cand::counters_in(self.spill, s, counter::MINUS_ONE));
                for id in [counter::PLUS_ONE, counter::MINUS_ONE]
                    .into_iter()
                    .filter(|_| k > 0)
                {
                    rows.push(
                        Event::new(K::RemoveCounters, 0)
                            .with_a(o)
                            .with_c(id as u32 | k.min(0xFFFF) << 8),
                    )?;
                }
                self.limit_rows((s, si, o), k, rows)?;
            } else if c == obj::DUNGEON_DONE {
                // CR 309.6, 704.5t: its owner has completed a dungeon, no marker is left.
                completed(self.seat_facts, s.owner(), rows)?;
                rows.push(Event::zone_move(
                    0,
                    o,
                    pack_dest(zone::NONE, zone::Pos::Top),
                    Cause::Cease,
                ))?;
                if let Some(w) = moved.get_mut(si / 64) {
                    *w |= 1 << (si % 64);
                }
            } else if stays(c) {
                // 704.5n, 704.5p: it becomes unattached and stays put.
                rows.push(Event::new(K::Unattach, 0).with_a(o))?;
            } else if c == obj::AURA && super::bestow::stays(self.prog, s, o, rows)? {
                // 702.103f, 702.103g: a bestowed Aura ceases to be bestowed.
            } else if let Some((to, cause)) = action_of(c, s.owner() as usize, self.n) {
                rows.push(Event::zone_move(0, o, to, cause))?;
                if let Some(w) = moved.get_mut(si / 64) {
                    *w |= 1 << (si % 64);
                }
            }
        }
        Ok(())
    }
}

impl Board<'_> {
    /// CR 704.5r: the row that takes a permanent's counters down to the limit
    /// its card states (the `pairs` of 704.5q taken off in the same batch are
    /// not counted twice).
    fn limit_rows(
        &self,
        (s, si, o): (&Slot, usize, u32),
        pairs: u32,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        if !self.prog.has_counter_limits() {
            return Ok(());
        }
        let Some(e) = gx_view::chars::get(self.v, si) else {
            return Ok(());
        };
        let held = |id: u8| {
            let n = sba_cand::counters_in(self.spill, s, id);
            if id == counter::PLUS_ONE || id == counter::MINUS_ONE {
                n.saturating_sub(pairs)
            } else {
                n
            }
        };
        if let Some((id, n)) =
            counter::over_limit(self.prog, (self.v, self.patches), (s, si), &e, held)
        {
            rows.push(
                Event::new(K::RemoveCounters, 0)
                    .with_a(o)
                    .with_c(u32::from(id) | n.min(0xFFFF) << 8),
            )?;
        }
        Ok(())
    }

    /// One `DeathtouchSeen` per candidate of [`obj::DEATHTOUCH_SEEN`], by
    /// slot (CR 704.5h, 702.2b), staged before the moves: a destroyed slot
    /// would be stale after its move, and a replaced destroy keeps the
    /// creature with the mark already clear. The rows always land, so they
    /// are bookkeeping (a pass that only consumed marks performed nothing,
    /// 704.3); the count is returned.
    fn stage_seen(&self, set: &[u8], rows: &mut Rows<'_>) -> Result<usize, StepError> {
        // Engine point (CR 704.5h, 702.12a): no mark is consumed, so a
        // creature that survived its deathtouch damage keeps the mark.
        if gx_state::mutant::on("deathtouch-sticks") {
            return Ok(0);
        }
        let mut n = 0;
        for si in bits(set, self.hi) {
            let Some(s) = self.slots.get(si).filter(|s| s.zone != zone::NONE) else {
                continue;
            };
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            };
            rows.push(Event::new(K::DeathtouchSeen, 0).with_a(o.to_u32()))?;
            n += 1;
        }
        Ok(n)
    }
}

/// CR 702.179a: stages one `Designate(SPEED = 1)` per live `speed == 0` seat
/// controlling a phased-in battlefield permanent in `set` (`obj::START_ENGINES`).
fn stage_start_engines<M>(
    r: &gx_state::event::Regions<'_, M>,
    hi: usize,
    v: &gx_view::derive::View<'_>,
    set: &[u8],
    live: u8,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let bf = zone::battlefield(r.n);
    let mut mask = 0u8;
    for si in bits(set, hi) {
        let Some(s) = r
            .slots
            .get(si)
            .filter(|s| s.zone == bf && s.status & gx_state::zone::status::PHASED_OUT == 0)
        else {
            continue;
        };
        let ctl = gx_view::chars::controller_at(v, si).unwrap_or_else(|| s.controller());
        let bit = 1u8.checked_shl(u32::from(ctl)).unwrap_or(0);
        if live & bit != 0 && r.seats.get(usize::from(ctl)).is_some_and(|x| x.speed == 0) {
            mask |= bit;
        }
    }
    while mask != 0 {
        let seat = mask.trailing_zeros() as u8;
        mask &= mask - 1;
        let ev = Event::new(K::Designate, 0)
            .with_seat(seat)
            .with_c(u32::from(designation::SPEED) | (1u32 << 8));
        rows.push(ev)?;
    }
    Ok(())
}

/// Stages the rows that complete `seat`'s dungeon: the marker cleared and the
/// completed count one up (CR 309.6, 701.49c).
fn completed(
    facts: &[gx_state::store::d01_store_identity_zones::SeatFacts],
    seat: u8,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let fact = |id: u8, v: u32| {
        Event::new(K::Designate, 0)
            .with_seat(seat)
            .with_c(u32::from(id) | v << 8)
    };
    rows.push(fact(id::DUNGEON, 0))?;
    rows.push(fact(id::ROOM, 0))?;
    // Engine point (CR 309.7): the dungeon is not counted as completed.
    if !gx_state::mutant::on("completed-not-counted") {
        let n = facts
            .get(usize::from(seat))
            .map_or(0, |f| u32::from(f.dungeons_done));
        rows.push(fact(id::DUNGEONS_DONE, (n + 1).min(0xFF)))?;
    }
    Ok(())
}
