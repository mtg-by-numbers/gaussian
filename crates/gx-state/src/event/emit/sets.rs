//! The stale-slot sweep of the set tail (02 "Set registers", 04 "Data").
//!
//! Every fold that gives a slot a new incarnation (`ZoneMove`, `Draw`,
//! `LibraryRandomBottom` (the listed cards), `PushSpell`, `PushAbility`, `PopStack`) clears that slot's bit
//! in every set register of the innermost `Resolve` frame's set tail (CR
//! 400.7), next to the locked-set bit clear of `Parts::move_slot`; in the
//! tail's **collect register**, for an event of the tail's collect batch, it
//! sets the bit instead (400.7j: "the cards exiled this way").
//!
//! All or nothing: [`Regions::sweep_save`] runs before the fold and only
//! saves the prior bytes it will change (by the frame-write rule of
//! `control.rs`: only bytes below the newest open mark's `used`); the fold
//! then runs, and [`Regions::sweep_put`] writes only once it succeeded. A
//! save without its write is harmless: rollback restores the same bytes.

use super::control::frame;
use super::*;
use crate::store::d01_store_identity_zones::Lki;
use crate::store::d04_control_stack::{FrameChoose, FrameResolve, FrameResolveSets};

/// The kind bytes of the `Game` and the `Turn` frame (gx-core `control::FrameKind`, pinned equal by
/// a gx-core test). A seat blob redacts what they count.
pub const GAME_KIND: u8 = 0;
pub const TURN_KIND: u8 = 1;

/// The kind bytes of the `Step` and the `Priority` frame (pinned equal by the same test): with the two
/// above, the frames that never name an object. A seat blob that hides a face-down card keeps no other.
pub const STEP_KIND: u8 = 2;
pub const PRIORITY_KIND: u8 = 3;

/// The kind bytes of the frames of a cast and of an activation (pinned the same way), whose first word
/// is the card or the source: a seat blob withholds one whose card is in a hidden hand.
pub const CAST_KIND: u8 = 4;
pub const ACTIVATE_KIND: u8 = 5;

/// The `Resolve` frame's kind byte: its index in 04's frame table
/// (gx-core `control::FrameKind::Resolve`, which a gx-core test pins equal).
pub const RESOLVE_KIND: u8 = 6;

/// The `Replace` frame's kind byte (gx-core `control::FrameKind::Replace`, pinned equal by a gx-core
/// test). A seat blob withholds its rows when they tell of hidden cards ([`super::withhold_rows`]).
pub const REPLACE_KIND: u8 = 10;

/// The `Choose` frame's kind byte (gx-core `control::FrameKind::Choose`,
/// pinned equal by a gx-core test). A seat blob redacts its pick sets.
pub const CHOOSE_KIND: u8 = 7;

/// Which `Choose` kinds (the low nibble of `ckind`) hold slots in their pick
/// sets, as bitmasks over the kind number (CR 400.2: a seat blob must not tell
/// which hidden cards were offered or chosen). Pinned against gx-core's kinds
/// by a gx-core test.
pub mod choose_pick {
    /// Kinds whose picks are slots: HAND 0, PERMANENT 1, LIBRARY 4, MODAL 5,
    /// OBJECT 8, SET 12. The others answer with masks, an index, a seat or an
    /// amount (PLAYER 15 is a seat).
    pub const OBJECT_KINDS: u16 = 1 << 0 | 1 << 1 | 1 << 4 | 1 << 5 | 1 << 8 | 1 << 12;
    /// Kinds that keep a second slot bitset, their candidates, after the pick
    /// set: LIBRARY 4, OBJECT 8, SET 12.
    pub const FRAMED_KINDS: u16 = 1 << 4 | 1 << 8 | 1 << 12;

    /// The kind (`FrameChoose::kindx`) of the question about a card its player just drew: that it
    /// is asked tells which card it is, so another seat sees no such frame (CR 402.3, 702.94a).
    pub const DRAWN_KIND: u8 = 17;

    /// The stage (`pc`) of the `Game` frame at which players act with the cards of their opening hands: only one who
    /// holds such a card is asked, so another seat sees no such question (CR 103.6, 400.2). Pinned equal to
    /// gx-core's by a test of it, like [`TURNS_PC`].
    pub const OPENING_PC: u16 = 5;
    /// The stage after it: the turns are taken.
    pub const TURNS_PC: u16 = 2;

