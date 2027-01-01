//! Left rows: whom a creature was attacking before it left combat (CR 508.5, 506.4).
//!
//! The row of an attacker that leaves combat goes, but the player it was attacking last is still
//! its defending player. A left row says so: `declared_target` is the creature as it was in combat
//! and `defending` that player's seat plus 1; every other field is 0, `obj` too, so that no reader
//! of the combat table takes it for a combatant.
//!
//! Left rows stand at the END of the table, the oldest last, and combatants grow from its start:
//! the count in the combat header is that of the combatants alone. Where both ends meet, a
//! combatant takes the place of the oldest left row, so the table holds as many combatants as it
//! would without them. A creature has at most one. They go when the combat phase ends, and with
//! the attacking or the defending player who leaves the game (CR 800.4a).

use super::*;

/// Whether `c` is a left row.
const fn is_left(c: &Combatant) -> bool {
    c.obj == 0 && c.defending != 0
}

/// The number of left rows of the combat table `rows`.
pub fn left_rows(rows: &[Combatant]) -> usize {
    rows.iter().rev().take_while(|c| is_left(c)).count()
}

/// The player creature `o` was attacking before it left this combat, seat + 1; 0 for none.
pub fn left_defending(rows: &[Combatant], o: u32) -> u8 {
    let mut left = rows.iter().rev().take_while(|c| is_left(c));
    left.find(|c| c.declared_target == o)
        .map_or(0, |c| c.defending)
}

/// A combatant that leaves combat: its row, whether it was an attacked planeswalker (not a
/// battle, CR 702.19e), and the left row it gets.
#[derive(Clone, Copy)]
pub(in super::super) struct Leaves {
    pub(super) row: usize,
    pub(super) removed_pw: bool,
    left: Option<(Combatant, Place)>,
}

/// Where the left row of a creature that leaves combat goes.
#[derive(Clone, Copy)]
enum Place {
    /// Into this row: a free one, or the one the creature has.
    At(usize),
    /// Into the first of the last `n` rows, once the oldest is gone.
    Oldest(usize),
}

impl Leaves {
    /// With no left row.
    pub(super) const fn plain(row: usize, removed_pw: bool) -> Self {
        Self {
            row,
            removed_pw,
            left: None,
        }
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// The left row of the combatant in `row` as it leaves combat, and its place; `None` for one
    /// that attacks nobody, for one that is still being declared (CR 508.1k), and with no
    /// room. `clear`: it is the last combatant.
    fn left_of(&self, row: usize, clear: bool) -> Option<(Combatant, Place)> {
        let c = self.combatants.get(row)?;
        if c.flags & role::MASK != role::ATTACKER || c.defending == 0 {
            return None;
        }
        if unpaid::declares_attackers(self.control, self.frames)
            || self.of_departed(c.defending, self.header.seat_fields[header_at::LEFT])
        {
            return None;
        }
        let new = Combatant {
            declared_target: c.obj,
            defending: c.defending,
            ..Combatant::ZERO
        };
        let (len, n) = (self.combatants.len(), left_rows(self.combatants));
        let has = |x: &Combatant| x.declared_target == new.declared_target;
        let own = self.combatants.get(len - n..)?.iter().position(has);
        let live = if clear { 0 } else { self.n_rows() };
        let place = match own {
            Some(i) => Place::At(len - n + i),
            None if live < len - n => Place::At(len - n - 1),
            None if n != 0 => Place::Oldest(n),
            None => return None,
        };
        Some((new, place))
    }

    /// Whether a seat of the mask `gone` attacks or is the player `defending` (seat + 1).
    fn of_departed(&self, defending: u8, gone: u8) -> bool {
        let attacks = self.combat.get(at::ATTACKING_SEAT).copied();
        [attacks, defending.checked_sub(1)]
            .into_iter()
            .flatten()
            .any(|s| s < 8 && gone & (1 << s) != 0)
    }

    /// Journals the left row that the combatant in `row` gets and [`Self::left_put`] writes.
    pub(super) fn left_save(
        &mut self,
        row: usize,
        clear: bool,
        removed_pw: bool,
        ev: u16,
    ) -> Result<Leaves, EmitError> {
        let left = self.left_of(row, clear);
        match left {
            None => {}
            Some((_, Place::At(i))) => self.save_combatant(i, ev)?,
            Some((_, Place::Oldest(n))) => self.save_last(n, ev)?,
        }
        Ok(Leaves {
            row,
            removed_pw,
            left,
        })
    }

    /// Writes the left row of a combatant whose own is cleared.
    pub(super) fn left_put(&mut self, l: Leaves) {
        let Some((new, place)) = l.left else {
            return;
        };
        let at = match place {
            Place::At(i) => i,
            Place::Oldest(n) => self.drop_oldest(n, 1),
        };
        self.put_row(at, new);
    }

    /// Journals the last `n` rows.
    fn save_last(&mut self, n: usize, ev: u16) -> Result<(), EmitError> {
        let len = self.combatants.len();
        (len.saturating_sub(n)..len).try_for_each(|i| self.save_combatant(i, ev))
    }

    /// Takes the `k` oldest of the `n` left rows away; the index of the first row that is free
    /// then.
    fn drop_oldest(&mut self, n: usize, k: usize) -> usize {
        let first = self.combatants.len() - n;
        if let Some(left) = self.combatants.get_mut(first..) {
            left.rotate_right(k);
            left.iter_mut().take(k).for_each(|c| *c = Combatant::ZERO);
        }
        first
    }

    /// The left rows, and how many of them stand below row `end`, where combatants will.
    #[inline]
    fn left_below(&self, end: usize) -> Option<(usize, usize)> {
        let last = self.combatants.get(end.checked_sub(1)?)?;
        is_left(last).then(|| {
            let n = left_rows(self.combatants);
            (n, end + n - self.combatants.len())
        })
    }

    /// Journals what [`Self::room_put`] writes. Costs one compare while the ends do not meet.
    #[inline]
    pub(super) fn room_save(&mut self, end: usize, ev: u16) -> Result<(), EmitError> {
        match self.left_below(end) {
            None => Ok(()),
            Some((n, _)) => self.save_last(n, ev),
        }
    }

    /// Makes the rows below `end` free of left rows: the oldest go.
    #[inline]
    pub(super) fn room_put(&mut self, end: usize) {
        if let Some((n, k)) = self.left_below(end) {
            self.drop_oldest(n, k);
        }
    }

    /// Takes every left row away: the combat phase ends (CR 511.3).
    pub(super) fn left_end(&mut self, ev: u16) -> Result<(), EmitError> {
        let n = left_rows(self.combatants);
        self.save_last(n, ev)?;
        self.combatants
            .iter_mut()
            .rev()
            .take(n)
            .for_each(|c| *c = Combatant::ZERO);
        Ok(())
    }

    /// Journals what [`Self::left_departs`] writes.
    pub(in super::super) fn left_departs_save(&mut self, ev: u16) -> Result<(), EmitError> {
        self.save_last(left_rows(self.combatants), ev)
    }

    /// Takes the left rows away of the attacks by or on a seat of the mask `gone` (CR 800.4a).
    pub(in super::super) fn left_departs(&mut self, gone: u8) {
        let len = self.combatants.len();
        let mut to = len;
        for i in (len - left_rows(self.combatants)..len).rev() {
            let Some(c) = self.combatants.get(i).copied() else {
                return;
            };
            self.put_row(i, Combatant::ZERO);
            if !self.of_departed(c.defending, gone) {
                to -= 1;
                self.put_row(to, c);
            }
        }
    }
}
