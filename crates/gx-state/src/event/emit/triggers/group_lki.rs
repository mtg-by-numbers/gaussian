//! `GroupLki` fold (CR 608.2h; D17): snapshots a departing live member of a
//! pending or stack triggered ability's event group into an `Lki` row and swaps
//! its `targets`-pool slot to `ObjRef { slot: lki_row, incarnation: 0 }`. A member of which the group holds
//! an image already, from when it phased out, gives that one up for the new one (CR 608.2h, 702.26d).
//!
//! All validation and journal saves happen before the first store write.

use super::lki::staged_image;
use super::*;

/// `GroupLki.cause` values: which holder owns the event group's `targets` run.
pub mod group_lki_cause {
    /// A live pending trigger row (`Pending.group_at`, named by `ev.c`).
    pub const PENDING: u8 = 0;
    /// A stack triggered ability (`ability_group_word_offset`, named by `ev.b`).
    pub const STACK: u8 = 1;
    /// The image is followed by the departing member's facts word, 4 u16
    /// words (D-ARCH1); a payload without it reads as today.
    pub const FACTS: u8 = 2;
    /// The departing member is a spell that an ability of the holder's
    /// program copies: the row also keeps the spell's X, flags, choices and
    /// targets as they last were (CR 608.2h, 707.10), in `SPELL` entries.
    pub const SPELL: u8 = 4;
    /// The holder reads what the members were attacking: the row keeps it (CR 608.2h;
    /// `spill::attacking`).
    pub const ATTACKED: u8 = 8;
    /// The bits that say what the row keeps, not who holds it.
    pub const KEEPS: u8 = FACTS | SPELL | ATTACKED;
}

/// The LKI write one `GroupLki` makes: the row it holds, whether that row is
/// free, the departing member's facts word (D-ARCH1) and the fold's spill plan.
struct Hold {
    row: usize,
    fresh: bool,
    facts: Option<u64>,
    spills: Spills,
}

/// Resolved holder of an event group targeted by `GroupLki`.
#[derive(Clone, Copy)]
enum GroupHolder {
    Pending {
        row: usize,
        p: Pending,
    },
    Stack {
        choice_pos: usize,
        choice_word: u32,
    },
    /// A stack ability whose `choice_at` names its one entry ([`stack_word::lone`]).
    Lone {
        si: usize,
        word: u32,
    },
}

