//! Control folds (04): the frame events `FramePush`, `FramePop`, `FrameSet`,
//! the decision events `SetDecision`, `ChoiceMade`, and the turn events
//! `TurnBegin`, `StepBegin`, `StepEnd`, `PriorityTo`, `AddTurn`, `AddStep`,
//! `SkipNext`. Operands are 03's catalogue rows.
//!
//! **Frame journal rule** (03 "Undo marks", 04 "Writes to frames"). The bytes
//! above the control header's `used` are always zero. While a mark is open, a
//! frame write saves the prior bytes of the part of its range that lies below
//! the newest open mark's `used`; bytes at or above it were zero at that mark,
//! and rollback zeroes them. Under a `Cast` or `Activate` mark nothing below
//! the marking frame is written, so the rule saves nothing there; under a
//! caller's mark (`Undo`: search undoes a whole transition in place) the
//! writes below it (the pass counter, a popped `Priority` frame) are saved.
//! The control header and decision record are never journalled: every mark
//! holds them and rollback restores them whole. The turn plan is saved whole
//! (40 B) before each write under a mark.

use super::patch::MAX_PATCHES;
use super::replace_patches::{
    any as has_replace_patches, ids_from_bits, replace_frame_patches, replace_patches_words,
};
use super::target_lki::{MAX_IMAGES, image_patches};
use super::*;
use crate::event::plan_entry;
use crate::facts::TURN_HISTORY;
use crate::store::d07_replacement::ReplaceFrame;
use crate::zone::{pick, put};

mod emit_fast;
pub use emit_fast::{CONTROL_KINDS, emit_control};

/// Frame header byte offsets (04-frame-header.toml).
pub mod frame {
    /// Frame kind.
    pub const KIND: usize = 0;
    /// Header flags.
    pub const FLAGS: usize = 1;
    /// Frame size in bytes, header included, a multiple of 8 (u16).
    pub const SIZE: usize = 2;
    /// The frame's position (u16).
    pub const PC: usize = 4;
    /// Byte offset of the frame underneath (u16).
    pub const BELOW: usize = 6;
    /// Header bytes.
    pub const HEADER: usize = 8;
    /// `below` of the bottom frame.
    pub const NONE_BELOW: u16 = 0xFFFF;
}

/// `FramePush`'s `a` when the frame body starts all zero (no staged payload).
pub const NO_BODY: u32 = u32::MAX;

/// Control header flag: a decision is pending (set by `SetDecision`, cleared by `ChoiceMade`).
pub const DECISION_PENDING: u8 = 1;

/// Control header flag: a `Resolve` frame's registers or a `Replace` frame's rows were blanked for a
/// seat's copy (12 "Redact"); the copy may be inspected, never played on from.
pub const REDACTED_RESOLVE: u8 = 1 << 1;

/// What a staged row does with an object it names ([`withhold_rows`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    /// It names the object as it is.
    Names,
    /// It moves the object, which is another one afterwards (CR 400.7).
    Moves,
    /// This seat draws it: only that seat knows which card it was, wherever the card is since (CR 402.3).
    Draws(u8),
}

/// Zeroes the staged rows of the `Replace` frame `f` (header included) of a store of `slots` slots, with
/// the runs and the payload after them, when they tell of a card that `hides` says is hidden: a row
/// names it (`hides` is told what the row does with the object, [`Row`]), or the
/// payload holds an order of a library (CR 400.2, 401.2). Packed rows are not read, they always go. Returns whether the
/// rows went; such a frame cannot be stepped ([`REDACTED_RESOLVE`]).
pub fn withhold_rows(f: &mut [u8], slots: usize, hides: impl Fn(u32, Row) -> bool) -> bool {
    use core::mem::offset_of;
    // The two applied sets of the generated frame are drawn at four seats (07-replace-frame.toml).
    let drawn = offset_of!(ReplaceFrame, cand) - offset_of!(ReplaceFrame, applied);
    let set = (slots / 4 / 8).next_multiple_of(4);
    let at = |field: usize| field - 2 * drawn + 2 * set;
    let count = at(offset_of!(ReplaceFrame, count));
    let Some(&[k0, k1]) = f.get(count..count + 2) else {
        return false;
    };
    let k = usize::from(u16::from_le_bytes([k0, k1]));
    let packed = f.get(frame::FLAGS).is_some_and(|&b| b != 0);
    let Some(rest) = f.get_mut(at(offset_of!(ReplaceFrame, rows))..) else {
        return false;
    };
    let tells = |b: &[u8; 16]| {
        let ev = Event::from_bytes(b);
        let order = K::Shuffle.mask() | K::LibraryOrder.mask() | K::LibraryRandomBottom.mask();
        let does = match ev.event_kind() {
            Some(K::Draw) => Row::Draws(ev.seat()),
            Some(K::ZoneMove) => Row::Moves,
            _ => Row::Names,
        };
        ev.event_kind().is_some_and(|k| order & k.mask() != 0)
            || hides(ev.a, does)
            || hides(ev.b, Row::Names)
    };
    let told = packed || rest.as_chunks::<16>().0.iter().take(k).any(tells);
    if told {
        rest.fill(0);
    }
    told
}

