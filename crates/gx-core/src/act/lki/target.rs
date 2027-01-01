//! `gx-core::act::lki::target`: last-known information for a resolving stack
//! object's targets (CR 608.2h, 400.7).
//!
//! A `Resolve` frame whose object has an object-capable target carries an LKI
//! tail after its set tail (04-frame-resolve-lki.toml): one 64-byte `lki.toml`
//! image per target, all zero until that target leaves. When a batch moves
//! target *i* of the innermost `Resolve` frame's object, [`target_watching`]
//! asks for a capture, [`record`] packs the pre-batch image with `pack_pending_lki`
//! (as pending-trigger LKI does) and `emit_snaps` writes it with one `TargetLki`
//! row before the batch's `ZoneMove` rows. [`held_target_lki`] answers a stale
//! ref from the tail, which every `held_lki*` reader falls back to.
//!
//! The resolving object is the innermost `Resolve` frame's `obj`, never the top
//! of the stack: a spell cast during resolution sits above it (CR 608.2g).
//!
//! Cost: [`target_watching`] runs only after the existing source-LKI tests and
//! stops at one frame-header read when the frame has no tail. The capture and
//! the read are `#[cold]`.

use gx_state::event::emit::{LkiTail, TRIG_LKI_WORDS, lki_from_bytes};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::zone;

use crate::act::ActError;

/// The most target LKI entries a `Resolve` frame holds (`lki_n`, at most 8).
pub(super) const MAX_TARGETS: usize = 8;

/// One captured target image: tail entry `i` and its 36-word staged `Lki`
/// (CR 608.2h).
#[derive(Clone, Copy)]
pub(in crate::act) struct TargetSnap {
    pub(in crate::act) i: u8,
    pub(in crate::act) lki_words: [u16; TRIG_LKI_WORDS],
}

impl TargetSnap {
    pub(in crate::act) const ZERO: Self = Self {
        i: 0,
        lki_words: [0; TRIG_LKI_WORDS],
    };
}

/// Emits `TargetLki` for every captured target image inside the batch's undo
/// guard, before the batch's `ZoneMove` rows run (CR 608.2h): `b` is the
/// resolving object, `c` the tail entry, and the staged image is the row's
/// payload at offset 0.
pub(super) fn emit_target_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    obj: u32,
    targets: &[TargetSnap],
    batch: u16,
) -> Result<(), ActError> {
    for ts in targets {
        let ev = Event::new(K::TargetLki, batch)
            .with_b(obj)
            .with_c(u32::from(ts.i));
        emit::<J, L, G>(g, d, log, &ev, &ts.lki_words)
            .map_err(|err| ActError::Emit { row: 0, err })?;
    }
    Ok(())
}

/// The innermost `Resolve` frame's tail, its object's target run read out, and
/// each entry's `old` (0: not written yet).
pub(super) struct TargetTail {
    tail: LkiTail,
    run: [u32; MAX_TARGETS],
    olds: [u32; MAX_TARGETS],
    n: usize,
}

impl TargetTail {
    /// The resolving stack object the tail belongs to.
    pub(super) fn obj(&self) -> u32 {
        self.tail.obj
    }

    /// Tail entry `i` holding the unwritten image of moving object `a`, if any
    /// (`a` is a run word and entry `i` is still zero). A first capture wins:
    /// a written entry never matches again, so the fold sees one row per entry.
    fn index_of(&self, a: u32) -> Option<u8> {
        (0..self.n)
            .find(|&i| self.run.get(i) == Some(&a) && self.olds.get(i) == Some(&0))
            .map(|i| i as u8)
    }
}

