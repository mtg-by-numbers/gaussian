//! `TriggerPut` fold and its cause constants (`08-triggers.md` "Placement",
//! "LKI held on the stack", "Event words"; CR 603.3, 603.3d, D17).

use super::lki::lki_ref;
use super::*;
use crate::event::push_ability::{ACTIVATED, LKI_MASK};

/// Put on the stack (CR 603.3).
pub const PUT: u8 = 0;
/// Removed unplaced (CR 603.3d, 725.1a, 800.4d).
pub const DROP: u8 = 1;
/// Still waiting: `b` more objects of its event, which came in several batches, are in row `c`'s amount (CR 603.2c).
pub const MORE: u8 = 2;

/// The bit of [`Pending::reserve`] (`flags2`, `08-pending.toml`) that says that the last entry of the
/// run at `group_at` is the event's other object, not a member of the group.
const OTHER: u16 = 1 << 8;
/// The next bit of `flags2`: the last entry of the run is the object that gave the ability (CR
/// 113.10, 201.5a), behind the event's other object when it has both.
const GIVER: u16 = 1 << 9;

/// The parts of a pending row's `reserve` (`08-pending.toml`). These alone read and write it.
impl Pending {
    /// The event's player subject, seat + 1, 0 none (D-M5).
    pub const fn event_seat(&self) -> u8 {
        (self.reserve & 0x0F) as u8
    }

    /// Sets [`Self::event_seat`].
    pub const fn set_event_seat(&mut self, v: u8) {
        self.reserve = self.reserve & !0x0F | (v & 0x0F) as u16;
    }

    /// The defending player the trigger names, seat + 1, 0 none (CR 508.5).
    pub const fn defending(&self) -> u8 {
        (self.reserve >> 4 & 0x0F) as u8
    }

    /// Sets [`Self::defending`].
    pub const fn set_defending(&mut self, v: u8) {
        self.reserve = self.reserve & !0xF0 | ((v & 0x0F) as u16) << 4;
    }

    /// Whether the last entry of the run at `group_at` is the event's other object.
    pub const fn has_other(&self) -> bool {
        self.reserve & OTHER != 0
    }

    /// Says that the last entry of the staged group is the event's other object.
    pub const fn set_other(&mut self) {
        self.reserve |= OTHER;
    }

    /// Whether the last entry of the run at `group_at` is the object that gave the ability.
    pub const fn has_giver(&self) -> bool {
        self.reserve & GIVER != 0
    }

    /// Says that the last entry of the staged group is the object that gave the ability.
    pub const fn set_giver(&mut self) {
        self.reserve |= GIVER;
    }

    /// The bits of the group word on the stack that say what the run ends with.
    pub(super) const fn ends(&self) -> u32 {
        let other = if self.has_other() { GROUP_OTHER_BIT } else { 0 };
        let giver = if self.has_giver() { GROUP_GIVER_BIT } else { 0 };
        other | giver
    }

    /// The run word of the event group's members, without the event's other object and the giver;
    /// 0 for none.
    pub const fn members_at(&self) -> u16 {
        members_of(self.group_at, self.ends())
    }

    /// Whether the put names a player in the facts word: the event's, with no subject LKI
    /// row (D-M5).
    const fn names_seat(&self) -> bool {
        self.subject_lki == NO_LKI && self.event_seat() != 0
    }

    /// The bits the put writes into the stack object's facts word (`REF_SEAT`,
    /// `ATTACKED_SEAT`), 0 for none.
    const fn put_facts(&self) -> u64 {
        use crate::facts::{ATTACKED_SEAT, REF_SEAT, put};
        let seat = if self.names_seat() {
            self.event_seat()
        } else {
            0
        };
        put(
            put(0, REF_SEAT, seat as u64),
            ATTACKED_SEAT,
            self.defending() as u64,
        )
    }
}

/// The facts bits a put writes, which a stack object that was put once may hold.
const PUT_FACTS: u64 = crate::facts::REF_SEAT.mask() | crate::facts::ATTACKED_SEAT.mask();

