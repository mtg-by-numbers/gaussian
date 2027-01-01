//! The `Regions` type-erasing view and the per-layout `EmitStore` impls
//! (a pure move out of `mod.rs`, which sits at its size cap).

use super::*;

/// Read-only view of the store regions, borrowed from one store through
/// `&self` (no mutation, no mark buffer).
#[derive(Clone, Copy)]
pub struct RegionsRef<'a> {
    /// Seat count N.
    pub n: usize,
    /// The slots.
    pub slots: &'a [Slot],
    /// The free bitmap (set = free).
    pub free: &'a [u32],
    /// The order array.
    pub order: &'a [u16],
    /// The zone headers.
    pub zones: &'a [ZoneHeader],
    /// Zone number to header index.
    pub index: &'a [u8; 256],
    /// The store header.
    pub header: &'a Header,
    /// The seat records.
    pub seats: &'a [Seat],
    /// The seat facts records (01, D-ARCH1).
    pub seat_facts: &'a [crate::store::d01_store_identity_zones::SeatFacts],
    /// The facts words, one per slot (01, D-ARCH1).
    pub facts: &'a [u64],
    /// The counter spill cells.
    pub counter_spill: &'a [CounterCell],
    /// Commander damage, flattened.
    pub cmd_damage: &'a [u8],
    /// The counter spill free mask.
    pub counter_free: &'a [u32],
    /// The locked sets, flattened.
    pub locked: &'a [u32],
    /// The `ce` records (06).
    pub ce: &'a [crate::store::d06_layers::CeRecord],
    /// The `ce` record free mask (set = free).
    pub ce_free: &'a [u32],
    /// The locked-set free mask (set = free).
    pub locked_free: &'a [u32; crate::store::mask_words(16)],
    /// The prevention shield rows (07, D1).
    pub shields: &'a [crate::store::d07_replacement::Shield],
    /// The shield row free mask (set = free).
    pub shields_free: &'a [u32],
    /// The pending area (08, D1).
    pub pending: &'a [crate::store::d08_triggers::Pending],
    /// The pending free mask (set = free).
    pub pending_free: &'a [u32],
    /// The delayed records (08, D1).
    pub delayed: &'a [crate::store::d08_triggers::Delayed],
    /// The delayed free mask (set = free).
    pub delayed_free: &'a [u32],
    /// The trigger records (08, D1).
    pub trig_records: &'a [crate::store::d08_triggers::TrigMark],
    /// The trigger record free mask (set = free).
    pub trig_free: &'a [u32],
    /// The LKI records (01, D17).
    pub lki: &'a [crate::store::d01_store_identity_zones::Lki],
    /// The LKI free mask (set = free).
    pub lki_free: &'a [u32],
    /// The LKI spill pool header (06, D17, D-ARCH1).
    pub lki_spill_pool: &'a crate::store::d06_layers::LkiSpillPool,
    /// The LKI spill entries (06, D-ARCH1).
    pub lki_spill: &'a [crate::store::d06_layers::LkiSpill],
    /// The targets pool (05, `StackWord`).
    pub targets: &'a [ObjRef],
    /// The targets pool free mask (set = free).
    pub targets_free: &'a [u32],
    /// The choice pool (05).
    pub choices: &'a [u32],
    /// The choice pool free mask (set = free).
    pub choices_free: &'a [u32],
    /// The linked-ability records (05, CR 607).
    pub links: &'a [crate::store::d05_cast_resolve::LinkedAbilityRecord],
    /// The linked-ability free mask (set = free).
    pub links_free: &'a [u32],
    /// The stickers on objects (15, CR 123.3).
    pub stickers: &'a [crate::store::d15_everything_in::Sticker],
    /// The sticker free mask (set = free).
    pub stickers_free: &'a [u32],
    /// The patch pool (11, CR 707.9b).
    pub patches: &'a [crate::store::d11_copy_faces::Patch],
    /// The patch pool free mask (set = free).
    pub patches_free: &'a [u32],
    /// The piles of merged and melded permanents (11, CR 731).
    pub piles: &'a [crate::store::d11_copy_faces::Pile],
    /// The pile pool free mask (set = free).
    pub piles_free: &'a [u32],
    /// This-turn tallies per seat.
    pub history: &'a [[u16; 64]],
    /// The control header and decision record.
    pub control: &'a Control,
    /// The turn plan (04).
    pub turn_plan: &'a TurnPlan,
    /// The frame byte stack (04, D7).
    pub frames: &'a [u8],
    /// The combat header (10).
    pub combat: &'a [u8],
    /// The combatant rows (10).
    pub combatants: &'a [crate::store::d10_combat::Combatant],
    /// The block pairs (10).
    pub block_pairs: &'a [crate::store::d10_combat::BlockPair],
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
            stickers,
            stickers_free,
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
            stickers,
            stickers_free,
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
            const SLOTS: usize = crate::store::$m::S;
            #[inline(always)]
            fn is_pile_leave(&mut self, ev: &Event) -> bool {
                pile::is_pile_leave(&self.slots, crate::store::$m::N, ev)
            }
            #[inline]
            fn regions(&mut self) -> Regions<'_, Self::Marks> {
                self.regions_piles().0
            }
            #[inline]
            fn regions_ref(&self) -> RegionsRef<'_> {
                RegionsRef {
                    n: crate::store::$m::N,
                    slots: &self.slots,
                    free: &self.free,
                    order: &self.order,
                    zones: &self.zones,
                    index: &crate::store::$m::ZONE_HEADER_IDX,
                    header: &self.header,
                    seats: &self.seats,
                    seat_facts: &self.seat_facts,
                    facts: &self.facts,
                    counter_spill: &self.counter_spill,
                    cmd_damage: self.cmd_damage.as_flattened(),
                    counter_free: &self.counter_free,
                    locked: self.locked.as_flattened(),
                    ce: &self.ce,
                    ce_free: &self.ce_free,
                    locked_free: &self.locked_free,
                    shields: &self.shields,
                    shields_free: &self.shields_free,
                    pending: &self.pending,
                    pending_free: &self.pending_free,
                    delayed: &self.delayed,
                    delayed_free: &self.delayed_free,
                    trig_records: &self.trig_records,
                    trig_free: &self.trig_free,
                    lki: &self.lki,
                    lki_free: &self.lki_free,
                    lki_spill_pool: &self.lki_spill_pool,
                    lki_spill: &self.lki_spill,
                    targets: &self.targets,
                    targets_free: &self.targets_free,
                    choices: &self.choices,
                    choices_free: &self.choices_free,
                    links: &self.links,
                    links_free: &self.links_free,
                    stickers: &self.stickers,
                    stickers_free: &self.stickers_free,
                    patches: &self.patches,
                    patches_free: &self.patches_free,
                    piles: &self.piles,
                    piles_free: &self.piles_free,
                    history: &self.history,
                    control: &self.control,
                    turn_plan: &self.turn_plan,
                    frames: &self.frames,
                    combat: &self.combat,
                    combatants: &self.combatants,
                    block_pairs: &self.block_pairs,
                }
            }
            #[inline]
            fn regions_piles(&mut self) -> (Regions<'_, Self::Marks>, pile::PilePool<'_>) {
                let r = Regions {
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
                    stickers: &mut self.stickers,
                    stickers_free: &mut self.stickers_free,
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
                };
                (r, (&mut self.piles, &mut self.piles_free))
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
layout!(n2);
layout!(n4);
layout!(n8);

/// Splits the mark buffer out of `r`: the buffer, and the same regions over
/// a stand-in buffer (`stub`) that `Restore` never reads.
#[inline]
pub(super) fn split_marks<'x, B: ?Sized>(
    r: &'x mut Regions<'_, B>,
    stub: &'x mut (),
) -> (&'x mut B, Regions<'x, ()>) {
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
        stickers,
        stickers_free,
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
        stickers,
        stickers_free,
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
