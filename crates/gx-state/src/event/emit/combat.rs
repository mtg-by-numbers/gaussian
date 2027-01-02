//! The `COMBAT` folds (10 "Data", "Read-sets and write-sets"; CR 506.4,
//! 508.1, 509.1): `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`,
//! `ReselectAttack` (508.7a), and the combat part of a `ZoneMove` (its fold
//! clears the mover's row).
//!
//! The combat header is `16 + N` bytes (10-combat-header.toml is its
//! four-seat form). Combatant rows `0..n_combatants` are appended in
//! declaration order; a removed row is all zero (`obj` 0 is never live) and
//! its block pairs get blocker `0xFFFF`, so an attacker stays blocked when
//! its blockers leave (CR 509.1h). When the last live row goes, the table is
//! cleared: both counts and `defending` return to 0. `flags` stays until the
//! combat phase ends, since 508.8 and 510.4 ask what was declared, not what
//! is still in combat: the next combat's
//! `StepBegin` of the beginning of combat step clears it ([`BEGIN_COMBAT`]).
//!
//! An attacker that leaves gets a left row at the table's end ([`left`]).
//!
//! Every fold validates, journals the prior bytes of every header byte, row
//! and pair it writes (region [`region::COMBAT`]: target [`HEADER`], a row
//! index, or [`PAIR`] plus a pair index), then writes (D6).

use super::*;

mod left;
pub(super) use left::Leaves;
pub use left::{left_defending, left_rows};

use crate::store::d10_combat::{BlockPair, CombatHeader, Combatant};

/// The beginning of combat step's id, the `StepBegin` operand (CR 500.1,
/// 507; 04's step ids, `gx-core::control::step::id::BEGIN_COMBAT`).
pub const BEGIN_COMBAT: u32 = 4;

/// Byte offsets in the combat header region (10-combat-header.toml).
pub mod at {
    use super::CombatHeader;
    use core::mem::offset_of;
    /// Combat phases this turn (CR 506.1).
    pub const PHASE_IX: usize = offset_of!(CombatHeader, phase_ix);
    /// The attacking seat.
    pub const ATTACKING_SEAT: usize = offset_of!(CombatHeader, attacking_seat);
    /// Seats defending (CR 506.2), a mask.
    pub const DEFENDING: usize = offset_of!(CombatHeader, defending);
    /// Header flags ([`super::header_flag`]).
    pub const FLAGS: usize = offset_of!(CombatHeader, flags);
    /// Live and removed rows in use.
    pub const N_COMBATANTS: usize = offset_of!(CombatHeader, n_combatants);
    /// Block pairs in use.
    pub const N_PAIRS: usize = offset_of!(CombatHeader, n_pairs);
    /// One seat mask per seat: the seats each seat attacked this turn.
    pub const ATTACKED_SEATS: usize = offset_of!(CombatHeader, attacked_seats);
}

/// Header `flags` bits.
pub mod header_flag {
    /// A creature was declared as an attacker or put onto the battlefield attacking this combat (CR 508.8 reads it).
    pub const ATTACKERS: u8 = 1;
    /// Blockers were declared this combat.
    pub const BLOCKERS: u8 = 2;
    /// The first combat damage step is done (CR 510.4).
    pub const FIRST_STEP: u8 = 4;
}

/// A row's role: the low two bits of its `flags` (10-combatant.toml).
pub mod role {
    /// No role (a free row).
    pub const NONE: u8 = 0;
    /// An attacking creature.
    pub const ATTACKER: u8 = 1;
    /// A blocking creature.
    pub const BLOCKER: u8 = 2;
    /// An attacked planeswalker or battle.
    pub const ATTACKED: u8 = 3;
    /// The role bits.
    pub const MASK: u8 = 3;
}