impl<B: MarkOps> Regions<'_, B> {
    /// The checks and saves of a put that names its stack object `ev.a`
    /// (see [`Self::fold_trigger_put`]): the object's slot index.
    fn put_held_save(&mut self, p: &Pending, ev: &Event) -> Result<usize, EmitError> {
        let bad = EmitError::BadOperand(K::TriggerPut);
        let si = self.live(ev.a)?;
        // An activated ability's object holds no LKI references (D17).
        // One that already holds LKI, or names a player (its facts word,
        // D-ARCH1, D-M5, CR 508.5), or that a first put already filled
        // from a batch trigger (`choice_at`, CR 603.2c) or an amount-only
        // one (`counters_1`, "Event words", 08) was put once.
        if self.ability_lki(si) != [NO_LKI; 2]
            || self.slots.get(si).is_none_or(|x| {
                x.stack_source == 0
                    || x.cast_flags & ACTIVATED != 0
                    || x.choice_at != 0
                    || x.counters_1 != 0
            })
            || self.facts.get(si).is_some_and(|w| w & PUT_FACTS != 0)
        {
            return Err(bad);
        }
        if p.put_facts() != 0 {
            self.save_facts(si, ev.batch)?;
        }
        self.save_slot(si, slot_at::CAST_X, 2, ev.batch)?;
        self.save_slot(si, slot_at::CAST_FLAGS, 2, ev.batch)?;
        if p.amount != 0 {
            self.save_slot(si, slot_at::COUNTERS_1, 4, ev.batch)?;
        }
        Ok(si)
    }

    /// `TriggerPut` (CR 603.3, 603.3d). With [`MORE`] the row waits on, and its amount grows.
    pub(in crate::event::emit) fn fold_trigger_waits(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        if ev.cause != MORE {
            return self.fold_trigger_put(ev);
        }
        let bad = EmitError::BadOperand(K::TriggerPut);
        let row = ev.c() as usize;
        let used = !is_free(self.pending_free, row);
        let p = self.pending.get(row).copied().filter(|_| used).ok_or(bad)?;
        let (at, old) = (Pending::SIZE * row, pending_to_bytes(&p));
        self.save_row::<{ region::PENDING }, _>(target::PENDING, at, &old, ev.batch)?;
        if let Some(x) = self.pending.get_mut(row) {
            let more = u16::try_from(ev.b).unwrap_or(u16::MAX);
            x.amount = p.amount.saturating_add(more);
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `TriggerPut` with [`PUT`] or [`DROP`]: the row goes.
    fn fold_trigger_put(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::TriggerPut);
        let row = ev.c() as usize;
        if row >= self.pending.len() || is_free(self.pending_free, row) || ev.cause > DROP {
            return Err(bad);
        }
        let p = self.pending.get(row).copied().ok_or(bad)?;
        self.save_row::<{ region::PENDING }, _>(
            target::PENDING,
            Pending::SIZE * row,
            &pending_to_bytes(&p),
            ev.batch,
        )?;
        self.free_word::<{ region::PENDING }>(target::PENDING_FREE, row / 32, ev.batch)?;
        // A put that names its new stack object (`a`) hands the row's LKI
        // references to it (D17, CR 608.2h); `PopStack` releases them.
        let held = if ev.cause == PUT && ev.a != 0 {
            Some(self.put_held_save(&p, ev)?)
        } else {
            None
        };
        // Each LKI field holds one reference, the same row twice included.
        let group_plan = if p.group_at != 0 {
            Some(self.trigger_put_group_save(&p, held, ev.batch)?)
        } else {
            None
        };
        let two = p.source_lki != p.subject_lki;
        let n = if two { 1 } else { 2 };
        if held.is_none() && group_plan.is_none() {
            let p0 = self.lki_patch_drop(p.subject_lki, n);
            let p1 = if two {
                self.lki_patch_drop(p.source_lki, 1)
            } else {
                0
            };
            self.patch_drops_save(&[p0, p1], K::TriggerPut, ev.batch)?;
            self.lki_release_save(p.subject_lki, n, ev.batch)?;
            if two {
                self.lki_release_save(p.source_lki, 1, ev.batch)?;
            }
        }
        let drop = p.flags & pflag::STATE != 0
            && ev.cause == DROP
            && !self.state_elsewhere(p.source, p.ability, Some(row), None);
        let mark = if drop {
            self.mark_save(p.source, p.ability, false, ev.batch)?
        } else {
            None
        };
        // The player the event named rides in `REF_SEAT` (seat + 1, D-ARCH1),
        // so `cast_x` is always an LKI reference on a triggered ability; the
        // defending player it names in `ATTACKED_SEAT` (CR 508.5).
        let facts = p.put_facts();
        let word = held.filter(|_| facts != 0);
        if let Some(w) = word.and_then(|si| self.facts.get_mut(si)) {
            *w |= facts;
        }
        if let Some(x) = held.and_then(|si| self.slots.get_mut(si)) {
            x.cast_x = lki_ref(p.subject_lki);
            x.cast_flags = (x.cast_flags & !LKI_MASK) | (lki_ref(p.source_lki) & LKI_MASK);
            // The event's amount rides in `counters[1]` bits 0 to 15 ("Event
            // words", 08): no counter is ever put on an ability (CR 122.1).
            if p.amount != 0 {
                x.counters_1 = u32::from(p.amount);
            }
        } else if group_plan.is_none() {
            self.lki_release_put(p.subject_lki, n);
            if two {
                self.lki_release_put(p.source_lki, 1);
            }
        }
        if let Some(gp) = group_plan {
            self.trigger_put_group_put(held, gp);
        }
        self.mark_put(mark, p.source, p.ability, false);
        self.set_bit(region::PENDING, target::PENDING_FREE, row, true);
        if let Some(x) = self.pending.get_mut(row) {
            *x = Pending::ZERO;
        }
        // The stack object's slot was written (its LKI references).
        Ok((
            ObjRef::NONE,
            Touched {
                slot: held.and_then(|s| u16::try_from(s).ok()),
                marks: word.is_some(),
                ..Touched::default()
            },
        ))
    }
}
