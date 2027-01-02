//! [`Source`], [`Buffer`] and [`Work`] for the four- and eight-seat layouts
//! (01 "Byte ledger"): one macro body per seat count.

use super::{Buffer, Facts, Parts, Source, View, Work, WorkParts};
use gx_state::event::emit::unpaid;
use gx_state::event::{DerivedRegions, Event};
use gx_state::scratch::REPL_SET_WORDS;
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_state::store::d10_combat::{BlockPair, Combatant};
use gx_state::store::d15_everything_in::Sticker;

/// Walk-only `Scratch` regions passed into view refresh (no `repl` slot).
pub struct WalkParts<'a> {
    /// Working `ChEntry` per slot.
    pub walk: &'a mut [ChEntry],
    /// Started bits per effect id (CR 613.6): S/2 bits.
    pub started: &'a mut [u32],
    /// Walk-made entries (06 "Statics made mid-walk"): 64 entries.
    pub walk_made: &'a mut [CeEntry; 64],
    /// 64 slot sets of S/32 words, flattened.
    pub sets: &'a mut [u32],
    /// Layer-6 grant records this walk makes, in walk order (06 "Granted
    /// abilities"; see [`super::WorkParts::grants`]).
    pub grants: &'a mut [u32],
}

/// Scratch backing for one replacement batch (07): rows and applied sets.
pub struct ReplBuf<'a> {
    /// Staged rows (`REPL_ROWS` entries).
    pub ev: &'a mut [Event],
    /// Per-row applied sets (`REPL_ROWS` entries of `REPL_SET_WORDS` words).
    pub applied: &'a mut [[u64; REPL_SET_WORDS]],
}

impl<'a> WorkParts<'a> {
    /// Takes the replacement batch backing for one `Rows` scope.
    pub fn take_repl(&mut self) -> Option<ReplBuf<'a>> {
        self.repl.take()
    }
    /// Returns the replacement batch backing when a `Rows` scope ends.
    pub fn put_repl(&mut self, buf: ReplBuf<'a>) {
        self.repl = Some(buf);
    }
}

/// A caller that has split its `Scratch` (exec's staging beside the walk)
/// hands the walk regions on as they are.
impl Work for WorkParts<'_> {
    fn work(&mut self) -> WorkParts<'_> {
        WorkParts {
            walk: &mut *self.walk,
            started: &mut *self.started,
            walk_made: &mut *self.walk_made,
            sets: &mut *self.sets,
            grants: &mut *self.grants,
            repl: self.repl.as_mut().map(|b| ReplBuf {
                ev: &mut *b.ev,
                applied: &mut *b.applied,
            }),
        }
    }
    #[inline]
    fn walk_parts(&mut self) -> WalkParts<'_> {
        WalkParts {
            walk: &mut *self.walk,
            started: &mut *self.started,
            walk_made: &mut *self.walk_made,
            sets: &mut *self.sets,
            grants: &mut *self.grants,
        }
    }
}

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
        impl crate::chars::Fight for gx_state::store::$m::Store {
            fn rows(&self) -> (&[u8], &[Combatant], &[BlockPair]) {
                (&self.combat, &self.combatants, &self.block_pairs)
            }
            fn unpaid(&self) -> Option<unpaid::Unpaid> {
                unpaid::of(&self.control, &self.frames)
            }
            fn stickers(&self) -> (&[Sticker], &[u32]) {
                (&self.stickers, &self.stickers_free)
            }
        }

        impl Source for gx_state::store::$m::Store {
            #[inline]
            fn shields_live(&self) -> (&[u32], &[gx_state::store::d07_replacement::Shield]) {
                (&self.shields_free, &self.shields)
            }
            #[inline]
            fn active_seat(&self) -> u8 {
                self.header.seat_fields[ACTIVE_AT]
            }
            #[inline]
            fn step(&self) -> u8 {
                self.turn_plan.cursor
            }
            fn facts(&self) -> Facts<'_> {
                Facts {
                    n: gx_state::store::$m::N,
                    n_seats: match self.header.seat_fields[N_SEATS_AT] as usize {
                        0 => gx_state::store::$m::N,
                        k => k.min(gx_state::store::$m::N),
                    },
                    seats: &self.seats,
                    seat_facts: &self.seat_facts,
                    history: &self.history,
                    cmd_damage: self.cmd_damage.as_flattened(),
                    left: self.header.seat_fields[LEFT_AT],
                    active: self.header.seat_fields[ACTIVE_AT],
                    step: self.turn_plan.cursor,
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
                    slot_facts: &self.facts,
                    links: &self.links,
                    links_free: &self.links_free,
                    counter_spill: &self.counter_spill,
                    rng: &self.header.rng,
                    next_ts: self.header.next_ts,
                    lki: &self.lki,
                    fight: self,
                    patches: &self.patches,
                    piles: &self.piles,
                    patches_free: &self.patches_free,
                }
            }
        }
        impl Buffer for gx_state::store::$m::Derived {
            #[inline]
            fn parts(&mut self) -> Parts<'_> {
                Parts {
                    n: gx_state::store::$m::N,
                    dr: DerivedRegions {
                        dirty: &mut self.dirty,
                        generations: &mut self.generations,
                        marks: &mut self.slot_marks,
                        chars_at: DerivedRegions::chars_marks_at(gx_state::store::$m::S),
                        s: gx_state::store::$m::S,
                    },
                    sba_cand: &mut self.sba_cand,
                    repl_index: &mut self.repl_index,
                    trig_index: &mut self.trig_index,
                    mana_potential: &mut self.mana_potential,
                    cast_cand: &mut self.cast_cand,
                    chars: &mut self.chars,
                    chars_spill: &mut self.chars_spill,
                    ce_entries: &mut self.ce_entries,
                    ce_orders: &mut self.ce_orders,
                }
            }
            #[inline]
            fn fresh_mask(&self) -> u32 {
                let [.., a, b, c, d] = self.generations;
                u32::from_le_bytes([a, b, c, d])
            }
            #[inline]
            fn view(&self) -> View<'_> {
                View {
                    n: gx_state::store::$m::N,
                    s: gx_state::store::$m::S,
                    generations: &self.generations,
                    sba_cand: &self.sba_cand,
                    repl_index: &self.repl_index,
                    trig_index: &self.trig_index,
                    mana_potential: &self.mana_potential,
                    cast_cand: &self.cast_cand,
                    chars: &self.chars,
                    chars_spill: &self.chars_spill,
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
                    walk_made: &mut self.walk_made,
                    sets: self.walk_members.as_flattened_mut(),
                    grants: &mut self.grants,
                    repl: Some(ReplBuf {
                        ev: &mut self.repl_ev,
                        applied: &mut self.repl_applied,
                    }),
                }
            }
            #[inline]
            fn walk_parts(&mut self) -> WalkParts<'_> {
                WalkParts {
                    walk: &mut self.walk,
                    started: &mut self.walk_started,
                    walk_made: &mut self.walk_made,
                    sets: self.walk_members.as_flattened_mut(),
                    grants: &mut self.grants,
                }
            }
        }
    };
}
layout!(n2, n2);
layout!(n4, n4);
layout!(n8, n8);
