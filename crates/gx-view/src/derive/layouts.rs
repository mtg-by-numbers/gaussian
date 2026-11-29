//! [`Source`], [`Buffer`] and [`Work`] for the four- and eight-seat layouts
//! (01 "Byte ledger"): one macro body per seat count.

use super::{Buffer, Facts, Parts, Source, View, Work, WorkParts};
use gx_state::event::DerivedRegions;

/// Header byte of the seat count (13-seat-header.toml: `n_seats` at byte 0).
const N_SEATS_AT: usize = 0;
/// Header byte of the left mask (13-seat-header.toml: `left` at byte 4).
const LEFT_AT: usize = 4;
/// Header byte of the active seat (13-seat-header.toml).
const ACTIVE_AT: usize = 2;
/// 13-seat-header: `format`, the row of `gx-prog::format`.
const FORMAT_AT: usize = 6;

macro_rules! layout {
    ($m:ident, $sc:ident) => {
        impl Source for gx_state::store::$m::Store {
            fn facts(&self) -> Facts<'_> {
                Facts {
                    n: gx_state::store::$m::N,
                    n_seats: match self.header.seat_fields[N_SEATS_AT] as usize {
                        0 => gx_state::store::$m::N,
                        k => k.min(gx_state::store::$m::N),
                    },
                    seats: &self.seats,
                    cmd_damage: self.cmd_damage.as_flattened(),
                    left: self.header.seat_fields[LEFT_AT],
                    active: self.header.seat_fields[ACTIVE_AT],
                    format: self.header.seat_fields[FORMAT_AT],
                    slots: &self.slots,
                    slot_high: usize::from(self.header.slot_high).min(gx_state::store::$m::S),
                    ce: &self.ce,
                    ce_free: &self.ce_free,
                    locked: self.locked.as_flattened(),
                    order: &self.order,
                    zones: &self.zones,
                    index: &gx_state::store::$m::ZONE_HEADER_IDX,
                    shields: &self.shields,
                    shields_free: &self.shields_free,
                    delayed: &self.delayed,
                    delayed_free: &self.delayed_free,
                    counter_spill: &self.counter_spill,
                    rng: &self.header.rng,
                    next_ts: self.header.next_ts,
                    lki: &self.lki,
                }
            }
        }
        impl Buffer for gx_state::store::$m::Derived {
            fn parts(&mut self) -> Parts<'_> {
                Parts {
                    n: gx_state::store::$m::N,
                    dr: DerivedRegions {
                        dirty: &mut self.dirty,
                        generations: &mut self.generations,
                        marks: &mut self.slot_marks,
                        s: gx_state::store::$m::S,
                    },
                    sba_cand: &mut self.sba_cand,
                    repl_index: &mut self.repl_index,
                    trig_index: &mut self.trig_index,
                    mana_potential: &mut self.mana_potential,
                    chars: &mut self.chars,
                    ce_entries: &mut self.ce_entries,
                    ce_orders: &mut self.ce_orders,
                }
            }
            fn fresh_mask(&self) -> u32 {
                let [.., a, b, c, d] = self.generations;
                u32::from_le_bytes([a, b, c, d])
            }
            fn view(&self) -> View<'_> {
                View {
                    n: gx_state::store::$m::N,
                    s: gx_state::store::$m::S,
                    generations: &self.generations,
                    sba_cand: &self.sba_cand,
                    repl_index: &self.repl_index,
                    trig_index: &self.trig_index,
                    mana_potential: &self.mana_potential,
                    chars: &self.chars,
                    ce_entries: &self.ce_entries,
                    ce_orders: &self.ce_orders,
                }
            }
        }
        impl Work for gx_state::scratch::$sc::Scratch {
            fn work(&mut self) -> WorkParts<'_> {
                WorkParts {
                    walk: &mut self.walk,
                    started: &mut self.walk_started,
                    sets: self.walk_members.as_flattened_mut(),
                }
            }
        }
    };
}
layout!(n4, n4);
layout!(n8, n8);
