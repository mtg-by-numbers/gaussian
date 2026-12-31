//! `gx-blob::canon::parts`: borrowed store regions ([`Parts`], [`PartsMut`])
//! and per-layout entry points ([`n4`], [`n8`]) for canonical order
//! (12 "Algorithms").

use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Header, Lki, SeatFacts, Slot};
use gx_state::store::d04_control_stack::Control;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeRecord, LkiSpill};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
use gx_state::store::d10_combat::{BlockPair, Combatant};
use gx_state::store::d11_copy_faces::Pile;
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::ZoneHeader;

/// The store regions `canon` reads, borrowed from one store.
pub(super) struct Parts<'a> {
    pub(super) n: usize,
    pub(super) index: &'a [u8; 256],
    pub(super) header: &'a Header,
    pub(super) seat_facts: &'a [SeatFacts],
    pub(super) slots: &'a [Slot],
    pub(super) facts: &'a [u64],
    pub(super) free: &'a [u32],
    pub(super) order: &'a [u16],
    pub(super) zones: &'a [ZoneHeader],
    pub(super) lki: (&'a [Lki], &'a [u32]),
    pub(super) lki_spill: &'a [LkiSpill],
    pub(super) pending: (&'a [Pending], &'a [u32]),
    pub(super) delayed: (&'a [Delayed], &'a [u32]),
    pub(super) trig: (&'a [TrigMark], &'a [u32]),
    pub(super) shields: (&'a [Shield], &'a [u32]),
    pub(super) ce: (&'a [CeRecord], &'a [u32]),
    pub(super) locked: &'a [u32],
    pub(super) combat: &'a [u8],
    pub(super) combatants: &'a [Combatant],
    pub(super) block_pairs: &'a [BlockPair],
    pub(super) targets: &'a [ObjRef],
    pub(super) choices: &'a [u32],
    pub(super) counters: (&'a [CounterCell], &'a [u32]),
    pub(super) links: (&'a [LinkedAbilityRecord], &'a [u32]),
    pub(super) piles: (&'a [Pile], &'a [u32]),
    pub(super) stickers: (&'a [Sticker], &'a [u32]),
}

/// The regions of `out` that `canon` rewrites.
pub(super) struct PartsMut<'a> {
    pub(super) header: &'a mut Header,
    pub(super) seat_facts: &'a mut [SeatFacts],
    pub(super) slots: &'a mut [Slot],
    pub(super) facts: &'a mut [u64],
    pub(super) free: &'a mut [u32],
    pub(super) order: &'a mut [u16],
    pub(super) lki: &'a mut [Lki],
    pub(super) lki_free: &'a [u32],
    pub(super) lki_spill: &'a mut [LkiSpill],
    pub(super) pending: &'a mut [Pending],
    pub(super) pending_free: &'a mut [u32],
    pub(super) delayed: &'a mut [Delayed],
    pub(super) trig: &'a mut [TrigMark],
    pub(super) shields: &'a mut [Shield],
    pub(super) ce: &'a mut [CeRecord],
    pub(super) locked: &'a mut [u32],
    pub(super) combatants: &'a mut [Combatant],
    pub(super) block_pairs: &'a mut [BlockPair],
    pub(super) targets: &'a mut [ObjRef],
    pub(super) choices: &'a mut [u32],
    pub(super) counters: &'a mut [CounterCell],
    pub(super) links: &'a mut [LinkedAbilityRecord],
    pub(super) links_free: &'a [u32],
    pub(super) piles: &'a mut [Pile],
    pub(super) stickers: &'a mut [Sticker],
    pub(super) control: &'a Control,
    pub(super) frames: &'a mut [u8],
}

