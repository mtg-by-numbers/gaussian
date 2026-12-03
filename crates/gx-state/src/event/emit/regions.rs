//! The `Regions` type-erasing view and the per-layout `EmitStore` impls
//! (a pure move out of `mod.rs`, which sits at its size cap).

use super::marks::STUB_BYTES;
use super::*;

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
            targets,
            targets_free,
            choices,
            choices_free,
            links,
            links_free,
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
            targets,
            targets_free,
            choices,
            choices_free,
            links,
            links_free,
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
                    targets: &mut self.targets,
                    targets_free: &mut self.targets_free,
                    choices: &mut self.choices,
                    choices_free: &mut self.choices_free,
                    links: &mut self.links,
                    links_free: &mut self.links_free,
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
        targets,
        targets_free,
        choices,
        choices_free,
        links,
        links_free,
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
        targets,
        targets_free,
        choices,
        choices_free,
        links,
        links_free,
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
