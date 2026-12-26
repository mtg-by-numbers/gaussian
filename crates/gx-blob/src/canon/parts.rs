//! `gx-blob::canon::parts`: borrowed store regions ([`Parts`], [`PartsMut`])
//! and per-layout entry points ([`n4`], [`n8`]) for canonical order
//! (12 "Algorithms").

use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Header, Lki, SeatFacts, Slot};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeRecord, LkiSpill};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
use gx_state::store::d10_combat::Combatant;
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
    pub(super) combatants: &'a [Combatant],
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
    pub(super) lki_spill: &'a mut [LkiSpill],
    pub(super) pending: &'a mut [Pending],
    pub(super) pending_free: &'a mut [u32],
    pub(super) delayed: &'a mut [Delayed],
    pub(super) trig: &'a mut [TrigMark],
    pub(super) shields: &'a mut [Shield],
    pub(super) ce: &'a mut [CeRecord],
    pub(super) locked: &'a mut [u32],
    pub(super) combatants: &'a mut [Combatant],
    pub(super) targets: &'a mut [ObjRef],
    pub(super) choices: &'a mut [u32],
    pub(super) counters: &'a mut [CounterCell],
    pub(super) links: &'a mut [LinkedAbilityRecord],
    pub(super) piles: &'a mut [Pile],
    pub(super) stickers: &'a mut [Sticker],
}

macro_rules! canon_layout {
    ($($m:ident),+) => {$(
        #[doc = concat!("Canonical order of [`gx_state::store::", stringify!($m), "::Store`].")]
        pub mod $m {
            use super::super::{CanonError, Canonical, W, run};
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
                    combatants: &g.combatants,
                    targets: &g.targets,
                    choices: &g.choices,
                    counters: (&g.counter_spill, &g.counter_free),
                    links: (&g.links, &g.links_free),
                    piles: (&g.piles, &g.piles_free),
                    stickers: (&g.stickers, &g.stickers_free),
                }
            }

            fn parts_mut(g: &mut Store) -> PartsMut<'_> {
                PartsMut {
                    header: &mut g.header,
                    seat_facts: &mut g.seat_facts,
                    slots: &mut g.slots,
                    facts: &mut g.facts,
                    free: &mut g.free,
                    order: &mut g.order,
                    lki: &mut g.lki,
                    lki_spill: &mut g.lki_spill,
                    pending: &mut g.pending,
                    pending_free: &mut g.pending_free,
                    delayed: &mut g.delayed,
                    trig: &mut g.trig_records,
                    shields: &mut g.shields,
                    ce: &mut g.ce,
                    locked: g.locked.as_flattened_mut(),
                    combatants: &mut g.combatants,
                    targets: &mut g.targets,
                    choices: &mut g.choices,
                    counters: &mut g.counter_spill,
                    links: &mut g.links,
                    piles: &mut g.piles,
                    stickers: &mut g.stickers,
                }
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
                let mut w = W {
                    key: &mut work.key,
                    acc: &mut work.acc,
                    pos: &mut work.pos,
                    rank: &mut work.rank,
                    perm: &mut work.perm,
                    inv: &mut work.inv,
                    sk: &mut work.sk,
                    edges: &mut work.edges,
                    items: &mut work.items,
                    n_edges: 0,
                    n_items: 0,
                };
                let rounds = run(&parts(src), &mut w, &mut parts_mut(out))?;
                gx_state::event::emit::shorten_lone_groups(
                    &mut out.slots,
                    &mut out.choices,
                    &mut out.choices_free,
                );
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

canon_layout!(n2, n4, n8);