/// `FramePush`'s `c`: frame kind (bits 0 to 7), size in 8-byte units (bits 8
/// to 19), header flags (bits 20 to 23).
pub const fn frame_bytes(kind: u8, size: usize, flags: u8) -> u32 {
    kind as u32 | ((size / 8) as u32 & 0xfff) << 8 | ((flags & 0xf) as u32) << 20
}

/// `FrameSet`'s `c`: absolute frame-byte offset (bits 0 to 15) and width
/// (bits 16 to 17: 1, 2, 4 or 8 bytes; a value wider than 4 bytes takes its
/// high word from `a`).
pub const fn frame_set(offset: u16, width: usize) -> u32 {
    let w = match width {
        1 => 0,
        2 => 1,
        4 => 2,
        _ => 3,
    };
    offset as u32 | w << 16
}

/// `SetDecision`'s (`a`, `b`): seat, answerer, decision kind and flags in
/// `a`; posing frame offset and action count in `b`.
pub const fn set_decision(
    seat: u8,
    answerer: u8,
    dkind: u8,
    dflags: u8,
    frame: u16,
    count: u16,
) -> (u32, u32) {
    (
        seat as u32 | (answerer as u32) << 8 | (dkind as u32) << 16 | (dflags as u32) << 24,
        frame as u32 | (count as u32) << 16,
    )
}

/// `CONTROL` record targets (region 6).
pub(super) mod target {
    /// The turn plan's 40 bytes.
    pub const TURN_PLAN: u16 = 1;
    /// The frame bytes; the record offset is the frame-byte offset.
    pub const FRAMES: u16 = 2;
}

/// Prior bytes per `CONTROL` frame record (at most 255, padded to 8).
const CHUNK: usize = 248;

pub(super) const fn plan_to_bytes(p: &TurnPlan) -> [u8; TurnPlan::SIZE] {
    let mut b = [0u8; TurnPlan::SIZE];
    let t = p.turn_no.to_le_bytes();
    b[0] = t[0];
    b[1] = t[1];
    b[2] = t[2];
    b[3] = t[3];
    b[4] = p.active;
    b[5] = p.cursor;
    b[6] = p.bits_n_ins;
    b[7] = p.step_no;
    let mut i = 0;
    while i < 8 {
        let s = pick(&p.skips, i, 0).to_le_bytes();
        put(&mut b, 8 + 2 * i, s[0]);
        put(&mut b, 9 + 2 * i, s[1]);
        i += 1;
    }
    i = 0;
    while i < 16 {
        put(&mut b, 24 + i, pick(&p.inserted, i, 0));
        put(&mut b, 40 + i, pick(&p.extra_turns, i, 0));
        i += 1;
    }
    b
}

pub(super) const fn plan_from_bytes(b: &[u8; TurnPlan::SIZE]) -> TurnPlan {
    let mut p = TurnPlan::ZERO;
    p.turn_no = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    p.active = b[4];
    p.cursor = b[5];
    p.bits_n_ins = b[6];
    p.step_no = b[7];
    let mut i = 0;
    while i < 8 {
        let s = u16::from_le_bytes([pick(b, 8 + 2 * i, 0), pick(b, 9 + 2 * i, 0)]);
        put(&mut p.skips, i, s);
        i += 1;
    }
    i = 0;
    while i < 16 {
        put(&mut p.inserted, i, pick(b, 24 + i, 0));
        put(&mut p.extra_turns, i, pick(b, 40 + i, 0));
        i += 1;
    }
    p
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    match b.get(at..at + 2) {
        Some(&[lo, hi]) => u16::from_le_bytes([lo, hi]),
        _ => 0,
    }
}

/// Writes 1, 2, 4, or 8 bytes from `v` into `dst` without calling `memcpy`.
#[inline(always)]
pub(super) fn write_frame_bytes(dst: &mut [u8], v: [u8; 8]) {
    match dst {
        [a] => *a = v[0],
        [a, b] => [*a, *b] = [v[0], v[1]],
        [a, b, c, e] => [*a, *b, *c, *e] = [v[0], v[1], v[2], v[3]],
        [a, b, c, e, f, g, h, i] => [*a, *b, *c, *e, *f, *g, *h, *i] = v,
        _ => dst.copy_from_slice(v.get(..dst.len()).unwrap_or(&[])),
    }
}