/// A row's other `flags` bits (10-combatant.toml).
pub mod row_flag {
    /// Blocked (CR 509.1h); stays set when its blockers leave.
    pub const BLOCKED: u8 = 4;
    /// Forced unblocked by an effect.
    pub const FORCED_UNBLOCKED: u8 = 8;
    /// Had to attack (CR 506.7, 508.1d): an effect required it to attack as it was declared.
    pub const HAD_TO: u8 = 16;
    /// Entered attacking or blocking, not declared (CR 508.4, 509.4).
    pub const ENTERED: u8 = 32;
    /// First or double strike as the first damage step began (CR 510.4).
    pub const FS_SNAP: u8 = 64;
    /// Was attacking a planeswalker that left combat (CR 506.4c, 702.19e); cleared on reselect.
    pub const REMOVED_PW: u8 = 128;
}

/// Sentinel [`Combatant::target`] when the attacked planeswalker or battle left combat (CR 506.4c):
/// never a seat index and never a live [`ObjRef`].
pub const NO_TARGET: u32 = u32::MAX;

/// Journal target of the combat header.
pub const HEADER: u16 = 0xFFFF;
/// Journal target bit of a block pair (the low bits are its index).
pub const PAIR: u16 = 0x8000;
/// A removed pair's blocker.
const NO_ROW: u16 = 0xFFFF;
/// `DeclareAttacker` and `DeclareBlocker` `flags` bit 0: entered, not declared.
const ENTERED: u8 = 1;
/// `DeclareAttacker` `flags` bit 1: an effect required it to attack as it was
/// declared (CR 506.7), kept as [`row_flag::HAD_TO`].
pub const HAD_TO_ATTACK: u8 = 2;
/// `RemoveFromCombat` `flags` bit 0: the combat phase ends (CR 511.3), and every left row goes with
/// it; `a` is 0 when there is no combatant left to remove.
pub const COMBAT_ENDS: u8 = 1;
/// `DeclareBlocker` `flags` bit 2: no blocker, the attacker `a` becomes blocked
/// (CR 509.1h, 509.3c).
const BECOME_BLOCKED: u8 = 4;

fn row_bytes(c: &Combatant) -> [u8; Combatant::SIZE] {
    let [o0, o1, o2, o3] = c.obj.to_le_bytes();
    let [t0, t1, t2, t3] = c.target.to_le_bytes();
    let [d0, d1, d2, d3] = c.declared_target.to_le_bytes();
    [
        o0,
        o1,
        o2,
        o3,
        t0,
        t1,
        t2,
        t3,
        d0,
        d1,
        d2,
        d3,
        c.flags,
        c.bits_band,
        c.defending,
        c.reserve,
    ]
}

fn row_from(b: &[u8]) -> Option<Combatant> {
    let w = |i: usize| -> Option<u32> {
        Some(u32::from_le_bytes([
            *b.get(i)?,
            *b.get(i + 1)?,
            *b.get(i + 2)?,
            *b.get(i + 3)?,
        ]))
    };
    let mut c = Combatant::ZERO;
    c.obj = w(0)?;
    c.target = w(4)?;
    c.declared_target = w(8)?;
    c.flags = *b.get(12)?;
    c.bits_band = *b.get(13)?;
    c.defending = *b.get(14)?;
    c.reserve = *b.get(15)?;
    Some(c)
}

fn pair_bytes(p: &BlockPair) -> [u8; 4] {
    let [b0, b1] = p.blocker.to_le_bytes();
    let [a0, a1] = p.attacker.to_le_bytes();
    [b0, b1, a0, a1]
}

fn u16_of(b: &[u8], at: usize) -> u16 {
    match (b.get(at), b.get(at + 1)) {
        (Some(&l), Some(&h)) => u16::from_le_bytes([l, h]),
        _ => 0,
    }
}

fn full(n: usize) -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::CombatRows,
        need: n as u32 + 1,
        free: n as u32,
    })
}

