//! `gx-state::fork`: a fork that copies live bytes only (P11).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md) ("Store
//! slab fork"); module map addition in 14. Its home is `gx-search`'s slab
//! fork; it lives here until `gx-search` takes it, since it names every
//! store and `derived` region.
//!
//! [`n4::fork`] and [`n8::fork`] copy every region of the store and
//! `derived` except three kinds of dead bytes: the mark buffer past its head
//! (`MarkBuffer::fork_from`), control-stack bytes at or above both stores'
//! `used` (zero in both, D7), and the regions of views not built yet
//! (`mana_potential`, `cast_cand`, `seat_view`: zero in every `derived`),
//! except the first `3 x N x (S/8 + 8) + 3 x S + (S/8 + 8)` bytes of `mana_potential`, which hold the
//! activation sets and face-down permanent set (gx-view `act_sets`) and are copied.
//! A const assert holds that the copied and skipped regions sum to each
//! record's size, so a new region cannot be missed silently.
//!
//! [`n4::copy_store`] and [`n8::copy_store`] are that copy for the store
//! alone (no `derived`): a restore, a checkpoint image or any other copy of
//! one store into another pays for the live bytes, not the capacity.
//!
//! The slot-sized regions are copied up to a slot high-water mark only (01
//! "Slot high-water mark"; 14 "Capacity fixed, cost follows use"): the
//! store's slots up to the larger of both stores' marks, and `derived`'s
//! `chars` entries, slot dirty masks and slot summaries up to the larger of
//! both `derived` marks. Each buffer keeps every slot-indexed byte at or past
//! its own mark as in `ZERO` (a never-used free slot, a never-marked
//! `derived` row), so the bytes past both marks already agree and the fork
//! equals a whole copy byte for byte, as the frames past both `used` do.

macro_rules! copy {
    ($d:expr, $s:expr; $($f:ident),* $(,)?) => { $( $d.$f = $s.$f; )* };
}
macro_rules! sum {
    ($r:ty; $($f:ident),* $(,)?) => { 0 $( + size(|x: &$r| &x.$f) )* };
}
macro_rules! eq {
    ($a:expr, $b:expr; $($f:ident),* $(,)?) => { true $( && $a.$f == $b.$f )* };
}
macro_rules! store_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)*
            header, seats, seat_facts, cmd_damage, pad_slots, free, pad_order, order,
            zones, lki, lki_free, lki_spill_pool, lki_spill, pad_control, control,
            turn_plan, pending, pending_free, delayed, delayed_free, trig_records,
            trig_free, shields, shields_free, ce, ce_free, locked, locked_free,
            combat, combatants, block_pairs, targets, targets_free, counter_spill,
            counter_free, choices, choices_free, links, links_free, patches,
            patches_free, piles, piles_free, stickers, stickers_free, history, pad_end,
        )
    };
}
macro_rules! derived_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)*
            generations, chars_spill, ce_entries, ce_members,
            ce_orders, repl_index, pad_repl, trig_index, pad_trig, sba_cand, pad_sba,
        )
    };
}

/// 64-slot words covering slots `0..h`.
const fn words(h: usize) -> usize {
    h.div_ceil(64)
}

/// Size of the field `f` reads.
const fn size<R, T>(_: fn(&R) -> &T) -> usize {
    core::mem::size_of::<T>()
}