    /// `ckind` bit of a choice among objects and seats, which has a tail behind its two slot sets.
    pub const MIXED: u8 = 0x20;
    /// The third byte of that tail at a choice of a source of damage (CR 609.7a).
    pub const SOURCE_FLAG: u8 = 1;

    /// The bytes of one slot set of a `Choose` frame in a game of `slots` slots.
    #[must_use]
    pub const fn set_bytes(slots: usize) -> usize {
        slots.div_ceil(8).next_multiple_of(8)
    }

    /// Whether the `Choose` frame `f` is a choice of a source of damage. A free slot in its sets stands for a token
    /// that is gone and still named (CR 609.7a, 113.7a), which every player knows.
    #[must_use]
    pub fn of_source(f: &[u8], slots: usize) -> bool {
        const CKIND: usize = core::mem::offset_of!(super::FrameChoose, ckind);
        let flag = super::FrameChoose::SIZE + 2 * set_bytes(slots) + 2;
        f.get(CKIND).is_some_and(|k| k & MIXED != 0) && f.get(flag) == Some(&SOURCE_FLAG)
    }

    /// Clears, in the slot set `set` of the copy a seat gets, the bit of every slot `i` that is hidden from it, for which
    /// `at(i)` says so, and of every one whose object left the game, whose zone it gives: a card that went with its player
    /// may have been in their hand (CR 402.3, 800.4a), and nothing is done with it. `source`: the set is one of a choice
    /// of a source of damage ([`of_source`]), whose free slots stay. Returns how many it cleared.
    pub fn clear_hidden(
        set: &mut [u8],
        source: bool,
        at: impl Fn(usize) -> Option<(bool, u8)>,
    ) -> usize {
        let mut cleared = 0;
        for (b, byte) in set.iter_mut().enumerate() {
            let mut left = *byte;
            while left != 0 {
                let k = left.trailing_zeros() as usize;
                left &= left - 1;
                let gone = |z: u8| z == crate::zone::NONE && !source;
                if at(b * 8 + k).is_some_and(|(hidden, z)| hidden || gone(z)) {
                    *byte &= !(1 << k);
                    cleared += 1;
                }
            }
        }
        cleared
    }
}

/// The `Resolve` frame's `obj` field byte offset (04-frame-resolve.toml):
/// the resolving stack object a `TargetLki` fold names in `b` (CR 608.2h).
pub const RESOLVE_OBJ: usize = core::mem::offset_of!(FrameResolve, obj);

/// The tail's `collect` byte when no op collects (04-frame-resolve-sets.toml).
pub const COLLECT_NONE: u8 = 0xFF;
/// High bit of `collect` (set by `COLLECT_NEXT` when its operand carries it):
/// skip replacement-added extra tokens (`CREATE_EXTRA`, CR 614.1a).
pub const COLLECT_NO_EXTRA: u8 = 0x80;
/// `COLLECT` byte bit 6: a replacement-added extra token (`CREATE_EXTRA`, CR
/// 614.1a) is collected into the register after the named one.
pub const COLLECT_SPLIT_EXTRA: u8 = 0x40;
/// Bits 3 to 5 of the `collect` byte: what the register collects of its batch. 0, the objects it
/// moves or makes; else the objects it acts on where they are (`COLLECT_*`, CR 608.2c). The register
/// itself is bits 0 to 2.
pub const COLLECT_WHAT: u8 = 0x38;
/// The objects the batch deals damage to (CR 120.3): the rows written, so after prevention and
/// redirection.
pub const COLLECT_DAMAGED: u8 = 0x08;
/// The objects the batch puts counters on (CR 122.1, 122.6): the rows written, so after replacement.
pub const COLLECT_COUNTERED: u8 = 0x10;
/// The register bits of the `collect` byte.
pub const COLLECT_REG: u8 = 0x07;