macro_rules! canon_layout {
    ($($m:ident $layout:ident $dec_checked:ident),+) => {$(
        #[doc = concat!("Canonical order of [`gx_state::store::", stringify!($m), "::Store`].")]
        pub mod $m {
            use super::super::{CanonError, Canonical, W, hidden, incarnation, run};
            use crate::codec::{Checked, CodecError};
            use crate::redact::{Layout, SeatNumbers};
            use super::{Parts, PartsMut};
            use gx_state::store::$m::{self as st, Store, S, N};

            /// Ranked items: slots, effects, counter cells, stickers.
            pub const ITEMS: usize = S + S / 4 + S / 8 + 8 * N;
            /// Reference edges.
            pub const EDGES: usize = 4 * S;
            /// The work buffers for this store size.
            pub type Work = super::super::Work<S, EDGES, ITEMS>;

            fn parts(g: &Store) -> Parts<'_> {
                Parts {
                    n: N,
                    index: &st::ZONE_HEADER_IDX,
                    header: &g.header,
                    seat_facts: &g.seat_facts,
                    slots: &g.slots,
                    facts: &g.facts,
                    free: &g.free,
                    order: &g.order,
                    zones: &g.zones,
                    lki: (&g.lki, &g.lki_free),
                    lki_spill: &g.lki_spill,
                    pending: (&g.pending, &g.pending_free),
                    delayed: (&g.delayed, &g.delayed_free),
                    trig: (&g.trig_records, &g.trig_free),
                    shields: (&g.shields, &g.shields_free),
                    ce: (&g.ce, &g.ce_free),
                    locked: g.locked.as_flattened(),
                    combat: &g.combat,
                    combatants: &g.combatants,
                    block_pairs: &g.block_pairs,
                    targets: &g.targets,
                    choices: &g.choices,
                    counters: (&g.counter_spill, &g.counter_free),
                    links: (&g.links, &g.links_free),
                    piles: (&g.piles, &g.piles_free),
                    stickers: (&g.stickers, &g.stickers_free),
                }
            }

            /// Every region is named here, so a store that gets a new one is not built until it is said
            /// whether its rows name objects. Those after `frames` do not, and `mark_buffer` is closed in both.
            fn parts_mut(g: &mut Store) -> PartsMut<'_> {
                let Store {
                    header,
                    seat_facts,
                    slots,
                    facts,
                    free,
                    order,
                    lki,
                    lki_spill,
                    pending,
                    pending_free,
                    delayed,
                    trig_records,
                    shields,
                    ce,
                    locked,
                    combatants,
                    block_pairs,
                    targets,
                    choices,
                    counter_spill,
                    links,
                    piles,
                    stickers,
                    seats: _,
                    cmd_damage: _,
                    pad_slots: _, pad_order: _, pad_control: _, pad_end: _,
                    zones: _,
                    lki_free,
                    lki_spill_pool: _,
                    control,
                    turn_plan: _,
                    frames,
                    mark_buffer: _,
                    delayed_free: _,
                    trig_free: _,
                    shields_free: _,
                    ce_free: _,
                    locked_free: _,
                    combat: _,
                    targets_free: _,
                    counter_free: _,
                    choices_free: _,
                    links_free,
                    patches: _,
                    patches_free: _,
                    piles_free: _,
                    stickers_free: _,
                    history: _,
                } = g;
                PartsMut {
                    header,
                    seat_facts,
                    slots,
                    facts,
                    free,
                    order,
                    lki,
                    lki_free,
                    lki_spill,
                    pending,
                    pending_free,
                    delayed,
                    trig: trig_records,
                    shields,
                    ce,
                    locked: locked.as_flattened_mut(),
                    combatants,
                    block_pairs,
                    targets,
                    choices,
                    counters: counter_spill,
                    links,
                    links_free,
                    piles,
                    stickers,
                    control,
                    frames,
                }
            }

            fn buffers(work: &mut Work) -> W<'_> {
                W {
                    key: &mut work.key,
                    acc: &mut work.acc,
                    pos: &mut work.pos,
                    rank: &mut work.rank,
                    perm: &mut work.perm,
                    inv: &mut work.inv,
                    was: &mut work.was,
                    sk: &mut work.sk,
                    edges: &mut work.edges,
                    items: &mut work.items,
                    n_edges: 0,
                    n_items: 0,
                }
            }

            impl SeatNumbers for Store {
                const LAYOUT: Layout = crate::redact::$layout;
                const EMPTY: Self = Store::EMPTY;
                type Work = Work;
                const WORK: Work = Work::ZERO;

                fn decode_covered(&mut self, b: &[u8], c: &Checked) -> Result<(), CodecError> {
                    crate::codec::$dec_checked(self, b, c, true)
                }

                fn number<'a>(
                    &mut self,
                    seat: u8,
                    work: &'a mut Work,
                    out: &'a mut Self,
                ) -> Result<Option<Canonical<'a, Self>>, CanonError> {
                    let (marked, down) = (self.mark_buffer.is_open(), hidden::any(&parts(self), seat));
                    let told = hidden::withhold(&mut self.frames, &mut self.control, &self.slots, (seat, N, down));
                    let mut w = buffers(work);
                    let freed = self.lki_spill_pool.free;
                    let wiped = incarnation::wipe_freed(&mut self.lki_spill, freed);
                    let hid_refs = crate::canon::hidden_refs::stand_in(
                        &mut parts_mut(self),
                        &mut w,
                        (seat, N),
                    )?;
                    let inc =
                        incarnation::renumber(&mut parts_mut(self), &mut w, (seat, N))?
                            | wiped
                            | hid_refs;
                    if !down && !told && !marked {
                        if !inc {
                            return Ok(None);
                        }
                        w.perm.iter_mut().enumerate().for_each(|(i, x)| *x = i as u16);
                        *out = *self;
                    } else {
                        crate::codec::empty_marks(&mut self.mark_buffer);
                        hidden::name(&parts(self), &mut w, seat);
                        *out = *self;
                        hidden::rewrite(&parts(self), &w, &mut parts_mut(out), seat);
                        *self = *out;
                        hidden::number(&parts(self), &mut w, seat)?;
                        hidden::rewrite(&parts(self), &w, &mut parts_mut(out), seat);
                        hidden::settle(&parts(self), &w, &mut parts_mut(out));
                    }
                    let (work, out): (&'a Work, &'a Store) = (work, out);
                    Ok(Some(Canonical {
                        perm: &work.perm,
                        slots: out.slots.as_ptr().cast(),
                        store: out,
                    }))
                }
            }

            /// For the leak check: copies `src` into `out` with the library and hand cards it hides from
            /// `seat` renumbered among themselves (each owner's in reverse order if `reverse`; `canon::hidden`). `false` when
            /// there is nothing to renumber, or a frame or an open undo mark names objects by their numbers.
            #[doc(hidden)]
            pub fn exchange_hidden(
                src: &Store,
                (seat, reverse): (u8, bool),
                work: &mut Work,
                out: &mut Store,
            ) -> bool {
                *out = *src;
                if src.mark_buffer.is_open()
                    || hidden::withhold(&mut out.frames, &mut out.control, &src.slots, (seat, N, true))
                {
                    return false;
                }
                *out = *src;
                let mut w = buffers(work);
                w.was = &mut [];
                hidden::exchange(&parts(src), &mut w, &mut parts_mut(out), (seat, reverse))
            }

            /// Copies `src` into `out` with every reference rewritten to CIx
            /// and every timestamp to its rank; returns the order to encode
            /// `out` with. `src` is never written.
            pub fn canon<'a>(
                src: &Store,
                work: &'a mut Work,
                out: &'a mut Store,
            ) -> Result<Canonical<'a, Store>, CanonError> {
                if src.control.depth != 0 {
                    return Err(CanonError::Frames);
                }
                if src.mark_buffer.is_open() {
                    return Err(CanonError::Mark);
                }
                *out = *src;
                let mut w = buffers(work);
                w.was = &mut [];
                let rounds = run(&parts(src), &mut w, &mut parts_mut(out))?;
                let (n_edges, n_items) = (w.n_edges, w.n_items);
                work.rounds = rounds;
                work.n_edges = n_edges;
                work.n_items = n_items;
                let work: &'a Work = work;
                let out: &'a Store = out;
                Ok(Canonical {
                    perm: &work.perm,
                    slots: out.slots.as_ptr().cast(),
                    store: out,
                })
            }
        }
    )+};
}

canon_layout!(n2 N2 decode_n2_checked, n4 N4 decode_n4_checked, n8 N8 decode_n8_checked);