macro_rules! layout {
    ($m:ident) => {
        /// The fork of this layout.
        pub mod $m {
            use super::{size, words};
            use crate::store::$m::{Derived, N, S, Store};

            /// Bytes of `mana_potential` the activation sets and face-down set
            /// use (gx-view `act_sets::bytes`).
            const ACT_SETS: usize = 3 * N * (S / 8 + 8) + 3 * S + (S / 8 + 8);

            // Every region is copied or named as skipped (frames, mark
            // buffer; the three unbuilt views).
            const _: () = assert!(
                store_fields!(sum!(Store;))
                    + size(|x: &Store| &x.slots)
                    + size(|x: &Store| &x.facts)
                    + size(|x: &Store| &x.frames)
                    + size(|x: &Store| &x.mark_buffer)
                    == core::mem::size_of::<Store>()
            );
            const _: () = assert!(
                derived_fields!(sum!(Derived;))
                    + size(|x: &Derived| &x.dirty)
                    + size(|x: &Derived| &x.slot_marks)
                    + size(|x: &Derived| &x.chars)
                    + size(|x: &Derived| &x.mana_potential)
                    + size(|x: &Derived| &x.cast_cand)
                    + size(|x: &Derived| &x.seat_view)
                    == core::mem::size_of::<Derived>()
            );

            /// Copies `g`'s live store bytes into `dg`: the frames below
            /// both `used` lines, the mark buffer below its head, the slots
            /// and facts words up to both slot marks, and every other region
            /// whole. The bytes it leaves are dead in both buffers (each
            /// buffer keeps them as in `ZERO`), so afterwards `dg` equals a
            /// whole copy of `g` byte for byte. Both must be valid stores, as
            /// every buffer that held a game or `ZERO` is.
            ///
            /// This is a store's live copy on its own (14 "Store slab
            /// fork": a restore or a checkpoint image pays for its live
            /// bytes, not its capacity).
            pub fn copy_store(g: &Store, dg: &mut Store) {
                let used = usize::from(g.control.used.max(dg.control.used));
                if let (Some(to), Some(from)) = (dg.frames.get_mut(..used), g.frames.get(..used)) {
                    to.copy_from_slice(from);
                }
                dg.mark_buffer.fork_from(&g.mark_buffer);
                // Slots up to both marks (read before the header is copied).
                let hi = usize::from(g.header.slot_high.max(dg.header.slot_high)).min(S);
                if let (Some(to), Some(from)) = (dg.slots.get_mut(..hi), g.slots.get(..hi)) {
                    to.copy_from_slice(from);
                }
                // The facts words with them: zero past the mark in both.
                if let (Some(to), Some(from)) = (dg.facts.get_mut(..hi), g.facts.get(..hi)) {
                    to.copy_from_slice(from);
                }
                store_fields!(copy!(dg, g;));
            }

            /// Makes (`dg`, `dd`) a fork of (`g`, `d`): after it, any sequence
            /// of events gives the same live bytes as on a whole copy. `dg`
            /// and `dd` must be a valid store and `derived` (bytes above
            /// `used` zero, unbuilt views zero), as every buffer that held a
            /// game or `ZERO` is.
            pub fn fork(g: &Store, d: &Derived, dg: &mut Store, dd: &mut Derived) {
                copy_store(g, dg);
                // `derived`'s slot regions up to both of its marks.
                let dh = derived_high(d).max(derived_high(dd)).min(S);
                copy_to(&mut dd.chars, &d.chars, 0, 48 * dh);
                copy_to(&mut dd.dirty, &d.dirty, 0, 8 * dh);
                copy_to(&mut dd.dirty, &d.dirty, 8 * S, d.dirty.len());
                let sw = 8 * words(dh);
                copy_to(&mut dd.slot_marks, &d.slot_marks, 0, sw);
                for set in 1..5 {
                    copy_to(&mut dd.slot_marks, &d.slot_marks, set * (S / 8), set * (S / 8) + sw);
                }
                derived_fields!(copy!(dd, d;));
                if let (Some(to), Some(from)) = (
                    dd.mana_potential.get_mut(..ACT_SETS),
                    d.mana_potential.get(..ACT_SETS),
                ) {
                    to.copy_from_slice(from);
                }
            }

            /// `derived`'s slot high-water mark (gx-state `SLOT_HIGH`).
            fn derived_high(d: &Derived) -> usize {
                let at = 4 * (64 + crate::event::emit::SLOT_HIGH);
                d.generations
                    .get(at..at + 4)
                    .and_then(|b| b.try_into().ok())
                    .map_or(S, |b| u32::from_le_bytes(b) as usize)
            }

            fn copy_to(to: &mut [u8], from: &[u8], a: usize, b: usize) {
                if let (Some(t), Some(f)) = (to.get_mut(a..b), from.get(a..b)) {
                    t.copy_from_slice(f);
                }
            }

            /// Whether two stores hold the same live bytes: every region
            /// equal, the mark buffer compared below its head.
            pub fn live_eq(a: &Store, b: &Store) -> bool {
                store_fields!(eq!(a, b;))
                    && a.slots == b.slots
                    && a.facts == b.facts
                    && a.frames == b.frames
                    && a.mark_buffer.live_eq(&b.mark_buffer)
            }
        }
    };
}

layout!(n4);
layout!(n8);