/// Byte offsets inside a set tail (04-frame-resolve-sets.toml).
pub mod tail {
    use super::FrameResolveSets as T;
    /// `k`: set registers in the tail.
    pub const K: usize = core::mem::offset_of!(T, k);
    /// `collect`: the register the running op collects into.
    pub const COLLECT: usize = core::mem::offset_of!(T, collect);
    /// `lki_n`: target LKI entries after the sets, 0 to 8 (04-frame-resolve-lki.toml).
    pub const LKI_N: usize = core::mem::offset_of!(T, lki_n);
    /// `batch`: the event batch the collect register accepts (u32).
    pub const BATCH: usize = core::mem::offset_of!(T, batch);
    /// `capture`: what the running `MOVE_SET` asked for beside its members, [`CAPTURE_IMAGES`] and [`CAPTURE_ONE`].
    pub const CAPTURE: usize = core::mem::offset_of!(T, capture);
    /// Bit of `capture`: the members' last-known images.
    pub const CAPTURE_IMAGES: u8 = 1;
    /// Bit of `capture`: one card for each melded or merged permanent (CR 713.8e, 731.3).
    pub const CAPTURE_ONE: u8 = 2;
    /// `run`: the targets-pool run of the last batch's member images (u16).
    pub const RUN: usize = core::mem::offset_of!(T, run);
    /// `hurt`: the seats the last collected damage step dealt damage to.
    pub const HURT: usize = core::mem::offset_of!(T, hurt);
    /// `dealt`: how much damage that step dealt (u32).
    pub const DEALT: usize = core::mem::offset_of!(T, dealt);
    /// The first set register.
    pub const SETS: usize = core::mem::offset_of!(T, set);
}

/// The most set registers a tail holds (02: 0 to 6).
pub const MAX_SETS: usize = 6;

/// The innermost `Resolve` frame's target LKI tail (04 "Data"; CR 608.2h).
#[derive(Clone, Copy)]
pub struct LkiTail {
    /// Byte offset of the frame's header in `frames`.
    pub frame: usize,
    /// The frame's `obj` field: the resolving stack object.
    pub obj: u32,
    /// Byte offset of entry 0 in `frames`.
    pub at: usize,
    /// `lki_n`: target LKI entries after the sets, 0 to 8.
    pub n: usize,
}

/// Which slots an event gives a new incarnation, read before its fold.
#[derive(Clone, Copy)]
pub(super) enum Swept {
    /// None, or no set tail is live.
    Nothing,
    /// One slot.
    One(usize),
    /// One slot, whose object stays the object it is and is a member from now on; none for a player.
    Acted(Option<usize>),
    /// The `count` listed slots of the payload at `at` (`LibraryRandomBottom`:
    /// the reordered cards become new objects, CR 701.20d; the unmoved
    /// cards of the library stay the same objects).
    Words { at: usize, count: usize },
}