/// The innermost `Resolve` frame's LKI tail, with its object's targets run (or
/// the frame's own live target registers if the resolving object already left
/// the stack or its slot was reused; CR 608.2h, 400.7): `None` when the frame
/// has no tail.
pub(super) fn target_tail<G: EmitStore + ?Sized>(g: &mut G) -> Option<TargetTail> {
    let r = g.regions();
    let tail = r.target_lki_tail()?;
    let mut t = TargetTail {
        tail,
        run: [0; MAX_TARGETS],
        olds: [0; MAX_TARGETS],
        n: 0,
    };
    let on_stack = gx_state::store::resolve(r.slots, ObjRef::from_u32(tail.obj))
        .and_then(|si| r.slots.get(usize::from(si)))
        .filter(|s| s.zone == zone::stack(r.n))
        .and_then(|s| stack_word::run(s.targets_at))
        .and_then(|(first, count)| r.targets.get(first..first + count));
    if let Some(words) = on_stack {
        t.n = words.len().min(MAX_TARGETS).min(tail.n);
        for (i, w) in t.run.iter_mut().enumerate().take(t.n) {
            *w = words.get(i).map_or(0, |x| x.to_u32());
        }
    } else {
        let regs_at = tail.frame + core::mem::offset_of!(FrameResolve, regs);
        let dead = *r
            .frames
            .get(tail.frame + core::mem::offset_of!(FrameResolve, dead))?;
        t.n = tail.n.min(MAX_TARGETS);
        for (i, w) in t.run.iter_mut().enumerate().take(t.n) {
            if dead & (1u8 << i) != 0 {
                continue;
            }
            let at = regs_at + 4 * i;
            let val = r
                .frames
                .get(at..at + 4)
                .and_then(|b| b.try_into().ok())
                .map_or(0, u32::from_le_bytes);
            if val >= crate::exec::SEAT_LIMIT {
                *w = val;
            }
        }
    }
    for (i, old) in t.olds.iter_mut().enumerate().take(t.n) {
        let at = t.tail.at + Lki::SIZE * i;
        *old = r
            .frames
            .get(at..at + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
            .unwrap_or(1);
    }
    Some(t)
}

/// Whether a `ZoneMove` or `PopStack` row of this batch removes a target of
/// the innermost `Resolve` frame's object whose tail entry is still empty
/// (CR 608.2h, 701.6a, 113.7): the capture point, before the batch's rows run.
pub(super) fn target_watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let Some(t) = target_tail(g) else {
        return false;
    };
    rows.iter()
        .any(|ev| super::is_target_departure(ev) && t.index_of(ev.a).is_some())
}

/// The pre-batch state of moving object `si` the tail packer reads.
pub(super) struct Packed<'a> {
    pub(super) si: u16,
    pub(super) slot: &'a Slot,
    pub(super) raw: &'a [u8],
    pub(super) host: u32,
    pub(super) ctl: u8,
    /// What the `changed` and `gen` fields of its copy keep ([`super::kept_word`]).
    pub(super) kept: u32,
    /// The object's pre-batch facts word (D-ARCH1).
    pub(super) facts: u64,
}

/// Appends the tail capture of moving object `ev` when it is an unwritten
/// target entry (CR 608.2h): the image `pack_pending_lki` builds from the
/// pre-batch `chars` row of `p`.
pub(super) fn record(
    ev: &Event,
    p: Packed<'_>,
    t: &TargetTail,
    out: &mut [TargetSnap; MAX_TARGETS],
    n: &mut usize,
) {
    let Some(i) = t.index_of(ev.a) else {
        return;
    };
    if out.get(..*n).is_some_and(|s| s.iter().any(|x| x.i == i)) {
        return;
    }
    let Some(dst) = out.get_mut(*n) else {
        return;
    };
    *dst = TargetSnap {
        i,
        lki_words: super::pending::pack_image(ev, &p),
    };
    *n += 1;
}

/// Last-known information of target `v`, which no longer resolves, from the
/// innermost `Resolve` frame's tail (CR 608.2h, 400.7): the first entry whose
/// `old` is `v`. `v == 0` reads nothing, and an empty entry never matches (a
/// skipped `LOAD rK, r{i}` of a dead target register leaves 0 there, which no
/// seat answers).
#[cold]
#[inline(never)]
pub(super) fn held_target_lki<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<Lki> {
    if v == 0 {
        return None;
    }
    let r = g.regions();
    let t = r.target_lki_tail()?;
    for i in 0..t.n {
        let at = t.at + Lki::SIZE * i;
        let b = r.frames.get(at..at + Lki::SIZE)?;
        let l = lki_from_bytes(b);
        if l.old == v {
            return Some(l);
        }
    }
    None
}
