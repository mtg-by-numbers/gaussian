//! The `Regions` type-erasing view and the per-layout `EmitStore` impls
//! (a pure move out of `mod.rs`, which sits at its size cap).

use super::marks::STUB_BYTES;
use super::*;

/// The store regions `emit` reads and writes, borrowed from one store
/// through its public fields (one body serves every seat count).
pub struct Regions<'a, B: ?Sized = MarkBuffer> {
    /// Seat count N.
    pub n: usize,
    /// The slots.
    pub slots: &'a mut [Slot],
    /// The free bitmap (set = free).
    pub free: &'a mut [u32],
    /// The order array.
    pub order: &'a mut [u16],
    /// The zone headers.
    pub zones: &'a mut [ZoneHeader],
    /// Zone number to header index.
    pub index: &'a [u8; 256],
    /// The store header: the seat fields (13), the generator state, the next
    /// timestamp and batch id, the slot high-water mark, the live `ce` counts
    /// and the damaged count, read and written through this one pointer.
    pub header: &'a mut Header,
    /// The seat records.
    pub seats: &'a mut [Seat],
    /// The seat facts records (01, D-ARCH1).
    pub seat_facts: &'a mut [crate::store::d01_store_identity_zones::SeatFacts],
    /// The facts words, one per slot (01, D-ARCH1).
    pub facts: &'a mut [u64],
    /// The counter spill cells.
    pub counter_spill: &'a mut [CounterCell],
    /// Commander damage, flattened: victim `v`'s cell for seat `s`'s
    /// commander `c` (0 or 1) is at `v x 2N + 2s + c` (13, CR 903.10a).
    pub cmd_damage: &'a mut [u8],
    /// The counter spill free mask.
    pub counter_free: &'a mut [u32],
    /// The locked sets, flattened.
    pub locked: &'a mut [u32],
    /// The `ce` records (06).
    pub ce: &'a mut [crate::store::d06_layers::CeRecord],
    /// The `ce` record free mask (set = free).
    pub ce_free: &'a mut [u32],
    /// The locked-set free mask (set = free): 16 sets, two words at every
    /// seat count (`store::mask_words(16)`), so the whole mask is inline.
    pub locked_free: &'a mut [u32; crate::store::mask_words(16)],
    /// The prevention shield rows (07, D1).
    pub shields: &'a mut [crate::store::d07_replacement::Shield],
    /// The shield row free mask (set = free).
    pub shields_free: &'a mut [u32],
    /// The pending area (08, D1).
    pub pending: &'a mut [crate::store::d08_triggers::Pending],
    /// The pending free mask (set = free).
    pub pending_free: &'a mut [u32],
    /// The delayed records (08, D1).
    pub delayed: &'a mut [crate::store::d08_triggers::Delayed],
    /// The delayed free mask (set = free).
    pub delayed_free: &'a mut [u32],
    /// The trigger records (08, D1).
    pub trig_records: &'a mut [crate::store::d08_triggers::TrigMark],
    /// The trigger record free mask (set = free).
    pub trig_free: &'a mut [u32],
    /// The LKI records (01, D17).
    pub lki: &'a mut [crate::store::d01_store_identity_zones::Lki],
    /// The LKI free mask (set = free).
    pub lki_free: &'a mut [u32],
    /// The LKI spill pool header (06, D17, D-ARCH1).
    pub lki_spill_pool: &'a mut crate::store::d06_layers::LkiSpillPool,
    /// The LKI spill entries: the store's copy of a departed object's facts
    /// word and its free list (06, D-ARCH1).
    pub lki_spill: &'a mut [crate::store::d06_layers::LkiSpill],
    /// The targets pool: what stack objects target (05, `StackWord`).
    pub targets: &'a mut [ObjRef],
    /// The targets pool free mask (set = free).
    pub targets_free: &'a mut [u32],
    /// The choice pool: stack objects' mode words and divided shares (05).
    pub choices: &'a mut [u32],
    /// The choice pool free mask (set = free).
    pub choices_free: &'a mut [u32],
    /// The linked-ability records (05, CR 607).
    pub links: &'a mut [crate::store::d05_cast_resolve::LinkedAbilityRecord],
    /// The linked-ability free mask (set = free).
    pub links_free: &'a mut [u32],
    /// The patch pool: copy exceptions (11, CR 707.9b).
    pub patches: &'a mut [crate::store::d11_copy_faces::Patch],
    /// The patch pool free mask (set = free).
    pub patches_free: &'a mut [u32],
    /// This-turn tallies per seat.
    pub history: &'a mut [[u16; 64]],
    /// The control header and decision record.
    pub control: &'a mut Control,
    /// The turn plan (04).
    pub turn_plan: &'a mut TurnPlan,
    /// The frame byte stack (04, D7): `6 x S` bytes.
    pub frames: &'a mut [u8],
    /// The combat header (10): 16 bytes plus one seat mask per seat.
    pub combat: &'a mut [u8],
    /// The combatant rows (10): S/4.
    pub combatants: &'a mut [crate::store::d10_combat::Combatant],
    /// The block pairs (10): S/4.
    pub block_pairs: &'a mut [crate::store::d10_combat::BlockPair],
    /// The undo mark buffer.
    pub mb: &'a mut B,
}