impl<B: MarkOps> Regions<'_, B> {
    /// The innermost `Resolve` frame with a set tail: the tail's byte offset
    /// and its k. Walks `below` from the top frame, at most `depth` frames.
    pub(super) fn set_tail(&self) -> Option<(usize, usize)> {
        let used = self.control.used as usize;
        if self.control.depth == 0 || used > self.frames.len() {
            return None;
        }
        let mut at = self.control.top as usize;
        for _ in 0..self.control.depth {
            let h = self.frames.get(at..at + frame::HEADER)?;
            let size = u16::from_le_bytes([*h.get(frame::SIZE)?, *h.get(frame::SIZE + 1)?]);
            let below = u16::from_le_bytes([*h.get(frame::BELOW)?, *h.get(frame::BELOW + 1)?]);
            if *h.first()? == RESOLVE_KIND && size as usize > FrameResolve::SIZE {
                let t = at + FrameResolve::SIZE;
                let k = (*self.frames.get(t + tail::K)? as usize).min(MAX_SETS);
                let bytes = (self.slots.len() / 8) * k;
                if t + tail::SETS + bytes > at + size as usize {
                    return None;
                }
                return Some((t, k));
            }
            if below == frame::NONE_BELOW {
                return None;
            }
            at = below as usize;
        }
        None
    }

    /// The innermost `Resolve` frame's target LKI tail, whether or not the
    /// frame has a set tail (CR 608.2h). `None` when there is no `Resolve`
    /// frame, when its size is `FrameResolve::SIZE` (no tail at all), when
    /// `lki_n` is 0, or when the entries would run past the frame's end.
    pub fn target_lki_tail(&self) -> Option<LkiTail> {
        let used = self.control.used as usize;
        if self.control.depth == 0 || used > self.frames.len() {
            return None;
        }
        let mut at = self.control.top as usize;
        for _ in 0..self.control.depth {
            let h = self.frames.get(at..at + frame::HEADER)?;
            let size = u16::from_le_bytes([*h.get(frame::SIZE)?, *h.get(frame::SIZE + 1)?]);
            let below = u16::from_le_bytes([*h.get(frame::BELOW)?, *h.get(frame::BELOW + 1)?]);
            if *h.first()? == RESOLVE_KIND {
                if size as usize <= FrameResolve::SIZE {
                    return None;
                }
                let t = at + FrameResolve::SIZE;
                let n = *self.frames.get(t + tail::LKI_N)? as usize;
                if n == 0 {
                    return None;
                }
                let k = (*self.frames.get(t + tail::K)? as usize).min(MAX_SETS);
                let obj = self.frames.get(at + RESOLVE_OBJ..at + RESOLVE_OBJ + 4)?;
                let entry = t + tail::SETS + k * (self.slots.len() / 8);
                let end = at + size as usize;
                if end > self.frames.len() || entry + Lki::SIZE * n > end {
                    return None;
                }
                return Some(LkiTail {
                    frame: at,
                    obj: u32::from_le_bytes(obj.try_into().ok()?),
                    at: entry,
                    n,
                });
            }
            if below == frame::NONE_BELOW {
                return None;
            }
            at = below as usize;
        }
        None
    }

    /// The slots `ev` gives a new incarnation, read before the fold.
    pub(super) fn swept(&self, kind: K, ev: &Event, payload: &[u16]) -> Swept {
        if self.control.depth == 0 {
            return Swept::Nothing;
        }
        let slot = |a: u32| crate::store::resolve(self.slots, ObjRef::from_u32(a));
        let one = match kind {
            K::ZoneMove if ev.cause == Cause::Create as u8 => Some(ObjRef::from_u32(ev.a).slot),
            K::PushAbility => Some(ObjRef::from_u32(ev.a).slot),
            K::ZoneMove | K::PushSpell | K::PopStack => slot(ev.a),
            K::Draw => {
                let s = ev.seat() as usize;
                if s >= self.n {
                    return Swept::Nothing;
                }
                let lib = zone::library(s);
                zone::cards(
                    self.order,
                    self.zones,
                    self.index,
                    self.slots,
                    (lib, self.n),
                )
                .next()
            }
            // A shuffle moves no card out of its zone (CR 701.24a), so a set
            // member stays the same object: `fold_shuffle` carries the bits
            // to the card's new position (`follow_shuffle`), not the sweep.
            K::LibraryRandomBottom => {
                let at = ev.c() as usize;
                let count = payload.get(at).map_or(0, |&c| usize::from(c));
                return if count > 0 && payload.len() >= at + 1 + count {
                    Swept::Words { at, count }
                } else {
                    Swept::Nothing
                };
            }
            K::DamageDealt => {
                // Engine point (CR 120.3, 608.2c): wrong, the set takes what dealt the damage.
                let source = crate::mutant::on("damaged-set-takes-the-source");
                let to = if source { ev.a } else { ev.b };
                return self.acted(COLLECT_DAMAGED, to, ev.c());
            }
            K::AddCounters => return self.acted(COLLECT_COUNTERED, ev.a, ev.c() >> 8),
            _ => None,
        };
        match one {
            Some(s) if (s as usize) < self.slots.len() => Swept::One(s as usize),
            _ => Swept::Nothing,
        }
    }

    /// The object `to` a row acts on where it is, when the live set tail collects the objects rows of
    /// this kind (`what`) act on (CR 608.2c). A row that does nothing (`n` 0) acts on none.
    fn acted(&self, what: u8, to: u32, n: u32) -> Swept {
        let collects = |t| self.frames.get(t + tail::COLLECT).copied();
        let asked = self.set_tail().and_then(|(t, _)| collects(t));
        if n == 0 || asked.is_none_or(|c| c == COLLECT_NONE || c & COLLECT_WHAT != what) {
            return Swept::Nothing;
        }
        let at = crate::store::resolve(self.slots, ObjRef::from_u32(to)).map(usize::from);
        Swept::Acted(at.filter(|&s| s < self.slots.len()))
    }

    /// The four bytes at `at` of a frame.
    fn frame_word(&self, at: usize) -> Option<u32> {
        let b = self.frames.get(at..at + 4)?;
        b.try_into().ok().map(u32::from_le_bytes)
    }

    /// Whether `ev` is of the batch the tail at `t` collects.
    fn collected(&self, t: usize, ev: &Event) -> bool {
        self.frame_word(t + tail::BATCH) == Some(u32::from(ev.batch))
    }

    /// The seats hurt and the damage dealt after the damage row `ev`, for the tail at `t` (CR 120.3): a
    /// player it hit, and the amount whatever it hit. `None` for any other row: counters put are collected too.
    fn tally(&self, t: usize, ev: &Event) -> Option<(u8, u32)> {
        // Engine point: a step that puts counters counts as one that deals damage.
        let any = crate::mutant::on("counters-put-count-as-dealt");
        if !(any || ev.kind == K::DamageDealt as u8) || !self.collected(t, ev) {
            return None;
        }
        let seat = 1u8.checked_shl(ev.b).filter(|_| (ev.b as usize) < self.n);
        // Engine point: with one player hit, all were.
        let every = seat.is_some() && crate::mutant::on("hurt-seats-are-every-seat");
        let seat = if every { u8::MAX } else { seat.unwrap_or(0) };
        let hurt = *self.frames.get(t + tail::HURT)? | seat;
        // Engine point: the last row's amount is taken for the sum.
        let last = crate::mutant::on("dealt-keeps-the-last");
        let dealt = if last {
            0
        } else {
            self.frame_word(t + tail::DEALT)?
        };
        Some((hurt, dealt.saturating_add(ev.c())))
    }

    /// The bit slot `si` should hold in register `i` of the tail at `t`
    /// after event `ev` (02 "Set registers" algorithm).
    fn wanted(&self, t: usize, i: usize, ev: &Event, acted: bool) -> bool {
        let Some(raw) = self.frames.get(t + tail::COLLECT).copied() else {
            return false;
        };
        if raw == COLLECT_NONE || (raw & COLLECT_WHAT != 0) != acted {
            return false;
        }
        let extra = ev.event_kind() == Some(K::ZoneMove)
            && ev.cause == Cause::Create as u8
            && ev.flags() & CREATE_EXTRA == CREATE_EXTRA;
        let split = raw & COLLECT_SPLIT_EXTRA != 0 && extra;
        let reg = (raw & COLLECT_REG) + u8::from(split);
        reg == i as u8
            && self.collected(t, ev)
            && !(ev.event_kind() == Some(K::ZoneMove)
                && ((moves::may_be_uncollected(ev.cause) && ev.flags() & NO_COLLECT != 0)
                    || (raw & COLLECT_NO_EXTRA != 0 && extra)))
    }

    /// Slots `w` names: their count.
    fn swept_len(&self, w: Swept) -> usize {
        match w {
            Swept::Nothing => 0,
            Swept::One(_) => 1,
            Swept::Acted(at) => usize::from(at.is_some()),
            Swept::Words { count, .. } => count,
        }
    }

    /// The `p`th slot `w` names.
    fn swept_at(&self, w: Swept, p: usize, payload: &[u16]) -> Option<usize> {
        match w {
            Swept::Nothing => None,
            Swept::One(si) => Some(si),
            Swept::Acted(at) => at,
            Swept::Words { at, .. } => payload
                .get(at + 1 + p)
                .map(|&si| usize::from(si))
                .filter(|&si| si < self.slots.len()),
        }
    }

    /// Carries every set register's bits through a shuffle of the library
    /// whose slots start at `start` (`len` of them): position `p` now holds
    /// the card that was at `order[p]` (CR 701.24a: the cards stay in the
    /// library, so a member is the same object; CR 400.7 clears a bit only
    /// when the card changes zone). Returns whether a frame byte was written.
    pub(super) fn follow_shuffle(
        &mut self,
        (start, len): (usize, usize),
        order: &[u16],
        batch: u16,
    ) -> Result<bool, EmitError> {
        let Some((t, k)) = self.set_tail() else {
            return Ok(false);
        };
        let bytes = self.slots.len() / 8;
        let mut wrote = false;
        // Engine point: the shuffle drops every member instead (CR 701.24a).
        let drop = crate::mutant::on("shuffle-drops-set-members");
        for i in 0..k {
            let base = t + tail::SETS + i * bytes;
            let has = |r: &Self, si: usize| {
                r.frames
                    .get(base + si / 8)
                    .is_some_and(|b| b & (1 << (si % 8)) != 0)
            };
            let mut old = [false; MAX_SHUFFLE];
            for (p, o) in old.iter_mut().enumerate().take(len) {
                let Some(&si) = self.order.get(start + p) else {
                    return Err(EmitError::BadOperand(K::Shuffle));
                };
                *o = has(self, si as usize);
            }
            for (p, &from) in order.iter().enumerate().take(len) {
                let Some(&si) = self.order.get(start + p) else {
                    return Err(EmitError::BadOperand(K::Shuffle));
                };
                let si = si as usize;
                let want = !drop && old.get(from as usize).copied().unwrap_or(false);
                if want == has(self, si) {
                    continue;
                }
                let at = base + si / 8;
                if self.mb.is_open() {
                    self.save_frames(at, 1, batch)?;
                }
                if let Some(b) = self.frames.get_mut(at) {
                    *b ^= 1 << (si % 8);
                    wrote = true;
                }
            }
        }
        Ok(wrote)
    }

    /// Register `i`'s byte for slot `si` in the tail at `t`, its bit, and
    /// whether the bit must change after `ev`. An object that is only acted on (`acted`) loses none.
    fn sweep_bit(
        &self,
        (t, i): (usize, usize),
        si: usize,
        ev: &Event,
        acted: bool,
    ) -> Option<(usize, u8, bool)> {
        let at = t + tail::SETS + i * (self.slots.len() / 8) + si / 8;
        let bit = 1u8 << (si % 8);
        let want = self.wanted(t, i, ev, acted);
        let has = self.frames.get(at)? & bit != 0;
        (has != want && (want || !acted)).then_some((at, bit, want))
    }

    /// Saves the prior byte of every tail bit the sweep of `w` will change
    /// (the frame-write rule), before the fold writes anything.
    #[inline(always)]
    pub(super) fn sweep_save(
        &mut self,
        w: Swept,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let Some((t, k)) = self.set_tail() else {
            return Ok(());
        };
        let acted = matches!(w, Swept::Acted(_));
        if acted && self.tally(t, ev).is_some() {
            self.save_frames(t + tail::HURT, 1, ev.batch)?;
            self.save_frames(t + tail::DEALT, 4, ev.batch)?;
        }
        for p in 0..self.swept_len(w) {
            let Some(si) = self.swept_at(w, p, payload) else {
                continue;
            };
            for i in 0..k {
                if let Some((at, _, _)) = self.sweep_bit((t, i), si, ev, acted) {
                    self.save_frames(at, 1, ev.batch)?;
                }
            }
        }
        Ok(())
    }

    /// Writes the sweep of `w` once its fold succeeded.
    /// Returns whether it wrote a frame byte (then `CONTROL` is bumped).
    #[inline(always)]
    pub(super) fn sweep_put(&mut self, w: Swept, ev: &Event, payload: &[u16]) -> bool {
        let Some((t, k)) = self.set_tail() else {
            return false;
        };
        let mut wrote = false;
        let acted = matches!(w, Swept::Acted(_));
        if acted && let Some((hurt, dealt)) = self.tally(t, ev) {
            if let Some(b) = self.frames.get_mut(t + tail::HURT) {
                *b = hurt;
            }
            if let Some(b) = self.frames.get_mut(t + tail::DEALT..t + tail::DEALT + 4) {
                b.copy_from_slice(&dealt.to_le_bytes());
            }
            wrote = true;
        }
        for p in 0..self.swept_len(w) {
            let Some(si) = self.swept_at(w, p, payload) else {
                continue;
            };
            for i in 0..k {
                if let Some((at, bit, want)) = self.sweep_bit((t, i), si, ev, acted)
                    && let Some(b) = self.frames.get_mut(at)
                {
                    wrote = true;
                    if want {
                        *b |= bit;
                    } else {
                        *b &= !bit;
                    }
                }
            }
        }
        wrote
    }
}
