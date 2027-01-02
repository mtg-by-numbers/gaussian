//! The face folds (11 "Face changes"): `TurnFaceUp`, `TurnFaceDown` and
//! `SetFace`. Each keeps the object (same incarnation, CR 712.15, 708.8);
//! each gives it a new timestamp (CR 613.7f for turning face up or down,
//! 613.7g for `SetFace`). The legality checks of
//! 11's table are tests in the op (`gx-core::exec`); a fold only refuses a
//! bad operand.

use super::*;
use crate::store::d05_cast_resolve::LinkedAbilityRecord;

/// `SetFace` `cause`: the face-change code (11 "Decisions", D5).
pub mod face_change {
    /// Transform a double-faced permanent (CR 701.27).
    pub const TRANSFORM: u8 = 0;
    /// Convert a double-faced permanent (CR 701.28).
    pub const CONVERT: u8 = 1;
    /// Flip a flip card (CR 710); one way only (710.4).
    pub const FLIP: u8 = 2;
    /// Meld (CR 701.42, 713.1a): allocates a pile holding both physical meld
    /// cards (`slots[a]` and `b`) and sets the permanent's combined back face
    /// from `c` (`meld_card | meld_face << 16`), with a new timestamp (613.7g).
    pub const MELD: u8 = 3;
    /// Merge (CR 731.2, 702.140b): `b` is the joining component (`pack_comp`),
    /// `c` is `merge_operand`: bit 0 puts it over the permanent (`MERGE_OVER`), clear under it; bit 1 has the
    /// copy effects on it that go on merge too (`MERGE_COPIES`); bits 8 to 15 the
    /// patch of the joining spell; bits 16 to 31 the `ce` row, plus one, of the copy effect whose values the
    /// permanent shows, 0 for none.
    pub const MERGE: u8 = 4;
    /// Unlock a door of a Room permanent (CR 709.5c, 709.5f): `c` is the door,
    /// `0` the left half and `1` the right. Writes its designation and shows
    /// the unlocked halves; keeps the object's timestamp (CR 613.7a).
    pub const UNLOCK: u8 = 5;
    /// Day and night (CR 732.1): the game's designation, no object. `c` is
    /// [`day_night`] `NEITHER`, `DAY` or `NIGHT`; `a` is unused.
    pub const DAY_NIGHT: u8 = 6;
    /// Set a permanent's Class level designation (CR 717.2a, 717.2b): `c`
    /// is the new level (`1..=4`), written to `slot.ctl_base` bits 4-5 as
    /// `level - 1`. Keeps the object's timestamp (CR 613.7a).
    pub const CLASS_LEVEL: u8 = 7;
    /// Mark a permanent as solved (CR 720.3a, 720.3b): `c` is `1`, setting
    /// bit 6 of `slot.ctl_base`. One-way until leaving the battlefield; keeps
    /// the object's timestamp (CR 613.7a).
    pub const SOLVE: u8 = 8;
    /// A bestowed Aura or bestowed Aura spell ceases to be bestowed (CR
    /// 702.103e, 702.103f, 702.103g): `c` is `0`, the card's own face, now
    /// up. Keeps the object (same incarnation) and its timestamp: no rule
    /// gives it a new one (CR 613.7).
    pub const BESTOW_END: u8 = 9;
    /// Lock a door of a Room permanent (CR 709.5g): `c` is the door, `0` the
    /// left half and `1` the right. Clears its designation and shows the
    /// halves still unlocked; keeps the object's timestamp (CR 613.7a).
    pub const LOCK: u8 = 10;
    /// An op's code only, never an event's: the controller picks one door of
    /// the Room, which is locked when open and unlocked when locked (CR
    /// 709.5g). The op turns it into `LOCK` or `UNLOCK` of the door picked.
    pub const FLIP_DOOR: u8 = 11;
    /// `SetFace` `flags` bit 0 (on `TRANSFORM` or `CONVERT`): the permanent is
    /// a double-faced token whose front and back faces share the same copied
    /// face (CR 707.8a); `c` (`0` front, `1` back) writes
    /// [`status::TRANSFORMED`] and leaves `slot.face` unchanged.
    pub const SAME_FACE_FLAG: u8 = 1;