impl GroupHolder {
    /// Whether an entry of the group may name an image's row.
    fn has_images(self) -> bool {
        match self {
            Self::Pending { p, .. } => p.flags & pflag::GROUP_LKI != 0,
            Self::Stack { choice_word, .. } => choice_word & GROUP_LKI_BIT != 0,
            Self::Lone { word, .. } => word & GROUP_LKI_BIT != 0,
        }
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// The entries of the group at `run` that are of `obj` or, with `images`, of an image of it that a new one
    /// takes the place of ([`image_renewed`]): their places, how many, and that image's row, else [`NO_LKI`].
    fn entries_of(
        &self,
        run: core::ops::Range<usize>,
        images: bool,
        obj: ObjRef,
    ) -> ([usize; stack_word::MAX_RUN], usize, u16) {
        // The members of a group are distinct, so one entry matches.
        let mut places = [0usize; stack_word::MAX_RUN];
        let mut hits = 0usize;
        let mut was = NO_LKI;
        for pos in run {
            let Some(&e) = self.targets.get(pos) else {
                continue;
            };
            let image = images
                && e.incarnation == 0
                && (self.lki_used(usize::from(e.slot)))
                    .is_some_and(|l| image_renewed(self.slots, l, obj));
            if image {
                was = e.slot;
            }
            if image || e == obj {
                if let Some(dst) = places.get_mut(hits) {
                    *dst = pos;
                }
                hits += 1;
            }
        }
        (places, hits, was)
    }

    /// Validates and resolves the holder and its `targets`-pool `(first, count)`
    /// run for `GroupLki`.
    fn group_lki_holder(&self, ev: &Event) -> Result<(GroupHolder, usize, usize), EmitError> {
        let bad = EmitError::BadOperand(K::GroupLki);
        match ev.cause & !group_lki_cause::KEEPS {
            group_lki_cause::PENDING => {
                if ev.b != 0 {
                    return Err(bad);
                }
                let row = ev.c() as usize;
                if row >= self.pending.len() || is_free(self.pending_free, row) {
                    return Err(EmitError::Stale(ev.c()));
                }
                let p = self
                    .pending
                    .get(row)
                    .copied()
                    .ok_or(EmitError::Stale(ev.c()))?;
                let (first, count) = stack_word::run(p.group_at).ok_or(bad)?;
                Ok((GroupHolder::Pending { row, p }, first, count))
            }
            group_lki_cause::STACK => {
                if ev.c() != 0 {
                    return Err(bad);
                }
                let si = self.live(ev.b)?;
                let slot = self
                    .slots
                    .get(si)
                    .filter(|s| s.zone == zone::stack(self.n))
                    .ok_or(bad)?;
                if let Some(word) = lone_group_word(slot.choice_at) {
                    let (group_at, _) = decode_group(word).ok_or(bad)?;
                    let (first, count) = stack_word::run(group_at).ok_or(bad)?;
                    return Ok((GroupHolder::Lone { si, word }, first, count));
                }
                let off = ability_group_word_offset(self.slots, self.choices, si).ok_or(bad)?;
                let (cfirst, _) = stack_word::run(slot.choice_at).ok_or(bad)?;
                let choice_pos = cfirst + off;
                let choice_word = *self.choices.get(choice_pos).ok_or(bad)?;
                let (group_at, _) = decode_group(choice_word).ok_or(bad)?;
                let (first, count) = stack_word::run(group_at).ok_or(bad)?;
                Ok((
                    GroupHolder::Stack {
                        choice_pos,
                        choice_word,
                    },
                    first,
                    count,
                ))
            }
            _ => Err(bad),
        }
    }

    /// Finds an LKI row for `img` with room for `hits` additional references,
    /// falling back to a free row when an existing matching row would exceed
    /// `u8::MAX - 1`.
    pub(super) fn group_lki_alloc(
        &self,
        img: &[u8; Lki::SIZE],
        hits: usize,
    ) -> Result<(usize, bool), EmitError> {
        match self.lki_find(img, None) {
            Some((r, false))
                if self
                    .lki
                    .get(r)
                    .is_some_and(|l| usize::from(l.refs) + hits <= usize::from(u8::MAX - 1)) =>
            {
                Ok((r, false))
            }
            Some((r, true)) => Ok((r, true)),
            _ => lowest_free_but(self.lki_free, self.lki.len(), None)
                .map(|r| (r, true))
                .ok_or(lki_full(1)),
        }
    }

    /// Journals every store byte [`Self::group_lki_write`] modifies.
    fn group_lki_save(
        &mut self,
        hold: &mut Hold,
        img: &[u8; Lki::SIZE],
        positions: &[usize],
        batch: u16,
        holder: GroupHolder,
    ) -> Result<(), EmitError> {
        self.spills_save(
            &mut hold.spills,
            Some((hold.row, hold.fresh)),
            hold.facts,
            batch,
        )?;
        self.patch_hold_save(
            lki::lki_img_patch_fresh(hold.fresh, img),
            K::GroupLki,
            batch,
        )?;
        self.lki_save(hold.row, hold.fresh, batch)?;
        for &pos in positions {
            self.save_word(pool::TARGETS, pos, batch)?;
        }
        match holder {
            GroupHolder::Pending { row, p } if p.flags & pflag::GROUP_LKI == 0 => {
                self.save_row::<{ region::PENDING }, _>(
                    target::PENDING,
                    Pending::SIZE * row,
                    &pending_to_bytes(&p),
                    batch,
                )
            }
            GroupHolder::Stack {
                choice_pos,
                choice_word,
            } if choice_word & GROUP_LKI_BIT == 0 => {
                self.save_word(pool::CHOICES, choice_pos, batch)
            }
            GroupHolder::Lone { si, word } if word & GROUP_LKI_BIT == 0 => {
                self.save_slot(si, slot_at::CHOICE_AT, 2, batch)
            }
            _ => Ok(()),
        }
    }

    /// Writes the LKI hold, swapped `targets` slots, and holder LKI flag.
    fn group_lki_write(
        &mut self,
        holder: GroupHolder,
        img: &[u8; Lki::SIZE],
        positions: &[usize],
        hold: &mut Hold,
    ) {
        self.lki_hold(
            hold.row,
            hold.fresh,
            img,
            positions.len() as u8,
            hold.facts,
            &mut hold.spills,
        );
        let lki_entry = ObjRef {
            slot: hold.row as u16,
            incarnation: 0,
        };
        for &pos in positions {
            if let Some(t) = self.targets.get_mut(pos) {
                *t = lki_entry;
            }
        }
        match holder {
            GroupHolder::Pending { row, mut p } if p.flags & pflag::GROUP_LKI == 0 => {
                p.flags |= pflag::GROUP_LKI;
                if let Some(x) = self.pending.get_mut(row) {
                    *x = p;
                }
            }
            GroupHolder::Stack {
                choice_pos,
                choice_word,
            } if choice_word & GROUP_LKI_BIT == 0 => {
                if let Some(w) = self.choices.get_mut(choice_pos) {
                    *w = choice_word | GROUP_LKI_BIT;
                }
            }
            GroupHolder::Lone { si, word } if word & GROUP_LKI_BIT == 0 => {
                if let Some(sl) = self.slots.get_mut(si)
                    && let Some(at) = lone_choice_at(word | GROUP_LKI_BIT)
                {
                    sl.choice_at = at;
                }
            }
            _ => {}
        }
    }

    /// `GroupLki` (CR 608.2h; D17): see the module doc. With cause bit
    /// [`group_lki_cause::FACTS`] the image is followed by the member's facts
    /// word (D-ARCH1).
    pub(in crate::event::emit) fn fold_group_lki(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        // The collecting set's images (`set_lki.rs`) share this kind's door.
        if ev.kind == K::SetLki as u8 {
            return self.fold_set_lki(ev, payload);
        }
        let bad = EmitError::BadOperand(K::GroupLki);
        let (img, facts) =
            staged_image(payload, ev.a, ev.cause & group_lki_cause::FACTS != 0).ok_or(bad)?;
        let target_obj = ObjRef::from_u32(lki_from_bytes(&img).old);
        if target_obj.incarnation == 0 {
            return Err(bad);
        }

        let (holder, first, count) = self.group_lki_holder(ev)?;
        let end = first.checked_add(count).ok_or(bad)?;
        if end > self.targets.len() || count > stack_word::MAX_GROUP {
            return Err(bad);
        }

        let (match_pos, hits, was) = self.entries_of(first..end, holder.has_images(), target_obj);
        // The image of an ability in the group owes what its source last was, if this is its source.
        let owed = self.images_awaiting(first..end, target_obj);
        if hits + owed == 0 {
            return Ok((ObjRef::NONE, Touched::default()));
        }

        let (mut row, mut fresh) = self.group_lki_alloc(&img, hits + owed)?;
        if !fresh && !self.keeps_as_it_is(row, target_obj.to_u32(), facts) {
            row = lowest_free_but(self.lki_free, self.lki.len(), None).ok_or(lki_full(1))?;
            fresh = true;
        }
        if !fresh && owed == 0 && row == usize::from(was) {
            return Ok((ObjRef::NONE, Touched::default())); // Nothing about it has changed.
        }
        let mut hold = Hold {
            row,
            fresh,
            facts,
            spills: Spills::EMPTY,
        };
        // The counters it had (CR 608.2h, 122.2), which any holder of this row may read.
        if fresh {
            self.spills_counters(&mut hold.spills, target_obj.to_u32())?;
        }
        if fresh && ev.cause & group_lki_cause::SPELL != 0 {
            self.spills_spell(&mut hold.spills, target_obj.to_u32())?;
        }
        let held = match hold.spills.nspell {
            0 => None,
            _ => Some(self.image_rows_save(target_obj, ev.batch)?),
        };
        let positions = match_pos.get(..hits).unwrap_or(&[]);
        let mut old = LkiDeltas::EMPTY;
        old.push(was, 1);
        self.image_sources_save(first..end, target_obj, &mut old, ev.batch)?;
        self.group_lki_save(&mut hold, &img, positions, ev.batch, holder)?;
        self.lki_deltas_release_save(&old, 0, K::GroupLki, ev.batch)?;
        let asked = (ev, group_lki_cause::ATTACKED);
        let hit = self.attacked_now((row, fresh), asked, target_obj.to_u32())?;
        self.group_lki_write(holder, &img, positions, &mut hold);
        self.image_sources_put(first..end, target_obj, hold.row);
        self.lki_deltas_release_put(&old);
        if let Some(rows) = held {
            self.image_rows_put(&rows);
        }
        self.attacked_put(row, hit);
        Ok((ObjRef::NONE, Touched::default()))
    }
}
