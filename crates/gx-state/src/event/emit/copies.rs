//! The `CopyStack` fold (11 "Copying a spell"; CR 707.10): a copy of a
//! spell or ability on the stack is a new object in a free slot, put on top
//! of the stack, with the original's card, face, cast-as mode, X, cast
//! flags, routine, source (707.10b), mode word, divided shares and targets
//! (707.10). It is not cast: no `CastCommitted` follows it, so nothing that
//! counts casts sees it. Its `base` is the original's copiable values and
//! its status has `COPY`, so it ceases to exist off the stack (704.5e).
//!
//! A copy of a triggered ability names the same LKI rows as its original
//! (`cast_x` and the `cast_flags` low bits, D17) and holds its own
//! reference to each, so either leaving the stack keeps the rows for the
//! other.
//!
//! Every check and every save comes before the first write (all or
//! nothing, as `StackWord`).
//!
//! Cost: one fold per copy, plus one save and one write per target and
//! choice entry, and per LKI row of a copied triggered ability; nothing
//! runs in a game that copies nothing.

use super::*;
use crate::store::d06_layers::ChEntry;

/// `CopyStack.cause` values.
pub mod copy_cause {
    /// The original has left the stack: `c` is the LKI row that holds its
    /// image (`SPELL` entries, CR 608.2h) and `b` the object it was.
    pub const HELD: u8 = 1;
}

/// `CopyStack.c`: bits 0 to 15 the LKI row of an original that left the stack ([`copy_cause::HELD`]), bits 16 to
/// 23 the 1-based patch the copy holds in place of its original's (its exceptions, CR 707.9; 0: none).
pub mod copy_c {
    use crate::event::emit::patch::MAX_PATCHES;

    const _: () = assert!(MAX_PATCHES <= u8::MAX as usize);
    const _: () = assert!(crate::store::n8::LKI_ROWS <= u16::MAX as usize + 1);

    /// `c` with patch `patch` beside its row.
    pub const fn with_patch(c: u32, patch: u8) -> u32 {
        c | (patch as u32) << 16
    }

    /// The LKI row.
    pub const fn row(c: u32) -> usize {
        (c & 0xFFFF) as usize
    }

    /// The patch.
    pub const fn patch(c: u32) -> u8 {
        (c >> 16) as u8
    }
}

/// The fields a copy takes from its original.
#[derive(Clone, Copy)]
struct Original {
    card: u16,
    face: u8,
    cast_as: u8,
    cast_x: u16,
    cast_flags: u16,
    /// An activated ability's held row of the object its cost named (`pile`).
    paid: u16,
    /// A triggered ability's event amount (`counters[1]`, 08 "Event words").
    amount: u32,
    stack_source: u32,
    stack_ability: u16,
    base: u32,
    targets: Option<(usize, usize)>,
    choices: Option<(usize, usize)>,
    /// The words of an original that left the stack, which the runs above
    /// read instead of the store's pools.
    image: Option<triggers::SpellImage>,
    /// The facts word an original that left the stack had (D-ARCH1).
    facts: u64,
}

impl Original {
    /// The same spell face down with profile `down`: its copy has the profile's characteristics
    /// alone, is face up, and names no card (CR 707.2, 708.2, 708.5).
    fn face_down(self, down: u8) -> Original {
        let face = PROFILE | down;
        Original {
            card: 0,
            face,
            cast_as: 0,
            base: u32::from(face) << 16,
            ..self
        }
    }
}

/// The face byte's bit that names a face-down profile (`gx-view`'s `copy_val::PROFILE`).
const PROFILE: u8 = 0x80;