impl<'a, B: MarkOps + 'static> Regions<'a, B> {
    /// The same regions with the mark buffer's type erased, so one reader
    /// serves every seat count's [`EmitStore::Marks`] (the eight-seat mark
    /// buffer is a different type, 01 "Bookkeeping worst cases").
    pub fn erased(self) -> Regions<'a, dyn core::any::Any> {
        let Regions {
            n,
            slots,
            free,
            order,
            zones,
            index,
            header,
            seats,
            seat_facts,
            facts,
            counter_spill,
            cmd_damage,
            counter_free,
            locked,
            ce,
            ce_free,
            locked_free,
            shields,
            shields_free,
            pending,
            pending_free,
            delayed,
            delayed_free,
            trig_records,
            trig_free,
            lki,
            lki_free,
            lki_spill_pool,
            lki_spill,
            targets,
            targets_free,
            choices,
            choices_free,
            links,
            links_free,
            patches,
            patches_free,
            history,
            control,
            turn_plan,
            frames,
            combat,
            combatants,
            block_pairs,
            mb,
        } = self;
        Regions {
            n,
            slots,
            free,
            order,
            zones,
            index,
            header,
            seats,
            seat_facts,
            facts,
            counter_spill,
            cmd_damage,
            counter_free,
            locked,
            ce,
            ce_free,
            locked_free,
            shields,
            shields_free,
            pending,
            pending_free,
            delayed,
            delayed_free,
            trig_records,
            trig_free,
            lki,
            lki_free,
            lki_spill_pool,
            lki_spill,
            targets,
            targets_free,
            choices,
            choices_free,
            links,
            links_free,
            patches,
            patches_free,
            history,
            control,
            turn_plan,
            frames,
            combat,
            combatants,
            block_pairs,
            mb,
        }
    }
}