/// Out-of-line body of [`Regions::save_frames`] when a mark or savepoint is
/// open and `at < end <= mark_used`: takes only `mb` and `frames` (never
/// `&mut Regions`, so `emit_control_body` keeps `Regions` scalarized and never
/// materializes its 40 fields on the stack).
#[inline(never)]
fn save_frames_open<B: MarkOps>(
    mb: &mut B,
    frames: &[u8],
    at: usize,
    end: usize,
    ev: u16,
) -> Result<(), EmitError> {
    if end - at <= CHUNK {
        let rec = UndoRec {
            region: region::CONTROL,
            len: 0,
            target: target::FRAMES,
            offset: at as u16,
            event: ev,
        };
        mb.push_data(rec, frames.get(at..end).unwrap_or(&[]))?;
        return Ok(());
    }
    let mut p = at;
    while p < end {
        let q = (p + CHUNK).min(end);
        // Straight from the frame bytes: no staging buffer to clear.
        let rec = UndoRec {
            region: region::CONTROL,
            len: 0,
            target: target::FRAMES,
            offset: p as u16,
            event: ev,
        };
        mb.push_data(rec, frames.get(p..q).unwrap_or(&[]))?;
        p = q;
    }
    Ok(())
}

/// Byte offset of `(cursor, bits_n_ins, step_no)` inside `plan_to_bytes`
/// (`StepBegin` writes only `cursor` and `step_no`).
pub(super) const PLAN_STEP_AT: usize = 5;

const _: () = {
    let mut p = TurnPlan::ZERO;
    p.cursor = 0x11;
    p.bits_n_ins = 0x22;
    p.step_no = 0x33;
    let b = plan_to_bytes(&p);
    assert!(b[PLAN_STEP_AT] == 0x11 && b[PLAN_STEP_AT + 1] == 0x22 && b[PLAN_STEP_AT + 2] == 0x33);
};