impl<B: MarkOps> Regions<'_, B> {
    /// `CopyStack` (CR 707.10): slot `a` (free) becomes a copy of stack
    /// object `b`, controlled and owned by `seat`, on top of the stack.
    pub(super) fn fold_copy_stack(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::CopyStack;
        let s = self.seat(ev, k)?;
        let si = ObjRef::from_u32(ev.a).slot as usize;
        let stack = zone::stack(self.n);
        let held = ev.cause & copy_cause::HELD != 0;
        // CR 608.2h: a spell that left the stack is copied as it last was.
        let (src, o) = if held {
            (None, self.original_held(copy_c::row(ev.c())))
        } else {
            let src = self.live(ev.b)?;
            (Some(src), self.original(src, stack))
        };
        let mut o = o.ok_or(EmitError::BadOperand(k))?;
        // CR 707.9: the exceptions are copiable values of the copy, over the original's in the patch chain.
        if copy_c::patch(ev.c()) != 0 {
            o.base = o.base & 0x00FF_FFFF | u32::from(copy_c::patch(ev.c())) << 24;
        }
        if si >= self.slots.len() || Some(si) == src {
            return Err(EmitError::BadOperand(k));
        }
        let group = src.and_then(|x| triggers::ability_group_whole(self.slots, self.choices, x));
        let group_off =
            src.and_then(|x| triggers::ability_group_word_offset(self.slots, self.choices, x));
        let lone = src
            .and_then(|x| self.slots.get(x))
            .and_then(|sl| triggers::lone_group_word(sl.choice_at));
        let lki = match src {
            Some(x) => self.copy_lki_deltas(x, group)?,
            None => self.held_lki_deltas(&o)?,
        };
        let plan = self.plan_move(si as u16, zone::NONE, stack, Pos::Top)?;
        self.journal_move(&plan, ev.batch)?;
        // CR 707.10: a copy keeps the choices made casting the original, the
        // carried bits of its facts word (D-ARCH1, 01 "Facts word").
        let facts = match src {
            Some(x) => self.facts_copy_save(si, x, ev.batch)?,
            None => self.facts_copy_word_save(si, o.facts, ev.batch)?,
        };
        // The copy's runs: found and journalled before any write.
        let targets = match o.targets {
            Some((first, n)) => {
                let at = self.find_run(n)?;
                self.save_free_words(at, at + n, ev.batch)?;
                for i in at..at + n {
                    self.save_word(pool::TARGETS, i, ev.batch)?;
                }
                Some((first, at, n))
            }
            None => None,
        };
        let group_run = match group.and_then(|(at, _)| stack_word::run(at)) {
            Some((first, n)) => {
                let skip = targets.map(|(_, at, tn)| (at, at + tn));
                let at = self.find_run_skip(n, skip)?;
                self.save_free_words(at, at + n, ev.batch)?;
                for i in at..at + n {
                    self.save_word(pool::TARGETS, i, ev.batch)?;
                }
                Some((first, at, n))
            }
            None => None,
        };
        let choices = match o.choices {
            Some((first, n)) => {
                let at = self.choice_find_run(n)?;
                self.choice_save_free(at, at + n, ev.batch)?;
                for i in at..at + n {
                    self.save_word(pool::CHOICES, i, ev.batch)?;
                }
                Some((first, at, n))
            }
            None => None,
        };
        self.copy_lki_save(&lki, o.base, ev.batch)?;
        let r = self.apply_plan(&plan)?;
        self.copy_runs(si, targets, choices, o.image.as_ref());
        if o.stack_source == 0 {
            self.uncast_fact(choices);
        }
        if let Some(run) = group_run {
            self.copy_group_run(si, run, choices.map(|(_, at, _)| at), group_off, lone);
        }
        self.copy_lki_put(&lki, o.base);
        self.facts_copy_put(si, facts);
        let ctl = src.map_or(s as u8, |x| self.copy_controller(x, s as u8));
        self.copy_fields(si, &o, ctl, s as u8, held)?;
        Ok((
            r,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// Copies the event group's `targets` entries into `at..at + n` and updates the copy's
    /// group word in `choices` or directly in `choice_at` for a lone event object (#6576).
    fn copy_group_run(
        &mut self,
        si: usize,
        (from, at, n): (usize, usize, usize),
        choices_at: Option<usize>,
        group_off: Option<usize>,
        lone: Option<u32>,
    ) {
        for i in 0..n {
            let v = self.targets.get(from + i).copied().unwrap_or(ObjRef::NONE);
            if let Some(t) = self.targets.get_mut(at + i) {
                *t = v;
            }
            self.put_free(at + i, false);
        }
        if let (Some(ch_at), Some(off)) = (choices_at, group_off)
            && let Some(w) = self.choices.get_mut(ch_at + off)
        {
            // The original's word with its flags; only the run is the copy's own.
            *w = *w & !triggers::GROUP_AT | u32::from(stack_word::at(at, n));
        }
        // A lone event object's word is the copy's `choice_at` itself (#6576).
        if let Some(word) = lone
            && let Some(sl) = self.slots.get_mut(si)
        {
            let word = word & !triggers::GROUP_AT | u32::from(stack_word::at(at, n));
            sl.choice_at = triggers::lone_choice_at(word).unwrap_or(0);
        }
    }

    /// Sets the fields slot `si` takes from `o` as a copy controlled by `ctl`
    /// and owned by `seat` (CR 707.10, 608.2h).
    fn copy_fields(
        &mut self,
        si: usize,
        o: &Original,
        ctl: u8,
        seat: u8,
        held: bool,
    ) -> Result<(), EmitError> {
        let sl = self
            .slots
            .get_mut(si)
            .ok_or(EmitError::BadOperand(K::CopyStack))?;
        sl.card = o.card;
        sl.face = match crate::mutant::on("copy-spell-face-dropped") {
            true => 0,
            false => o.face,
        };
        sl.cast_as = o.cast_as;
        // Engine point: a copy of a spell that left the stack loses its X.
        sl.cast_x = match held && crate::mutant::on("departed-spell-loses-x") {
            true => 0,
            false => o.cast_x,
        };
        sl.cast_flags = o.cast_flags;
        sl.pile = o.paid;
        // CR 707.10: a copy of a triggered ability has the original's event.
        if o.stack_source != 0 {
            sl.counters_1 = o.amount;
        }
        // Engine point: the copy of an ability names no source of its own.
        sl.stack_source = match crate::mutant::on("copied-ability-source-dropped") {
            true => 0,
            false => o.stack_source,
        };
        sl.stack_ability = o.stack_ability;
        sl.base = o.base;
        sl.status |= status::COPY;
        sl.set_owner(seat);
        sl.set_controller(ctl);
        Ok(())
    }

    /// Whether the original of `CopyStack` `ev` is still there to copy: a
    /// live stack object, or the LKI row with the image of one that left it
    /// (CR 608.2h).
    pub(super) fn copy_resolves(&self, ev: &Event) -> bool {
        if ev.cause & copy_cause::HELD == 0 {
            return self.live(ev.b).is_ok();
        }
        self.lki_used(copy_c::row(ev.c()))
            .is_some_and(|l| triggers::lki_row_spell(l, self.lki_spill).is_some())
    }

    /// The controller of a copy seat `seat` puts on the stack: that seat
    /// (CR 112.2), whoever controls the original `src`.
    fn copy_controller(&self, src: usize, seat: u8) -> u8 {
        match crate::mutant::on("copy-keeps-original-controller") {
            true => self.slots.get(src).map_or(seat, |o| o.controller()),
            false => seat,
        }
    }

    /// What a copy of stack object `src` takes, or none when `src` is not
    /// on the stack.
    fn original(&self, src: usize, stack: u8) -> Option<Original> {
        let s = self.slots.get(src).filter(|s| s.zone == stack)?;
        // CR 707.10: the copiable values of a token or copy are its base;
        // of a card, its card and face (the CopyVal layout: card 16 | face 8).
        let base = if s.status & status::CARRIED != 0 {
            s.base
        } else {
            u32::from(s.card) | u32::from(s.face) << 16
        };
        let o = Original {
            card: s.card,
            face: s.face,
            cast_as: s.cast_as,
            cast_x: s.cast_x,
            cast_flags: s.cast_flags,
            paid: s.pile,
            amount: s.counters_1,
            stack_source: s.stack_source,
            stack_ability: s.stack_ability,
            base,
            targets: stack_word::run(s.targets_at),
            choices: stack_word::run(s.choice_at),
            image: None,
            facts: 0,
        };
        // Engine point (CR 707.2, 708.2): wrong, a copy of a face-down spell is the card itself.
        let down = s.status & status::FACE_DOWN != 0
            && !crate::mutant::on("face-down-spell-copied-as-its-card");
        Some(if down { o.face_down(s.down) } else { o })
    }

    /// What a copy of the spell LKI row `row` holds takes (CR 608.2h,
    /// 707.10): its card, face and patch from the row's copied
    /// characteristics, the rest from its `SPELL` image. None when the row is
    /// not in use or holds no image.
    fn original_held(&self, row: usize) -> Option<Original> {
        let l = self.lki_used(row)?;
        let img = triggers::lki_row_spell(l, self.lki_spill)?;
        let at = core::mem::offset_of!(ChEntry, copy);
        let base = u32::from_le_bytes(l.chars_copy.get(at..at + 4)?.try_into().ok()?);
        let runs = |n: usize| (n != 0).then_some((0, n));
        // Engine point (CR 113.7a, 608.2h): wrong, the copy of an ability that left has no source.
        let extra = triggers::lki_row_ability(l, self.lki_spill);
        let ability =
            extra.filter(|a| a.source != 0 && !crate::mutant::on("ability-image-without-source"));
        let face = (base >> 16) as u8;
        let o = Original {
            card: base as u16,
            face,
            cast_as: img.cast_as,
            cast_x: img.cast_x,
            cast_flags: img.cast_flags,
            // Engine point (CR 608.2h): wrong, what the ability or spell's cost paid is not known to its copy.
            paid: extra
                .filter(|_| !crate::mutant::on("ability-image-without-paid-object"))
                .map_or(0, |a| a.paid),
            amount: ability.map_or(0, |a| a.amount),
            stack_source: ability.map_or(0, |a| a.source),
            stack_ability: img.routine,
            base,
            targets: runs(img.targets().len()),
            choices: runs(img.choices().len()),
            image: Some(img),
            facts: triggers::lki_row_facts(l, self.lki_spill).unwrap_or(0),
        };
        let down = face & PROFILE != 0;
        Some(if down {
            o.face_down(face & !PROFILE)
        } else {
            o
        })
    }

    /// CR 707.10, D17: the LKI rows a triggered ability `src` holds, each
    /// with the references the copy takes (two when both fields name one
    /// row, as `TriggerPut` counts). Each must be a row in use with room
    /// for them below the count other holders may reach (`u8::MAX - 1`, as
    /// `DelayedAdd` and `lki_find`): checked before anything is journalled
    /// or written, so a copy past it is refused whole (#501).
    fn copy_lki_deltas(
        &self,
        src: usize,
        group: Option<(u16, bool)>,
    ) -> Result<triggers::LkiDeltas, EmitError> {
        let [a, b] = self.ability_lki(src);
        let mut deltas = triggers::LkiDeltas::EMPTY;
        deltas.push(a, 1);
        deltas.push(b, 1);
        if let Some((group_at, true)) = group {
            self.push_group_lki(group_at, &mut deltas, Some(K::CopyStack))?;
        }
        self.lki_room(&deltas, K::CopyStack)?;
        Ok(deltas)
    }

    /// The rows a copy `o` of an ability or spell that left the stack holds, as the original did
    /// (CR 608.2h, 707.10).
    fn held_lki_deltas(&self, o: &Original) -> Result<triggers::LkiDeltas, EmitError> {
        let mut deltas = triggers::LkiDeltas::EMPTY;
        let mut push = |word: u16| {
            let row = word & crate::event::push_ability::LKI_MASK;
            deltas.push(row.checked_sub(1).unwrap_or(triggers::NO_LKI), 1);
        };
        push(o.paid);
        if o.stack_source != 0 {
            push(o.cast_flags);
        }
        self.lki_room(&deltas, K::CopyStack)?;
        Ok(deltas)
    }

    /// Whether each row of `deltas` is in use and has room for that many more holders.
    pub(super) fn lki_room(&self, deltas: &triggers::LkiDeltas, k: K) -> Result<(), EmitError> {
        for &(row, n) in deltas.slice() {
            let l = self
                .lki_used(usize::from(row))
                .ok_or(EmitError::BadOperand(k))?;
            if u16::from(l.refs) + u16::from(n) > u16::from(u8::MAX - 1) {
                return Err(EmitError::Capacity(CapacityExceeded {
                    what: Capacity::CopyRefs,
                    need: u32::from(n),
                    free: 0,
                }));
            }
        }
        Ok(())
    }

    /// Journals the rows [`Self::copy_lki_deltas`] found and the copied
    /// `base`'s patch, before any write.
    fn copy_lki_save(
        &mut self,
        deltas: &triggers::LkiDeltas,
        base: u32,
        ev: u16,
    ) -> Result<(), EmitError> {
        self.patch_hold_save(patch::copy_val::patch(base), K::CopyStack, ev)?;
        for &(row, _) in deltas.slice() {
            self.lki_save(usize::from(row), false, ev)?;
        }
        Ok(())
    }

    /// The write half of [`Self::copy_lki_save`]: raises each row's `refs`
    /// and the copied `base`'s patch's.
    fn copy_lki_put(&mut self, deltas: &triggers::LkiDeltas, base: u32) {
        self.patch_hold_put(patch::copy_val::patch(base));
        let mut spills = triggers::Spills::EMPTY;
        for &(row, n) in deltas.slice() {
            self.lki_hold(
                usize::from(row),
                false,
                &[0; crate::store::d01_store_identity_zones::Lki::SIZE],
                n,
                None,
                &mut spills,
            );
        }
    }

    /// CR 707.10: the copy of a spell was not cast, so nothing was so as it was cast
    /// ([`stack_word::AS_CAST`]); `choices` is its run. An ability's words are its own. Engine
    /// point `copy-keeps-what-was-so-as-cast` (wrong): it has the original's answer.
    fn uncast_fact(&mut self, choices: Option<(usize, usize, usize)>) {
        let w = choices.and_then(|(_, at, _)| self.choices.get_mut(at));
        if let Some(w) = w.filter(|w| **w & stack_word::AS_CAST != 0)
            && !crate::mutant::on("copy-keeps-what-was-so-as-cast")
        {
            *w = stack_word::AS_CAST | stack_word::NOT_HELD;
        }
    }

    /// The write half: copies each run's entries into the copy's new run
    /// and names it on slot `si`. It cannot fail.
    fn copy_runs(
        &mut self,
        si: usize,
        targets: Option<(usize, usize, usize)>,
        choices: Option<(usize, usize, usize)>,
        image: Option<&triggers::SpellImage>,
    ) {
        if let Some((from, at, n)) = targets {
            for i in 0..n {
                let v = match image {
                    Some(m) => m
                        .targets()
                        .get(i)
                        .map_or(ObjRef::NONE, |&w| ObjRef::from_u32(w)),
                    None => self.targets.get(from + i).copied().unwrap_or(ObjRef::NONE),
                };
                if let Some(t) = self.targets.get_mut(at + i) {
                    *t = v;
                }
                self.put_free(at + i, false);
            }
            self.put_targets_at(si, stack_word::at(at, n));
        }
        if let Some((from, at, n)) = choices {
            for i in 0..n {
                let v = match image {
                    Some(m) => m.choices().get(i).copied().unwrap_or(0),
                    None => self.choices.get(from + i).copied().unwrap_or(0),
                };
                if let Some(w) = self.choices.get_mut(at + i) {
                    *w = v;
                }
                self.choice_put_free(at + i, false);
            }
            if let Some(sl) = self.slots.get_mut(si) {
                sl.choice_at = stack_word::at(at, n);
            }
        }
    }
}