    /// The values of the game's day and night designation (CR 732.1), the
    /// header byte `day_night` and `SetFace{DAY_NIGHT}`'s `c`.
    pub mod day_night {
        /// The game starts with neither (CR 732.1).
        pub const NEITHER: u8 = 0;
        /// It is day.
        pub const DAY: u8 = 1;
        /// It is night.
        pub const NIGHT: u8 = 2;
    }
}

/// Shift of the 2-bit Class level (`level - 1`, `0..=3`) in `Slot.ctl_base`.
const CLASS_LEVEL_SHIFT: u8 = 4;
/// Mask of the 2-bit Class level field in `Slot.ctl_base`.
const CLASS_LEVEL_MASK: u8 = 0x30;
/// Bit 6 of `Slot.ctl_base`: Case solved designation (CR 720.3b).
const CASE_SOLVED_BIT: u8 = 0x40;

/// A permanent's Class level from its `ctl_base` byte (CR 717.2d: a permanent
/// with no level set is treated as level 1).
#[inline]
pub const fn class_level(ctl_base: u8) -> u8 {
    ((ctl_base & CLASS_LEVEL_MASK) >> CLASS_LEVEL_SHIFT) + 1
}

/// `ctl_base` with its Class level bits set to `level` (clamped to `1..=4`).
#[inline]
pub const fn with_class_level(ctl_base: u8, level: u8) -> u8 {
    let raw = level.saturating_sub(1);
    let enc = (if raw > 3 { 3 } else { raw }) << CLASS_LEVEL_SHIFT;
    (ctl_base & !CLASS_LEVEL_MASK) | enc
}

/// Whether a permanent has the solved designation (CR 720.3b).
#[inline]
pub const fn is_solved(ctl_base: u8) -> bool {
    ctl_base & CASE_SOLVED_BIT != 0
}