impl<B: MarkOps> Regions<'_, B> {
    fn n_rows(&self) -> usize {
        (u16_of(self.combat, at::N_COMBATANTS) as usize).min(self.combatants.len())
    }

    fn n_pairs(&self) -> usize {
        (u16_of(self.combat, at::N_PAIRS) as usize).min(self.block_pairs.len())
    }

    /// The live row naming slot `si` (any incarnation it had while live).
    pub(super) fn row_of(&self, si: usize) -> Option<usize> {
        let n = self.n_rows();
        self.combatants
            .get(..n)?
            .iter()
            .position(|c| c.obj != 0 && ObjRef::from_u32(c.obj).slot as usize == si)
    }

    /// Whether a live pair already blocks attacker row `arow` with blocker
    /// row `brow`.
    fn paired(&self, brow: usize, arow: usize) -> bool {
        self.block_pairs.get(..self.n_pairs()).is_some_and(|ps| {
            ps.iter()
                .any(|p| usize::from(p.blocker) == brow && usize::from(p.attacker) == arow)
        })
    }

    pub(super) fn save_combat_header(&mut self, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let mut b = [0u8; 32];
        let n = self.combat.len().min(32);
        for (x, &y) in b.iter_mut().zip(self.combat.iter()) {
            *x = y;
        }
        self.save::<{ region::COMBAT }>(HEADER, 0, b.get(..n).unwrap_or(&[]), ev)
    }

    pub(super) fn save_combatant(&mut self, i: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let c = *self.combatants.get(i).ok_or_else(|| full(i))?;
        self.save::<{ region::COMBAT }>(i as u16, 0, &row_bytes(&c), ev)
    }

    fn save_pair(&mut self, i: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let p = *self.block_pairs.get(i).ok_or_else(|| full(i))?;
        self.save::<{ region::COMBAT }>(PAIR | i as u16, 0, &pair_bytes(&p), ev)
    }

    fn status_of(&self, si: usize) -> u16 {
        self.slots.get(si).map_or(0, |s| s.status)
    }

    fn controller_of(&self, si: usize) -> usize {
        self.slots
            .get(si)
            .map_or(usize::MAX, |s| s.controller() as usize)
    }

    fn set_status(&mut self, si: usize, set: u16, clear: u16) {
        if let Some(s) = self.slots.get_mut(si) {
            s.status = (s.status & !clear) | set;
        }
    }

    fn put_row(&mut self, i: usize, c: Combatant) {
        if let Some(x) = self.combatants.get_mut(i) {
            *x = c;
        }
    }

    fn set_u16(&mut self, at: usize, v: u16) {
        if let Some(b) = self.combat.get_mut(at..at + 2) {
            b.copy_from_slice(&v.to_le_bytes());
        }
    }

    fn or_byte(&mut self, at: usize, v: u8) {
        if let Some(b) = self.combat.get_mut(at) {
            *b |= v;
        }
    }

    /// The seat a target names: a seat index, or the defending seat of a live
    /// permanent (an attacked planeswalker's controller or an attacked battle's
    /// protector; CR 508.1b, 310.9d). A row's `c`, when not 0, is that seat
    /// plus one as layer 2 / protector has it (D12); a row without it reads the
    /// slot's protector when set, else the store's controller.
    fn target_seat(&self, t: u32, layer2: u32) -> Result<usize, EmitError> {
        if (t as usize) < self.n {
            return Ok(t as usize);
        }
        let si = self.live(t)?;
        Ok(match layer2 {
            0 => self
                .slots
                .get(si)
                .and_then(|s| protector_of(s.cmdr))
                .map_or_else(|| self.controller_of(si), usize::from),
            c => c as usize - 1,
        })
    }

    /// Whether attacking target `t` needs a new `ATTACKED` row: `t` is an
    /// object (not a seat index) that has no row yet. `Some(())` when it does.
    fn attacked_row(&self, t: u32) -> Result<Option<()>, EmitError> {
        if (t as usize) < self.n {
            return Ok(None);
        }
        let si = self.live(t)?;
        Ok(self.row_of(si).is_none().then_some(()))
    }

    /// `DeclareAttacker`: `a` the attacker, `b` its target (a seat index or
    /// a planeswalker's or battle's ObjRef), `flags` bit 0 entered (CR 508.4).
    pub(super) fn fold_declare_attacker(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::DeclareAttacker;
        let si = self.live(ev.a)?;
        let st = self.status_of(si);
        if st & (status::ATTACKING | status::BLOCKING) != 0 {
            return Err(EmitError::BadOperand(k));
        }
        let def = self.target_seat(ev.b, ev.c())?;
        // The attacking seat is the row's, layer 2's controller (D12, CR
        // 508.1a); a row without one reads the store's controller.
        let atk = match ev.seat() {
            SEAT_NONE => self.controller_of(si),
            s => s as usize,
        };
        if def == atk || atk >= self.n || def >= self.n {
            return Err(EmitError::BadOperand(k));
        }
        let i = self.n_rows();
        if i >= self.combatants.len() {
            return Err(full(i));
        }
        // An attacked object (a planeswalker or battle) gets one `ATTACKED`
        // row, so the combat check sees it stop being one (CR 506.4, 508.1b).
        let attacked = self.attacked_row(ev.b)?.is_some();
        let used = i + usize::from(attacked);
        if used >= self.combatants.len() {
            return Err(full(used));
        }
        let entered = ev.flags() & ENTERED != 0;
        self.save_combat_header(ev.batch)?;
        self.save_combatant(i, ev.batch)?;
        if attacked {
            self.save_combatant(i + 1, ev.batch)?;
        }
        self.room_save(used + 1, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        // CR 508.6 (not an entry attacking, 508.4): `ATTACKED_THIS_TURN`.
        let flag = crate::facts::ATTACKED_THIS_TURN.mask();
        let hist = !entered && self.facts.get(si).is_some_and(|&w| w & flag == 0);
        if hist {
            self.save_facts(si, ev.batch)?;
        }
        let mut c = Combatant::ZERO;
        c.obj = ev.a;
        c.target = ev.b;
        c.declared_target = ev.b;
        // CR 508.5: kept when the attacked permanent leaves or changes hands (506.4c).
        c.defending = def as u8 + 1;
        c.flags = role::ATTACKER
            | if entered { row_flag::ENTERED } else { 0 }
            | if ev.flags() & HAD_TO_ATTACK != 0 && !entered {
                row_flag::HAD_TO
            } else {
                0
            };
        self.room_put(used + 1);
        self.put_row(i, c);
        if attacked {
            let mut t = Combatant::ZERO;
            t.obj = ev.b;
            t.flags = role::ATTACKED;
            self.put_row(i + 1, t);
        }
        self.set_u16(at::N_COMBATANTS, used as u16 + 1);
        if let Some(b) = self.combat.get_mut(at::ATTACKING_SEAT) {
            *b = atk as u8;
        }
        self.or_byte(at::DEFENDING, 1 << def);
        // CR 508.4: a creature put onto the battlefield attacking never
        // attacked, so its seat did not attack this turn ("raid"). Engine
        // point: the entered row counts as an attack.
        if !entered || crate::mutant::on("attacked-seats-count-entered") {
            self.or_byte(at::ATTACKED_SEATS + atk, 1 << def);
        }
        // CR 508.8: one put onto the battlefield attacking has the later steps too. Engine point
        // (wrong): only a declared one has.
        if !entered || !crate::mutant::on("entered-attacker-skips-damage") {
            self.or_byte(at::FLAGS, header_flag::ATTACKERS);
        }
        self.set_status(si, status::ATTACKING, 0);
        if let Some(w) = self.facts.get_mut(si).filter(|_| hist) {
            *w |= flag;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                seats: 1 << atk | 1 << def,
                ..Touched::default()
            },
        ))
    }

    /// `DeclareBlocker`: `a` the blocker, `b` the attacker it blocks; a
    /// blocker that blocks several attackers keeps one row and gets one pair
    /// per attacker (CR 509.1a).
    pub(super) fn fold_declare_blocker(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::DeclareBlocker;
        if ev.flags() & BECOME_BLOCKED != 0 {
            return self.fold_become_blocked(ev);
        }
        let si = self.live(ev.a)?;
        let ai = self.live(ev.b)?;
        let arow = self.row_of(ai).ok_or(EmitError::BadOperand(k))?;
        let aflags = self.combatants.get(arow).map_or(0, |c| c.flags);
        if aflags & role::MASK != role::ATTACKER || self.status_of(si) & status::ATTACKING != 0 {
            return Err(EmitError::BadOperand(k));
        }
        let existing = self.row_of(si);
        let n = self.n_rows();
        let brow = existing.unwrap_or(n);
        // CR 509.1a: one pair per (blocker, attacker).
        if existing.is_some() && self.paired(brow, arow) {
            return Err(EmitError::BadOperand(k));
        }
        let p = self.n_pairs();
        if brow >= self.combatants.len() {
            return Err(full(brow));
        }
        if p >= self.block_pairs.len() {
            return Err(full(p));
        }
        let entered = ev.flags() & 2 != 0;
        self.save_combat_header(ev.batch)?;
        self.save_combatant(brow, ev.batch)?;
        self.save_combatant(arow, ev.batch)?;
        self.save_pair(p, ev.batch)?;
        if existing.is_none() {
            self.room_save(brow + 1, ev.batch)?;
        }
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        if existing.is_none() {
            let mut c = Combatant::ZERO;
            c.obj = ev.a;
            c.flags = role::BLOCKER | if entered { row_flag::ENTERED } else { 0 };
            self.room_put(brow + 1);
            self.put_row(brow, c);
            self.set_u16(at::N_COMBATANTS, n as u16 + 1);
        }
        if let Some(a) = self.combatants.get_mut(arow) {
            a.flags |= row_flag::BLOCKED;
        }
        if let Some(x) = self.block_pairs.get_mut(p) {
            *x = BlockPair {
                blocker: brow as u16,
                attacker: arow as u16,
            };
        }
        self.set_u16(at::N_PAIRS, p as u16 + 1);
        if !entered {
            self.or_byte(at::FLAGS, header_flag::BLOCKERS);
        }
        self.set_status(si, status::BLOCKING, 0);
        let seat = self.controller_of(si);
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                seats: if seat < self.n { 1 << seat } else { 0 },
                ..Touched::default()
            },
        ))
    }

    /// `DeclareBlocker` with the become-blocked flag: `a` an unblocked attacker
    /// gets its row marked blocked, with no blocker and no pair (CR 509.1h).
    fn fold_become_blocked(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::DeclareBlocker;
        let si = self.live(ev.a)?;
        let arow = self.row_of(si).ok_or(EmitError::BadOperand(k))?;
        let flags = self.combatants.get(arow).map_or(0, |c| c.flags);
        if flags & role::MASK != role::ATTACKER || flags & row_flag::BLOCKED != 0 {
            return Err(EmitError::BadOperand(k));
        }
        self.save_combatant(arow, ev.batch)?;
        // Engine point (CR 509.1h): the attacker is not marked blocked.
        if !crate::mutant::on("become-blocked-unmarked")
            && let Some(a) = self.combatants.get_mut(arow)
        {
            a.flags |= row_flag::BLOCKED;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// `RemoveFromCombat`: `a` a combatant (CR 506.4, 511.3), or none with [`COMBAT_ENDS`].
    pub(super) fn fold_remove_from_combat(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let ends = ev.flags() & COMBAT_ENDS != 0;
        if ends && ev.a == 0 {
            self.left_end(ev.batch)?;
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let si = self.live(ev.a)?;
        let row = self
            .row_of(si)
            .ok_or(EmitError::BadOperand(K::RemoveFromCombat))?;
        let leaves = self.leave_save(row, !ends, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        if ends {
            self.left_end(ev.batch)?;
        }
        self.leave_put(leaves);
        self.set_status(si, 0, status::ATTACKING | status::BLOCKING);
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// `ReselectAttack` (CR 508.7a): `a` an attacker, `b` its new target (a
    /// seat index or a planeswalker's or battle's ObjRef), `c` as
    /// `DeclareAttacker`'s. Rewrites the row's `target` and its `defending` seat only: its
    /// `declared_target`, the header's `attacked_seats` and the declared flag
    /// stay, since the creature is not considered to have attacked again. The
    /// new defender joins `defending` and an attacked object gets its
    /// `ATTACKED` row, as a declaration would give it (CR 506.4, 508.1b); an
    /// earlier defender keeps its bit, as every opponent is a defending player
    /// under the attack-multiple-players option (CR 802.2). Which candidates
    /// are legal (508.7c, 508.7d) is the op's; the fold refuses only the
    /// attacking seat itself.
    pub(super) fn fold_reselect_attack(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::ReselectAttack;
        let si = self.live(ev.a)?;
        let row = self.row_of(si).ok_or(EmitError::BadOperand(k))?;
        let c = self.combatants.get(row).copied().unwrap_or(Combatant::ZERO);
        if c.flags & role::MASK != role::ATTACKER {
            return Err(EmitError::BadOperand(k));
        }
        let def = self.target_seat(ev.b, ev.c())?;
        let atk = self
            .combat
            .get(at::ATTACKING_SEAT)
            .map_or(usize::MAX, |&b| usize::from(b));
        if def == atk || def >= self.n {
            return Err(EmitError::BadOperand(k));
        }
        let attacked = self.attacked_row(ev.b)?.is_some();
        let i = self.n_rows();
        if attacked && i >= self.combatants.len() {
            return Err(full(i));
        }
        // Engine point (CR 508.7a): a reselected attacker is taken out of combat.
        if crate::mutant::on("reselect-removes-attacker") {
            let leaves = self.leave_save(row, false, ev.batch)?;
            self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
            self.leave_put(leaves);
            self.set_status(si, 0, status::ATTACKING | status::BLOCKING);
            return Ok((ObjRef::NONE, Touched::default()));
        }
        self.save_combat_header(ev.batch)?;
        self.save_combatant(row, ev.batch)?;
        if attacked {
            self.save_combatant(i, ev.batch)?;
            self.room_save(i + 1, ev.batch)?;
        }
        if let Some(x) = self.combatants.get_mut(row) {
            x.target = ev.b;
            x.flags &= !row_flag::REMOVED_PW;
            // CR 508.7a, 508.5: the attack that moved has a new defending player.
            x.defending = def as u8 + 1;
        }
        if attacked {
            let mut t = Combatant::ZERO;
            t.obj = ev.b;
            t.flags = role::ATTACKED;
            self.room_put(i + 1);
            self.put_row(i, t);
            self.set_u16(at::N_COMBATANTS, i as u16 + 1);
        }
        self.or_byte(at::DEFENDING, 1 << def);
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                seats: 1 << def,
                ..Touched::default()
            },
        ))
    }

    /// `CombatSnap` (CR 510.4): as the first combat damage step begins, sets
    /// the `fs_snap` bit of `a`'s combatant row (none with `a` 0) and the
    /// header's first-step flag. A stale or row-less `a` changes nothing.
    pub(super) fn fold_combat_snap(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let row = if ev.a == 0 {
            None
        } else {
            let si = self.live(ev.a)?;
            Some(
                self.row_of(si)
                    .ok_or(EmitError::BadOperand(K::CombatSnap))?,
            )
        };
        self.save_combat_header(ev.batch)?;
        if let Some(i) = row {
            self.save_combatant(i, ev.batch)?;
            if let Some(c) = self.combatants.get_mut(i) {
                c.flags |= row_flag::FS_SNAP;
            }
        }
        if let Some(f) = self.combat.get_mut(at::FLAGS) {
            *f |= header_flag::FIRST_STEP;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `StopBlock` (CR 506.4d): `a` is an attacked planeswalker or battle that
    /// also blocks and is no creature now. Its block pairs and `BLOCKING` status
    /// go; its `ATTACKED` row stays, and the attackers it blocked stay blocked
    /// (CR 509.1h).
    pub(super) fn fold_stop_block(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::StopBlock;
        let si = self.live(ev.a)?;
        let row = self.row_of(si).ok_or(EmitError::BadOperand(k))?;
        let flags = self.combatants.get(row).map_or(0, |c| c.flags);
        if flags & role::MASK != role::ATTACKED || self.status_of(si) & status::BLOCKING == 0 {
            return Err(EmitError::BadOperand(k));
        }
        for i in 0..self.n_pairs() {
            if self
                .block_pairs
                .get(i)
                .is_some_and(|p| usize::from(p.blocker) == row)
            {
                self.save_pair(i, ev.batch)?;
                if let Some(p) = self.block_pairs.get_mut(i) {
                    p.blocker = NO_ROW;
                }
            }
        }
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.set_status(si, 0, status::BLOCKING);
        let seat = self.controller_of(si);
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                seats: if seat < self.n { 1 << seat } else { 0 },
                ..Touched::default()
            },
        ))
    }

    /// A combat phase begins (`StepBegin` of [`BEGIN_COMBAT`], CR 507.1,
    /// 506.8c-506.8d): `phase_ix` advances by one and any prior combat's
    /// declared flags and `defending` return to 0, journalled. Returns whether
    /// an earlier combat's flags or defending mask were cleared (`emit` bumps
    /// `COMBAT` only then, since no derived view reads `phase_ix`).
    pub(super) fn combat_begins(&mut self, ev: &Event) -> Result<bool, EmitError> {
        let set = [at::DEFENDING, at::FLAGS]
            .iter()
            .any(|&f| self.combat.get(f).is_some_and(|&b| b != 0));
        self.save_combat_header(ev.batch)?;
        if let Some(p) = self.combat.get_mut(at::PHASE_IX) {
            *p = p.saturating_add(1);
        }
        if set {
            for f in [at::DEFENDING, at::FLAGS] {
                if let Some(b) = self.combat.get_mut(f) {
                    *b = 0;
                }
            }
        }
        Ok(set)
    }

    /// Whether removing `row` empties the table.
    fn last_live(&self, row: usize) -> bool {
        let n = self.n_rows();
        self.combatants
            .get(..n)
            .is_some_and(|c| c.iter().enumerate().all(|(i, r)| i == row || r.obj == 0))
    }

    /// Journals what removing `row` writes: the row, any attacker whose attacked permanent leaves
    /// combat (CR 506.4c), the pairs naming it (every pair when the table empties), the header
    /// and, with `keep`, its left row.
    fn leave_save(&mut self, row: usize, keep: bool, ev: u16) -> Result<Leaves, EmitError> {
        let clear = self.last_live(row);
        let gone = (!clear)
            .then(|| self.combatants.get(row).copied())
            .flatten()
            .filter(|c| c.flags & role::MASK == role::ATTACKED && c.obj != 0)
            .map(|c| c.obj);
        let rows = if clear || gone.is_some() {
            self.n_rows()
        } else {
            0
        };
        self.save_combat_header(ev)?;
        self.save_combatant(row, ev)?;
        for i in 0..rows {
            if i != row
                && self.combatants.get(i).is_some_and(|c| {
                    if let Some(obj) = gone {
                        c.flags & role::MASK == role::ATTACKER && c.target == obj
                    } else {
                        *c != Combatant::ZERO
                    }
                })
            {
                self.save_combatant(i, ev)?;
            }
        }
        for i in 0..self.n_pairs() {
            let p = self.block_pairs.get(i).copied().unwrap_or(BlockPair::ZERO);
            if clear || p.blocker as usize == row || p.attacker as usize == row {
                self.save_pair(i, ev)?;
            }
        }
        let removed_pw = gone.is_some_and(|obj| {
            let si = usize::from(ObjRef::from_u32(obj).slot);
            self.slots
                .get(si)
                .is_none_or(|s| protector_of(s.cmdr).is_none())
        });
        if keep {
            return self.left_save(row, clear, removed_pw, ev);
        }
        Ok(Leaves::plain(row, removed_pw))
    }

    /// Writes the removal that [`Self::leave_save`] journalled.
    fn leave_put(&mut self, l: Leaves) {
        self.leave_row(l.row, l.removed_pw);
        self.left_put(l);
    }

    /// Clears `row` and what names it; when an attacked permanent leaves combat, its attackers
    /// attack nothing from then on (CR 506.4c), keeping `declared_target` and `defending`.
    fn leave_row(&mut self, row: usize, removed_pw: bool) {
        let clear = self.last_live(row);
        let old = self.combatants.get(row).copied().unwrap_or(Combatant::ZERO);
        let blocker = old.flags & role::MASK == role::BLOCKER;
        let np = self.n_pairs();
        let n = self.n_rows();
        if clear {
            for c in self.combatants.iter_mut().take(n) {
                *c = Combatant::ZERO;
            }
            for p in self.block_pairs.iter_mut().take(np) {
                *p = BlockPair::ZERO;
            }
            self.set_u16(at::N_COMBATANTS, 0);
            self.set_u16(at::N_PAIRS, 0);
            // `flags` stays: 508.8, 510.4 (module doc).
            if let Some(b) = self.combat.get_mut(at::DEFENDING) {
                *b = 0;
            }
            return;
        }
        if let Some(c) = self.combatants.get_mut(row) {
            *c = Combatant::ZERO;
        }
        // Engine point (CR 506.4c): wrong, attackers keep naming the departed planeswalker/battle.
        if old.flags & role::MASK == role::ATTACKED
            && old.obj != 0
            && !crate::mutant::on("attacked-leave-keeps-target")
        {
            for c in self.combatants.iter_mut().take(n) {
                if c.flags & role::MASK == role::ATTACKER && c.target == old.obj {
                    c.target = NO_TARGET;
                    if removed_pw {
                        c.flags |= row_flag::REMOVED_PW;
                    }
                }
            }
        }
        for p in self.block_pairs.iter_mut().take(np) {
            // A blocked attacker stays blocked (509.1h): only the pair goes.
            if (blocker && p.blocker as usize == row) || p.attacker as usize == row {
                p.blocker = NO_ROW;
            }
        }
    }

    /// The combat half of a zone move (CR 506.4): journals the mover's row,
    /// before the move writes anything; [`Self::combat_leave_put`] writes it.
    pub(super) fn combat_leave_save(
        &mut self,
        si: usize,
        ev: u16,
    ) -> Result<Option<Leaves>, EmitError> {
        let Some(row) = self.row_of(si) else {
            return Ok(None);
        };
        self.leave_save(row, true, ev).map(Some)
    }

    /// Clears the row [`Self::combat_leave_save`] journalled.
    #[inline(always)]
    pub(super) fn combat_leave_put(&mut self, leaves: Option<Leaves>) {
        if let Some(l) = leaves {
            self.leave_put(l);
        }
    }
}

/// Rollback of one `COMBAT` record (marks' restore): the header bytes, a
/// row, or a pair. Sets `COMBAT` dirty on the slots the restored row names.
pub(super) fn restore<B>(
    r: &mut Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if target == HEADER {
        return match r.combat.get_mut(off..off + p.len()) {
            Some(b) => {
                b.copy_from_slice(p);
                true
            }
            None => false,
        };
    }
    if target & PAIR != 0 {
        let i = (target & !PAIR) as usize;
        return match (r.block_pairs.get_mut(i), p) {
            (Some(x), &[a, b, c, e]) if off == 0 => {
                x.blocker = u16::from_le_bytes([a, b]);
                x.attacker = u16::from_le_bytes([c, e]);
                true
            }
            _ => false,
        };
    }
    let i = target as usize;
    let (Some(new), true) = (row_from(p), off == 0) else {
        return false;
    };
    let Some(x) = r.combatants.get_mut(i) else {
        return false;
    };
    for o in [x.obj, new.obj] {
        if o != 0 {
            d.set_dirty_slot(ObjRef::from_u32(o).slot as usize, facet::COMBAT);
        }
    }
    *x = new;
    true
}