impl<B: MarkOps> Regions<'_, B> {
    /// The newest open mark's `used`, or 0 with no mark open; an open
    /// savepoint's line when it is higher (03 "Savepoints").
    #[inline(always)]
    fn mark_used(&self) -> usize {
        let n = self.mb.open_marks();
        if n == 0 {
            // A bare savepoint's line (zero with none open).
            return self.mb.save_used();
        }
        let used = self.mb.mark(n - 1).map_or(0, |m| m.used as usize);
        used.max(self.mb.save_used())
    }

    /// Saves frame bytes `at..at + len` below the newest mark's `used` (the rule above).
    #[inline(always)]
    pub(super) fn save_frames(&mut self, at: usize, len: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let limit = self.mark_used();
        if at >= limit {
            return Ok(());
        }
        save_frames_open(self.mb, self.frames, at, (at + len).min(limit), ev)
    }

    /// Saves only the 3-byte `(cursor, bits_n_ins, step_no)` slice of
    /// `TurnPlan` for `StepBegin` (16-byte undo record instead of 64-byte full
    /// `TurnPlan` image).
    #[inline]
    fn save_plan_step(&mut self, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let p = &*self.turn_plan;
        self.save::<{ region::CONTROL }>(
            target::TURN_PLAN,
            PLAN_STEP_AT,
            &[p.cursor, p.bits_n_ins, p.step_no],
            ev,
        )
    }

    #[inline]
    fn save_plan(&mut self, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = plan_to_bytes(self.turn_plan);
        self.save::<{ region::CONTROL }>(target::TURN_PLAN, 0, &b, ev)
    }

    #[inline(always)]
    fn frames_full(&self, need: usize) -> EmitError {
        CapacityExceeded {
            what: Capacity::Frames,
            need: need as u32,
            free: (self.frames.len() - self.control.used as usize) as u32,
        }
        .into()
    }

    /// `FramePush`; `HOLDS` holds the copy patches that a `Replace` frame's rows name (`emit_fast::patches_live`).
    #[inline(always)]
    pub(super) fn fold_frame_push<const HOLDS: bool>(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::FramePush;
        let c = ev.c();
        let size = ((c >> 8) & 0xfff) as usize * 8;
        if size < frame::HEADER {
            return Err(EmitError::BadOperand(k));
        }
        let at = self.control.used as usize;
        if at + size > self.frames.len() || self.control.depth == u8::MAX {
            return Err(self.frames_full(size));
        }
        let words = (size - frame::HEADER) / 2;
        let body = if ev.a == NO_BODY {
            None
        } else {
            let o = ev.a as usize;
            Some(payload.get(o..o + words).ok_or(EmitError::BadOperand(k))?)
        };
        self.save_frames(at, size, ev.batch)?;
        let held = if HOLDS
            && c as u8 == super::sets::REPLACE_KIND
            && let Some(w) = body
        {
            self.replace_push_save(((c >> 20) & 0xf) as u8, w, ev.batch)?
        } else {
            None
        };
        let below = if self.control.depth == 0 {
            frame::NONE_BELOW
        } else {
            self.control.top
        };
        let (hd, rest) = self
            .frames
            .get_mut(at..at + size)
            .and_then(|f| f.split_first_chunk_mut::<{ frame::HEADER }>())
            .ok_or(EmitError::BadOperand(k))?;
        hd[frame::KIND] = (c & 0xff) as u8;
        hd[frame::FLAGS] = ((c >> 20) & 0xf) as u8;
        hd[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        hd[frame::PC..frame::PC + 2].copy_from_slice(&(ev.b as u16).to_le_bytes());
        hd[frame::BELOW..frame::BELOW + 2].copy_from_slice(&below.to_le_bytes());
        match body {
            // `w` is exactly the body's `words` words: one 2-byte chunk each.
            Some(w) => {
                for (b, x) in rest.as_chunks_mut::<2>().0.iter_mut().zip(w) {
                    *b = x.to_le_bytes();
                }
            }
            None => rest.fill(0),
        }
        if HOLDS && let Some(bits) = held {
            self.replace_push_put(bits);
        }
        self.control.top = at as u16;
        self.control.used = (at + size) as u16;
        self.control.depth += 1;
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// Whether the innermost frame holds set images (`SetLki`; CR 608.2h) or target images that keep a patch.
    #[inline(always)]
    pub(super) fn pop_holds_images(&self) -> bool {
        let (top, used) = (self.control.top as usize, self.control.used as usize);
        let size = used.wrapping_sub(top);
        // One test for any other frame: only a resolving one keeps images.
        self.control.depth != 0
            && self.frames.get(top + frame::KIND) == Some(&super::sets::RESOLVE_KIND)
            && (self.frame_set_run(top, size) != 0
                || image_patches(self.frames, top, size) != [0; MAX_IMAGES])
    }

    /// Whether the innermost frame is a waiting replacement, which may hold copy patches.
    #[inline(always)]
    pub(super) fn top_is_replace(&self) -> bool {
        self.control.depth != 0
            && self.frames.get(self.control.top as usize + frame::KIND)
                == Some(&super::sets::REPLACE_KIND)
    }

    /// Validates and journals `+1` on every external store patch that the `Replace` frame with `body` will hold
    /// (CR 707.2, 800.4a); `None` when it holds none.
    #[cold]
    #[inline(never)]
    fn replace_push_save(
        &mut self,
        flags: u8,
        body: &[u16],
        batch: u16,
    ) -> Result<Option<[u64; 4]>, EmitError> {
        let bits = replace_patches_words(self.slots.len(), flags, body);
        if !has_replace_patches(&bits) {
            return Ok(None);
        }
        let mut ids = [0u8; MAX_PATCHES];
        let n = ids_from_bits(bits, &mut ids);
        self.patch_holds_save(ids.get(..n).unwrap_or(&[]), K::FramePush, batch)?;
        Ok(Some(bits))
    }

    /// Writes the validated `+1` on every patch in `bits`.
    #[cold]
    #[inline(never)]
    fn replace_push_put(&mut self, bits: [u64; 4]) {
        let mut ids = [0u8; MAX_PATCHES];
        let n = ids_from_bits(bits, &mut ids);
        for &id in ids.iter().take(n) {
            self.patch_hold_put(id);
        }
    }

    /// Validates and journals `-1` on every external store patch held by a `Replace` frame being
    /// popped (CR 707.2, 800.4a); `None` when it holds none.
    #[cold]
    #[inline(never)]
    fn replace_pop_save(
        &mut self,
        top: usize,
        size: usize,
        batch: u16,
    ) -> Result<Option<[u64; 4]>, EmitError> {
        let bits = replace_frame_patches(self.slots.len(), self.frames, top, size);
        if !has_replace_patches(&bits) {
            return Ok(None);
        }
        let mut ids = [0u8; MAX_PATCHES];
        let n = ids_from_bits(bits, &mut ids);
        self.patch_drops_save(ids.get(..n).unwrap_or(&[]), K::FramePop, batch)?;
        Ok(Some(bits))
    }

    /// Writes the validated `-1` on every patch in `bits`.
    #[cold]
    #[inline(never)]
    fn replace_pop_put(&mut self, bits: [u64; 4]) {
        let mut ids = [0u8; MAX_PATCHES];
        let n = ids_from_bits(bits, &mut ids);
        for &id in ids.iter().take(n) {
            self.patch_drop_put(id);
        }
    }

    /// `FramePop`; `IMAGES` frees the run of set images the frame holds.
    #[inline(always)]
    pub(super) fn fold_frame_pop<const IMAGES: bool>(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::FramePop;
        if self.control.depth == 0 {
            return Err(EmitError::BadOperand(k));
        }
        let (top, used) = (self.control.top as usize, self.control.used as usize);
        if top + frame::HEADER > used || used > self.frames.len() {
            return Err(EmitError::BadOperand(k));
        }
        let size = u16_at(self.frames, top + frame::SIZE) as usize;
        if top + size != used {
            return Err(EmitError::BadOperand(k));
        }
        let below = u16_at(self.frames, top + frame::BELOW);
        let held = self.frame_set_run(top, size) * u16::from(IMAGES);
        let freed = (held != 0)
            .then(|| self.set_lki_free_save(held, k, ev.batch))
            .transpose()?;
        let patches = if IMAGES {
            image_patches(self.frames, top, size)
        } else {
            [0; MAX_IMAGES]
        };
        let copied =
            if IMAGES && self.frames.get(top + frame::KIND) == Some(&super::sets::REPLACE_KIND) {
                self.replace_pop_save(top, size, ev.batch)?
            } else {
                None
            };
        if IMAGES {
            self.patch_drops_save(&patches, k, ev.batch)?;
        }
        if held != 0 {
            // The set images may give back the same patch.
            for p in patches {
                self.patch_chain_save(p, ev.batch)?;
            }
        }
        self.save_frames(top, size, ev.batch)?;
        if let Some(f) = self.frames.get_mut(top..used) {
            f.fill(0);
        }
        if let Some(p) = freed {
            self.set_lki_free_put(p);
        }
        if IMAGES {
            for p in patches {
                self.patch_drop_put(p);
            }
            if let Some(bits) = copied {
                self.replace_pop_put(bits);
            }
        }
        self.control.used = top as u16;
        self.control.top = if below == frame::NONE_BELOW { 0 } else { below };
        self.control.depth -= 1;
        Ok((ObjRef::NONE, Touched::default()))
    }

    #[inline(always)]
    pub(super) fn fold_frame_set(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::FrameSet;
        let c = ev.c();
        let off = (c & 0xffff) as usize;
        let w = 1usize << ((c >> 16) & 3);
        if off + w > self.control.used as usize || c >> 18 != 0 {
            return Err(EmitError::BadOperand(k));
        }
        self.save_frames(off, w, ev.batch)?;
        let v = (ev.b as u64 | (ev.a as u64) << 32).to_le_bytes();
        if let Some(d) = self.frames.get_mut(off..off + w) {
            write_frame_bytes(d, v);
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    #[inline(always)]
    pub(super) fn fold_set_decision(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::SetDecision;
        let [seat, answerer, dkind, dflags] = ev.a.to_le_bytes();
        let (frame, count) = (ev.b as u16, (ev.b >> 16) as u16);
        if seat as usize >= self.n
            || answerer as usize >= self.n
            || self.control.depth == 0
            || frame as usize + frame::HEADER > self.control.used as usize
        {
            return Err(EmitError::BadOperand(k));
        }
        let c = &mut *self.control;
        c.seat = seat;
        c.answerer = answerer;
        c.dkind = dkind;
        c.dflags = dflags;
        c.frame = frame;
        c.count = count;
        c.flags |= DECISION_PENDING;
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << seat | 1 << answerer,
                ..Touched::default()
            },
        ))
    }

    #[inline(always)]
    pub(super) fn fold_choice_made(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let off = ev.c() as usize;
        if off + 4 > self.control.used as usize {
            return Err(EmitError::BadOperand(K::ChoiceMade));
        }
        self.save_frames(off, 4, ev.batch)?;
        if let Some(d) = self.frames.get_mut(off..off + 4) {
            d.copy_from_slice(&ev.b.to_le_bytes());
        }
        self.control.flags &= !DECISION_PENDING;
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// Header byte of the active seat (13-seat-header.toml).
    const ACTIVE: usize = 2;
    /// Header byte of the priority holder.
    const PRIORITY: usize = 3;

    #[inline(always)]
    pub(super) fn fold_priority_to(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let s = self.seat(ev, K::PriorityTo)?;
        let old = self.header.seat_fields[Self::PRIORITY];
        if self.mb.is_open() {
            self.save::<{ region::HEADER }>(0, Self::PRIORITY, &[old], ev.batch)?;
        }
        self.header.seat_fields[Self::PRIORITY] = s as u8;
        Ok((
            ObjRef::NONE,
            Touched {
                seats: (1 << s)
                    | if usize::from(old) < self.n {
                        1 << old
                    } else {
                        0
                    },
                ..Touched::default()
            },
        ))
    }

    /// `TurnBegin` (CR 500.1, 500.7): the active seat and the priority holder
    /// become `seat`; the plan starts a turn (`turn_no` + 1, `active`, the
    /// cursor and this turn's inserted steps reset). With `flags` bit 0 the
    /// turn is the newest queued extra turn, which must be `seat`'s, and
    /// leaves the queue.
    pub(super) fn fold_turn_begin(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::TurnBegin;
        let s = self.seat(ev, k)?;
        let extra = ev.flags() & 1 != 0;
        let mut p = *self.turn_plan;
        if extra {
            dequeue(&mut p, s, k)?;
        }
        let old = self.header.seat_fields[Self::ACTIVE] as usize;
        // Every save comes before the first store write, so a refused save
        // leaves the store as it was (D4).
        self.save_header(Self::ACTIVE, 2, ev.batch)?;
        self.save_plan(ev.batch)?;
        // CR 732.2: the turn ending leaves the spells its active seat cast, for
        // the untap step's day and night check; read before the tallies clear.
        let cast = self
            .history
            .get(old)
            .and_then(|r| r.get(tally::CASTS))
            .map_or(0, |&v| u8::try_from(v).unwrap_or(u8::MAX));
        let most = self.most_cast(cast);
        if cast != self.header.spells_prev_active || most != self.header.spells_prev_max {
            self.save_header(header_at::SPELLS_PREV_ACTIVE, 2, ev.batch)?;
        }
        self.clear_sick_save(s, ev.batch)?;
        // CR 305.2: the seat's lands played this turn start at zero.
        let lands = self.seats.get(s).map_or(0, |x| x.lands_played);
        if lands != 0 {
            self.save_seat(s, seat_at::LANDS_PLAYED, 1, ev.batch)?;
        }
        // CR 603.2h: a once-each-turn row off the stack is spent (08 "Lifetimes").
        let swept = self.marks_sweep_save(Some(super::triggers::Sweep::Spent), ev.batch)?;
        // This-turn tallies and the seats attacked this turn start again.
        let fresh = self.this_turn_save(ev.batch)?;
        self.header.spells_prev_active = cast;
        self.header.spells_prev_max = most;
        self.header.seat_fields[Self::ACTIVE] = s as u8;
        self.header.seat_fields[Self::PRIORITY] = s as u8;
        p.turn_no = p.turn_no.wrapping_add(1);
        p.active = s as u8;
        p.cursor = 0;
        p.set_n_ins(0);
        p.inserted = [0; 16];
        *self.turn_plan = p;
        self.clear_sick(s);
        self.marks_sweep_put(swept);
        self.this_turn_put(fresh);
        if let Some(x) = self.seats.get_mut(s) {
            x.lands_played = 0;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: (1 << s)
                    | if old < self.n { 1 << old } else { 0 }
                    | u16::from(fresh.0)
                    | u16::from(fresh.1),
                controlled: Some(s as u8),
                ..Touched::default()
            },
        ))
    }

    /// Journals what [`Self::this_turn_put`] clears: every non-zero
    /// this-turn tally (ids below [`tally::HISTORY_FROM`] but the commander
    /// casts, which count for the game, CR 903.8) of every seat, and the
    /// combat header when a seat attacked this turn. Returns the seats whose
    /// tallies it will clear and the seats whose attacked-seats byte it will
    /// clear, each as a seat mask. Cost: each seat's 60 tallies are read as
    /// 15 u64 words and a zero word is skipped; a save only for a non-zero
    /// tally and only when a mark is open.
    fn this_turn_save(&mut self, ev: u16) -> Result<(u8, u8), EmitError> {
        let open = self.mb.is_open();
        let (mut tallies, mut attacked) = (0u8, 0u8);
        for s in 0..self.history.len().min(self.n).min(8) {
            for w in 0..tally::HISTORY_FROM / 4 {
                let Some(c) =
                    (self.history.get(s)).and_then(|r| r.as_chunks::<4>().0.get(w).copied())
                else {
                    continue;
                };
                if c == [0; 4] {
                    continue;
                }
                for (k, v) in c.into_iter().enumerate() {
                    let id = 4 * w + k;
                    if v != 0 && id != tally::COMMANDER_CASTS {
                        if open {
                            self.save_tally(s, id, ev)?;
                        }
                        tallies |= 1 << s;
                    }
                }
            }
        }
        let at = super::combat::at::ATTACKED_SEATS;
        for s in 0..self.n.min(8) {
            if self.combat.get(at + s).is_some_and(|&x| x != 0) {
                attacked |= 1 << s;
            }
        }
        let has_phase = self
            .combat
            .get(super::combat::at::PHASE_IX)
            .is_some_and(|&x| x != 0);
        if attacked != 0 || has_phase {
            self.save_combat_header(ev)?;
        }
        Ok((tallies, attacked))
    }

    /// Clears what [`Self::this_turn_save`] journalled: the words of the
    /// seats it named that are not zero already.
    fn this_turn_put(&mut self, (tallies, attacked): (u8, u8)) {
        for s in 0..self.history.len().min(8) {
            if tallies & (1 << s) == 0 {
                continue;
            }
            let Some(row) = self.history.get_mut(s) else {
                continue;
            };
            for (w, c) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
                .take(tally::HISTORY_FROM / 4)
            {
                if *c == [0; 4] {
                    continue;
                }
                // Engine point: a watched filter's tally (ids 24 and up,
                // #4400) is never cleared as a turn begins.
                if 4 * w >= 24 && crate::mutant::on("watch-never-cleared") {
                    continue;
                }
                let keep = tally::COMMANDER_CASTS.checked_sub(4 * w).filter(|&k| k < 4);
                let kept = keep.and_then(|k| c.get(k).copied());
                *c = [0; 4];
                if let (Some(k), Some(v)) = (keep, kept)
                    && let Some(x) = c.get_mut(k)
                {
                    *x = v;
                }
            }
        }
        let at = super::combat::at::ATTACKED_SEATS;
        for s in 0..8 {
            if attacked & (1 << s) != 0
                && let Some(b) = self.combat.get_mut(at + s)
            {
                *b = 0;
            }
        }
        if let Some(p) = self.combat.get_mut(super::combat::at::PHASE_IX) {
            *p = 0;
        }
    }

    /// Journals the status of every summoning-sick permanent seat `s`
    /// controls, and every permanent's facts word with a this-turn history
    /// flag (the bits [`Self::clear_sick`] writes).
    fn clear_sick_save(&mut self, s: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let bf = zone::battlefield(self.n);
        // Only permanents on the battlefield can clear summoning sickness (CR 302.6).
        let len = zone::segment(self.order, self.zones, self.index, bf).len();
        for k in 0..len {
            let Some(&si) = zone::segment(self.order, self.zones, self.index, bf).get(k) else {
                break;
            };
            let i = usize::from(si);
            let sick = self
                .slots
                .get(i)
                .is_some_and(|x| x.controller() as usize == s && x.status & status::SICK != 0);
            if sick {
                self.save_slot(i, slot_at::STATUS, 2, ev)?;
            }
            if self
                .facts
                .get(i)
                .is_some_and(|&w| w & TURN_HISTORY.mask() != 0)
            {
                self.save_facts(i, ev)?;
            }
        }
        Ok(())
    }

    /// CR 302.6: as seat `s`'s turn begins, every permanent it controls has
    /// been under its control continuously since then (`CONTROL_SINCE`).
    /// Every permanent's this-turn history flags clear (CR 500.1).
    fn clear_sick(&mut self, s: usize) {
        let bf = zone::battlefield(self.n);
        for &si in zone::segment(self.order, self.zones, self.index, bf) {
            let i = usize::from(si);
            if let Some(x) = self.slots.get_mut(i)
                && x.controller() as usize == s
            {
                x.status &= !status::SICK;
            }
            if let Some(w) = self.facts.get_mut(i) {
                *w &= !TURN_HISTORY.mask();
            }
        }
    }

    /// `DropTurn` (CR 500.11, 800.4j): the newest queued extra turn, which
    /// must be `seat`'s, leaves the queue with no `TurnBegin`: it is skipped,
    /// or its seat has left the game. The turn number does not move.
    pub(super) fn fold_drop_turn(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::DropTurn;
        let s = self.seat(ev, k)?;
        let mut p = *self.turn_plan;
        dequeue(&mut p, s, k)?;
        self.save_plan(ev.batch)?;
        *self.turn_plan = p;
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `StepBegin` moves the plan's cursor to step `c` (CR 500.1); `StepEnd`
    /// writes no store bytes (the step lives in the `Step` frame) and exists
    /// for listeners and the `TURN` generation (500.2).
    #[inline]
    pub(super) fn fold_step(
        &mut self,
        ev: &Event,
        begin: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = if begin { K::StepBegin } else { K::StepEnd };
        let step = ev.c();
        if step > 0xff {
            return Err(EmitError::BadOperand(k));
        }
        let mut t = Touched::default();
        if begin {
            self.save_plan_step(ev.batch)?;
            // The combat header's save may refuse: it runs before the plan's
            // write (D4). `COMBAT` is bumped only
            // when the header was cleared (`emit`'s `COND_COMBAT`).
            if step == super::combat::BEGIN_COMBAT {
                t.combat = self.combat_begins(ev)?;
            }
            self.turn_plan.cursor = step as u8;
            self.turn_plan.step_no = self.turn_plan.step_no.wrapping_add(1);
        }
        Ok((ObjRef::NONE, t))
    }

    /// `AddTurn` (CR 500.7): queues an extra turn for `seat`, newest first;
    /// `flags` are the entry's flags. A ninth is a capacity stall.
    pub(super) fn fold_add_turn(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let s = self.seat(ev, K::AddTurn)?;
        let n = self.turn_plan.n_extra();
        if n >= 8 {
            return Err(plan_full(n));
        }
        self.save_plan(ev.batch)?;
        let p = &mut *self.turn_plan;
        p.extra_turns.copy_within(0..14, 2);
        p.extra_turns[0] = s as u8;
        p.extra_turns[1] = ev.flags();
        p.set_n_extra(n + 1);
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `AddStep` (CR 500.8 to 500.10): adds, splits or drops entries of the
    /// plan ([`plan_entry`]). A ninth entry is a capacity stall.
    pub(super) fn fold_add_step(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let edit =
            plan_entry::edit(ev.flags(), ev.c(), ev.b).ok_or(EmitError::BadOperand(K::AddStep))?;
        let mut inserted = self.turn_plan.inserted;
        let n = plan_entry::apply(&mut inserted, self.turn_plan.n_ins(), edit)
            .map_err(|need| plan_full(need - 1))?;
        self.save_plan(ev.batch)?;
        self.turn_plan.inserted = inserted;
        self.turn_plan.set_n_ins(n);
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `SkipNext` (CR 500.11, 614.10a, 725.1, 725.2): increments the 3-bit skip
    /// counter for kind `c` (0 to 4: untap, upkeep, draw, combat, turn;
    /// an eighth pending skip is a capacity error, never a lost one); `flags` bit 0 decrements it by 1 instead (one skip
    /// occurrence used up). Kinds 5 (`END_TURN`) and 6 (`END_COMBAT`) set (or,
    /// with `flags` bit 0, clear) the spare bit 15 of `skips[0]` or `skips[1]`
    /// as the pending-end mark for CR 725.1 and 725.2. `seat` must be in the game.
    pub(super) fn fold_skip_next(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        // CR 500.11, 614.10a: each skip stacks for that player's next occurrences.
        let k = K::SkipNext;
        let s = self.seat(ev, k)?;
        let kind = ev.c();
        if kind == 5 || kind == 6 {
            let idx = (kind - 5) as usize;
            self.save_plan(ev.batch)?;
            let m = self
                .turn_plan
                .skips
                .get_mut(idx)
                .ok_or(EmitError::BadOperand(k))?;
            if ev.flags() & 1 != 0 {
                *m &= !(1u16 << 15);
            } else {
                *m |= 1u16 << 15;
            }
            return Ok((ObjRef::NONE, Touched::default()));
        }
        if kind >= 5 || s >= self.turn_plan.skips.len() {
            return Err(EmitError::BadOperand(k));
        }
        self.save_plan(ev.batch)?;
        let m = self
            .turn_plan
            .skips
            .get_mut(s)
            .ok_or(EmitError::BadOperand(k))?;
        let shift = kind * 3;
        let cur = (*m >> shift) & 7;
        let next = if ev.flags() & 1 != 0 {
            cur.saturating_sub(1)
        } else {
            // CR 614.10a: none of them may be lost.
            match cur {
                7 => return Err(plan_full(7)),
                n => n + 1,
            }
        };
        *m = (*m & !(7 << shift)) | (next << shift);
        Ok((ObjRef::NONE, Touched::default()))
    }
}

/// Takes the newest queued extra turn off `p`'s queue; it must be seat
/// `s`'s (`TurnBegin` with flags 1, `DropTurn`).
fn dequeue(p: &mut TurnPlan, s: usize, k: K) -> Result<(), EmitError> {
    if p.n_extra() == 0 || p.extra_turns.first().copied() != Some(s as u8) {
        return Err(EmitError::BadOperand(k));
    }
    p.extra_turns.copy_within(2.., 0);
    if let Some(t) = p.extra_turns.get_mut(14..) {
        t.fill(0);
    }
    p.set_n_extra(p.n_extra() - 1);
    Ok(())
}

fn plan_full(n: u8) -> EmitError {
    CapacityExceeded {
        what: Capacity::TurnPlan,
        need: n as u32 + 1,
        free: 0,
    }
    .into()
}