/// `ctl_base` with its Case solved bit set or cleared.
#[inline]
pub const fn with_solved(ctl_base: u8, solved: bool) -> u8 {
    if solved {
        ctl_base | CASE_SOLVED_BIT
    } else {
        ctl_base & !CASE_SOLVED_BIT
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// `TurnFaceUp` (CR 708.8, 702.37e): the permanent is face up, its
    /// profile gone, its identity known to every seat, with a new
    /// timestamp (613.7f); a double-faced one turns up front face up
    /// (712.12a). A flipped flip card keeps its flipped face: flipped is a
    /// status of its own, which turning face down or up leaves alone (CR
    /// 110.5, 710.1a).
    pub(super) fn fold_turn_face_up(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        // A face-up permanent stays as it is (the op tests first).
        if self.slot_status(si, ev)? & status::FACE_DOWN == 0 {
            return Ok(touched(si));
        }
        self.save_slot(si, slot_at::FACE, 1, ev.batch)?;
        self.save_slot(si, slot_at::KNOWN, 1, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.save_slot(si, slot_at::DOWN, 1, ev.batch)?;
        let ts = self.stamp(si, ev)?;
        let all = ((1u32 << self.n) - 1) as u8;
        let s = self.slot_mut(si, ev)?;
        s.status &= !status::FACE_DOWN;
        s.down = 0;
        s.known = all;
        // Engine point (CR 613.7f): turning face up keeps the old timestamp.
        if !crate::mutant::on("face-turn-keeps-timestamp") {
            s.timestamp = ts;
        }
        if s.status & (status::TOKEN | status::COPY | status::FLIPPED) == 0 {
            s.face = 0;
        }
        Ok(touched(si))
    }

    /// `TurnFaceDown` (CR 708.2, 701.40, 701.58): the permanent is face down
    /// with profile `cause` (0 the plain 2/2 of 708.2a), with a new
    /// timestamp (613.7f); only its controller knows what it is (708.5).
    pub(super) fn fold_turn_face_down(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        if self.slot_status(si, ev)? & status::FACE_DOWN != 0 {
            return Ok(touched(si));
        }
        self.save_slot(si, slot_at::KNOWN, 1, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.save_slot(si, slot_at::DOWN, 1, ev.batch)?;
        let ts = self.stamp(si, ev)?;
        let s = self.slot_mut(si, ev)?;
        s.timestamp = ts;
        s.status |= status::FACE_DOWN;
        s.down = ev.cause;
        let who = s.controller();
        let seen = crate::zone::widen_seat(who, self.seat_facts);
        self.slot_mut(si, ev)?.known = seen;
        Ok(touched(si))
    }

    /// `SetFace` (11 "Face changes"): face `c` is up, with a new timestamp
    /// (CR 613.7g, 712.15). What is transformed (701.27h) is read off the face;
    /// flip sets `FLIPPED` (710.4); meld allocates a pile and shows the
    /// combined back face (701.42a, 713.5c); day-night sets the game's
    /// designation (732.1); unlock gives a door its designation (709.5c).
    /// Merge puts a component over or under the permanent's pile (731.2).
    pub(super) fn fold_set_face(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::SetFace;
        // CR 732.1: day and night belong to the game, not to an object.
        if ev.cause == face_change::DAY_NIGHT {
            let v = u8::try_from(ev.c()).map_err(|_| EmitError::BadOperand(k))?;
            if v > face_change::day_night::NIGHT {
                return Err(EmitError::BadOperand(k));
            }
            self.save_header(header_at::DAY_NIGHT, 1, ev.batch)?;
            // Engine point (CR 732.1a): night is written as day.
            let wrong =
                v == face_change::day_night::NIGHT && crate::mutant::on("night-written-as-day");
            self.header.day_night = if wrong {
                face_change::day_night::DAY
            } else {
                v
            };
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let si = self.live(ev.a)?;
        if ev.cause == face_change::CLASS_LEVEL {
            let level = ev.c();
            if !(1..=4).contains(&level) {
                return Err(EmitError::BadOperand(k));
            }
            self.save_slot(si, slot_at::CTL_BASE, 1, ev.batch)?;
            let s = self.slot_mut(si, ev)?;
            s.ctl_base = with_class_level(s.ctl_base, level as u8);
            return Ok(touched(si));
        }
        if ev.cause == face_change::SOLVE {
            if ev.c() != 1 {
                return Err(EmitError::BadOperand(k));
            }
            self.save_slot(si, slot_at::CTL_BASE, 1, ev.batch)?;
            let s = self.slot_mut(si, ev)?;
            s.ctl_base = with_solved(s.ctl_base, !crate::mutant::on("solved-designation-dropped"));
            return Ok(touched(si));
        }
        if matches!(ev.cause, face_change::UNLOCK | face_change::LOCK) {
            return self.unlock_door(si, ev);
        }
        if ev.cause == face_change::BESTOW_END {
            if ev.c() != 0 {
                return Err(EmitError::BadOperand(k));
            }
            self.save_slot(si, slot_at::FACE, 1, ev.batch)?;
            self.slot_mut(si, ev)?.face = 0;
            return Ok(touched(si));
        }
        let face = u8::try_from(ev.c()).map_err(|_| EmitError::BadOperand(k))?;
        let flips = match ev.cause {
            face_change::TRANSFORM | face_change::CONVERT => false,
            face_change::FLIP => true,
            _ => return Err(EmitError::BadOperand(k)),
        };
        self.fold_face_turn(si, ev, face, flips)
    }

    /// Transform, convert or flip branch of `SetFace` (CR 701.27, 701.28, 707.8a, 710.4).
    #[cold]
    #[inline(never)]
    fn fold_face_turn(
        &mut self,
        si: usize,
        ev: &Event,
        face: u8,
        flips: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let same_face = !flips && ev.flags() & face_change::SAME_FACE_FLAG != 0;
        if same_face {
            if face > 1 {
                return Err(EmitError::BadOperand(K::SetFace));
            }
            self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        } else {
            self.save_slot(si, slot_at::FACE, 1, ev.batch)?;
            if flips {
                self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
            }
        }
        // Engine point (CR 712.15): turning over makes a new object, no damage on it.
        if !flips && crate::mutant::on("transform-clears-damage") {
            self.forget_damage(si, ev)?;
        }
        self.transform_new_object(si, ev)?;
        let ts = self.stamp(si, ev)?;
        let s = self.slot_mut(si, ev)?;
        if same_face {
            if face != 0 {
                s.status |= status::TRANSFORMED;
            } else {
                s.status &= !status::TRANSFORMED;
            }
        } else {
            s.face = face;
        }
        // Engine point (CR 613.7g): a transform or convert keeps the old timestamp.
        if flips || !crate::mutant::on("transform-keeps-timestamp") {
            s.timestamp = ts;
        }
        if flips {
            s.status |= status::FLIPPED;
        }
        Ok(touched(si))
    }

    /// `SetFace` of `UNLOCK` or `LOCK` (CR 709.5c, 709.5f, 709.5g): door `c` of
    /// the Room on the battlefield gets, or loses, its unlocked designation,
    /// and the face shown follows the doors: the left half alone is face 1, the
    /// right alone face 2, both the combined face 0, neither the shared type
    /// line, face 3 (709.5). A door already in the state asked for is refused.
    #[cold]
    fn unlock_door(&mut self, si: usize, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        use crate::facts::{self as reg, DOOR_0, DOOR_1};
        let k = K::SetFace;
        let door = match ev.c() {
            0 => DOOR_0,
            1 => DOOR_1,
            _ => return Err(EmitError::BadOperand(k)),
        };
        let on_bf = self
            .slots
            .get(si)
            .is_some_and(|s| s.zone == zone::battlefield(self.n));
        let old = self.facts.get(si).copied().unwrap_or(0);
        let lock = ev.cause == face_change::LOCK;
        if !on_bf || (reg::get(old, door) == 0) == lock {
            return Err(EmitError::BadOperand(k));
        }
        let new = if crate::mutant::on("unlock-writes-no-designation")
            || (lock && crate::mutant::on("door-lock-leaves-open"))
        {
            old
        } else {
            reg::put(old, door, u64::from(!lock))
        };
        let face = match (reg::get(new, DOOR_0) != 0, reg::get(new, DOOR_1) != 0) {
            (false, false) => 3,
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
        };
        self.save_facts(si, ev.batch)?;
        self.save_slot(si, slot_at::FACE, 1, ev.batch)?;
        if let Some(w) = self.facts.get_mut(si) {
            *w = new;
        }
        self.slot_mut(si, ev)?.face = face;
        Ok(touched(si))
    }

    /// Wrong engine of `SetFace`: the damage marked on slot `si` is dropped.
    #[cold]
    fn forget_damage(&mut self, si: usize, ev: &Event) -> Result<(), EmitError> {
        let hurt = self.slots.get(si).is_some_and(|s| s.damage > 0);
        let n = self.damaged_after(hurt, false, K::SetFace, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 4, ev.batch)?;
        self.header.damaged = n;
        self.slot_mut(si, ev)?.damage = 0;
        Ok(())
    }

    /// Engine point (CR 701.27c): wrong, a transformed permanent is a new
    /// object (a new incarnation of its slot). Does nothing in a real game.
    fn transform_new_object(&mut self, si: usize, ev: &Event) -> Result<(), EmitError> {
        if ev.cause == face_change::TRANSFORM && crate::mutant::on("transform-new-object") {
            self.save_slot(si, slot_at::INCARNATION, 2, ev.batch)?;
            let s = self.slot_mut(si, ev)?;
            s.incarnation = crate::zone::next_incarnation(s.incarnation);
        }
        Ok(())
    }

    /// Takes the next timestamp for slot `si`'s face change (CR 613.7f,
    /// 613.7g): journals the header's `next_ts` and the slot's timestamp,
    /// advances `next_ts` and returns the stamp the caller writes.
    fn stamp(&mut self, si: usize, ev: &Event) -> Result<u32, EmitError> {
        self.save_header(header_at::NEXT_TS, 4, ev.batch)?;
        self.save_slot(si, slot_at::TIMESTAMP, 4, ev.batch)?;
        let ts = self.header.next_ts;
        self.header.next_ts = ts.wrapping_add(1);
        Ok(ts)
    }
}

/// A slot's `cast_as` byte (11 "Face state"; slot.toml): how a spell was
/// cast, read by layer 0 and resolution.
pub mod cast_as {
    /// Cast normally, or not a spell.
    pub const NORMAL: u8 = 0;
    /// Cast as one half of a split card (CR 709.3).
    pub const HALF: u8 = 1;
    /// Cast fused (CR 702.102).
    pub const FUSED: u8 = 2;
    /// Cast as the inset, an Adventure (CR 716.3).
    pub const INSET: u8 = 3;
    /// Cast as a prototype (CR 719.3).
    pub const PROTOTYPE: u8 = 4;
    /// Cast transformed (CR 712.8a).
    pub const TRANSFORMED: u8 = 5;
    /// Cast face down (CR 708.4).
    pub const FACE_DOWN: u8 = 6;
    /// In exile after resolving as an Adventure: its controller as it
    /// resolved, which the slot's controller keeps, may cast it as the
    /// creature from there (CR 716.3d). Any later move clears it.
    pub const ON_ADVENTURE: u8 = 7;

    /// The highest cast-as mode any crate defines (`gx-core`'s
    /// `origin::modes::ALL` lists them all, and its test pins this to the
    /// largest). A field that packs the mode in fewer than 8 bits asserts
    /// `MAX` fits it at compile time.
    pub const MAX: u8 = 27;
}

/// What a zone move carries past `reset_transient` for faces (11 "Built
/// decisions, second build").
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct FaceCarry {
    /// CR 707.10f: a copy of a permanent spell resolves into a token.
    token: bool,
    /// CR 708.4, 708.5: a face-down spell resolves face down, this profile, known to the
    /// seats that knew the spell.
    down: Option<(u8, u8)>,
    /// CR 708.9: a face-down object leaving the battlefield or stack is revealed.
    reveal: bool,
    /// CR 716.3d: a resolved Adventure goes on an adventure in exile.
    adventure: bool,
    /// CR 719.3b: a prototyped spell enters the battlefield as its prototype.
    prototype: bool,
    /// The seat whose `adventures` count changes, the controller (716.3d):
    /// up for `adventure`, which also keeps it as the slot's controller in
    /// exile; down for a card leaving its adventure.
    count: Option<usize>,
}

impl<B: MarkOps> Regions<'_, B> {
    /// The save half of a move's face carry: read before the move resets
    /// the slot. One status read and three compares; nothing else.
    pub(super) fn face_carry(
        &mut self,
        si: usize,
        (from, to, cause): (u8, u8, Cause),
        (b, ev): (u32, u16),
    ) -> Result<FaceCarry, EmitError> {
        let c = self.face_carry_of(si, (from, to), cause, b);
        if let Some(o) = c.count {
            self.save_seat(o, seat_at::ADVENTURES, 1, ev)?;
        }
        Ok(c)
    }

    #[inline]
    fn face_carry_of(&self, si: usize, (from, to): (u8, u8), cause: Cause, b: u32) -> FaceCarry {
        let (stack, bf) = (zone::stack(self.n), zone::battlefield(self.n));
        // Every carry starts on the stack, the battlefield or in exile: a
        // draw, a discard or a mill reads no slot here.
        if from != stack && from != bf && from != zone::exile(self.n) {
            return FaceCarry::default();
        }
        let Some(s) = self.slots.get(si) else {
            return FaceCarry::default();
        };
        let resolves = from == stack && to == bf;
        let down = s.status & status::FACE_DOWN != 0;
        let adventure = cause == Cause::Resolve
            && from == stack
            && to == zone::exile(self.n)
            && s.cast_as == cast_as::INSET
            // Engine point (CR 716.3d, wrong): whatever exiles the spell puts it on an adventure.
            && (b & super::enter_face::ON_ADVENTURE != 0
                || crate::mutant::on("any-exile-is-an-adventure"));
        let prototype = resolves && s.cast_as == cast_as::PROTOTYPE;
        let leaves = from == zone::exile(self.n) && s.cast_as == cast_as::ON_ADVENTURE;
        // CR 716.3d: the spell's controller as it resolves, or the seat a
        // card on an adventure was kept for; not its owner.
        let seat = s.controller() as usize;
        FaceCarry {
            count: (adventure || leaves)
                .then_some(seat)
                .filter(|&o| o < self.n),
            // Engine point (CR 111.13): wrong, the copy enters as no token.
            token: resolves
                && s.status & status::COPY != 0
                && !crate::mutant::on("spell-copy-stays-card"),
            down: (resolves && down).then_some((s.down, s.known)),
            reveal: down && !resolves && (from == stack || from == bf),
            adventure,
            prototype,
        }
    }

    /// The write half, after the move. It cannot fail.
    #[inline]
    pub(super) fn face_carry_put(&mut self, si: usize, c: FaceCarry) {
        if c == FaceCarry::default() {
            return;
        }
        let n = self.n;
        let Some(s) = self.slots.get_mut(si) else {
            return;
        };
        if c.token {
            s.status |= status::TOKEN;
        }
        if let Some((p, known)) = c.down {
            s.status |= status::FACE_DOWN;
            s.down = p;
            s.known = known;
        }
        if c.reveal {
            reveal(s, n);
        }
        if c.prototype {
            s.cast_as = cast_as::PROTOTYPE;
        }
        if c.adventure {
            s.cast_as = cast_as::ON_ADVENTURE;
            // The move reset the controller to the owner (CR 110.2); the
            // seat that may cast it stays (the move journalled the slot).
            if let Some(o) = c.count {
                s.set_controller(o as u8);
            }
        }
        if let Some(seat) = c.count.and_then(|o| self.seats.get_mut(o)) {
            seat.adventures = if c.adventure {
                seat.adventures.saturating_add(1)
            } else {
                seat.adventures.saturating_sub(1)
            };
        }
    }

    /// CR 708.9, 702.143f: at the end of the game what [`revealed_at_end`] names is revealed, whoever owns
    /// it. The cards of a player who leaves a game that goes on are revealed by their moves, as any that
    /// leaves the battlefield or the stack ([`FaceCarry::reveal`]). Every slot is saved before one is
    /// written, so a stall leaves the store as it was.
    #[cold]
    pub(super) fn reveal_down(&mut self, batch: u16) -> Result<(), EmitError> {
        // Engine point (CR 708.9): wrong, the game ends and nobody learns what lay face down.
        if crate::mutant::on("game-end-hides-face-down") {
            return Ok(());
        }
        let n = self.n;
        for si in 0..self.slots.len() {
            if revealed_at_end(self.slots, si, (self.links, self.links_free), n) {
                self.save_slot(si, slot_at::KNOWN, 1, batch)?;
            }
        }
        for si in 0..self.slots.len() {
            if revealed_at_end(self.slots, si, (self.links, self.links_free), n)
                && let Some(s) = self.slots.get_mut(si)
            {
                reveal(s, n);
            }
        }
        Ok(())
    }

    fn slot_status(&self, si: usize, ev: &Event) -> Result<u16, EmitError> {
        self.slots
            .get(si)
            .map(|s| s.status)
            .ok_or(EmitError::Stale(ev.a))
    }

    fn slot_mut(&mut self, si: usize, ev: &Event) -> Result<&mut Slot, EmitError> {
        self.slots.get_mut(si).ok_or(EmitError::Stale(ev.a))
    }
}

/// Whether the object in slot `si` lies face down where it is revealed as the game ends or its owner leaves:
/// a permanent or a spell (CR 708.9), or a foretold card in exile (CR 702.143f). Another card that is face
/// down in exile stays unknown (CR 406.3). `links` is the link pool and its free words.
pub fn revealed_at_end(
    slots: &[Slot],
    si: usize,
    (links, free): (&[LinkedAbilityRecord], &[u32]),
    n: usize,
) -> bool {
    let Some(s) = slots.get(si).filter(|s| s.status & status::FACE_DOWN != 0) else {
        return false;
    };
    if s.zone != zone::exile(n) {
        return s.zone == zone::battlefield(n) || s.zone == zone::stack(n);
    }
    let card = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    // Engine point (CR 702.143f): wrong, nobody learns what was foretold.
    !crate::mutant::on("foretold-cards-stay-hidden")
        && (links.iter().enumerate()).any(|(i, l)| {
            l.link == link::FORETOLD_LINK
                && l.owner == card.to_u32()
                && free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
        })
}

/// CR 708.9: every player learns what the object in `s` is.
fn reveal(s: &mut Slot, n: usize) {
    s.known = ((1u32 << n) - 1) as u8;
}

fn touched(si: usize) -> (ObjRef, Touched) {
    (
        ObjRef::NONE,
        Touched {
            slot: Some(si as u16),
            ..Touched::default()
        },
    )
}