macro_rules! layout {
    ($m:ident) => {
        impl EmitStore for crate::store::$m::Store {
            type Derived = crate::store::$m::Derived;
            type Marks = crate::store::$m::Marks;
            #[inline]
            fn regions(&mut self) -> Regions<'_, Self::Marks> {
                Regions {
                    n: crate::store::$m::N,
                    slots: &mut self.slots,
                    free: &mut self.free,
                    order: &mut self.order,
                    zones: &mut self.zones,
                    index: &crate::store::$m::ZONE_HEADER_IDX,
                    header: &mut self.header,
                    seats: &mut self.seats,
                    seat_facts: &mut self.seat_facts,
                    facts: &mut self.facts,
                    counter_spill: &mut self.counter_spill,
                    cmd_damage: self.cmd_damage.as_flattened_mut(),
                    counter_free: &mut self.counter_free,
                    locked: self.locked.as_flattened_mut(),
                    ce: &mut self.ce,
                    ce_free: &mut self.ce_free,
                    locked_free: &mut self.locked_free,
                    shields: &mut self.shields,
                    shields_free: &mut self.shields_free,
                    pending: &mut self.pending,
                    pending_free: &mut self.pending_free,
                    delayed: &mut self.delayed,
                    delayed_free: &mut self.delayed_free,
                    trig_records: &mut self.trig_records,
                    trig_free: &mut self.trig_free,
                    lki: &mut self.lki,
                    lki_free: &mut self.lki_free,
                    lki_spill_pool: &mut self.lki_spill_pool,
                    lki_spill: &mut self.lki_spill,
                    targets: &mut self.targets,
                    targets_free: &mut self.targets_free,
                    choices: &mut self.choices,
                    choices_free: &mut self.choices_free,
                    links: &mut self.links,
                    links_free: &mut self.links_free,
                    patches: &mut self.patches,
                    patches_free: &mut self.patches_free,
                    history: &mut self.history,
                    control: &mut self.control,
                    turn_plan: &mut self.turn_plan,
                    frames: &mut self.frames,
                    combat: &mut self.combat,
                    combatants: &mut self.combatants,
                    block_pairs: &mut self.block_pairs,
                    mb: &mut self.mark_buffer,
                }
            }
        }
        impl EmitDerived for crate::store::$m::Derived {
            const ZERO: Self = crate::store::$m::Derived::ZERO;
            #[inline]
            fn regions(&mut self) -> DerivedRegions<'_> {
                DerivedRegions {
                    dirty: &mut self.dirty,
                    generations: &mut self.generations,
                    marks: &mut self.slot_marks,
                    chars_at: DerivedRegions::chars_marks_at(crate::store::$m::S),
                    s: crate::store::$m::S,
                }
            }
        }
    };
}
layout!(n4);
layout!(n8);

/// Splits the mark buffer out of `r`: the buffer, and the same regions over
/// a stand-in buffer (`stub`) that `Restore` never reads.
#[inline]
pub(super) fn split_marks<'x, B: ?Sized>(
    r: &'x mut Regions<'_, B>,
    stub: &'x mut MarkBuffer<STUB_BYTES>,
) -> (&'x mut B, Regions<'x, MarkBuffer<STUB_BYTES>>) {
    let Regions {
        n,
        slots,
        free,
        order,
        zones,
        index,
        header,
        seats,
        seat_facts,
        facts,
        counter_spill,
        cmd_damage,
        counter_free,
        locked,
        ce,
        ce_free,
        locked_free,
        shields,
        shields_free,
        pending,
        pending_free,
        delayed,
        delayed_free,
        trig_records,
        trig_free,
        lki,
        lki_free,
        lki_spill_pool,
        lki_spill,
        targets,
        targets_free,
        choices,
        choices_free,
        links,
        links_free,
        patches,
        patches_free,
        history,
        control,
        turn_plan,
        frames,
        combat,
        combatants,
        block_pairs,
        mb,
    } = r;
    let rest = Regions {
        n: *n,
        slots,
        free,
        order,
        zones,
        index,
        header,
        seats,
        seat_facts,
        facts,
        counter_spill,
        cmd_damage,
        counter_free,
        locked,
        ce,
        ce_free,
        locked_free,
        shields,
        shields_free,
        pending,
        pending_free,
        delayed,
        delayed_free,
        trig_records,
        trig_free,
        lki,
        lki_free,
        lki_spill_pool,
        lki_spill,
        targets,
        targets_free,
        choices,
        choices_free,
        links,
        links_free,
        patches,
        patches_free,
        history,
        control,
        turn_plan,
        frames,
        combat,
        combatants,
        block_pairs,
        mb: stub,
    };
    (mb, rest)
}
