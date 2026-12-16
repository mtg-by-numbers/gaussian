//! `SetLki` (04 "Data"; CR 608.2h, 400.7j): the collecting set's last-known images, held in a
//! targets-pool run the `Resolve` frame's set tail names (`run`). Cause 0: entry `b` of a run
//! of `c` gets the image at `a`; entry 0 allocates the run. Cause 1 frees the rows and the
//! run, as `FramePop` does. A full pool is a capacity stall; every save precedes the writes.

use super::group::{GroupRelease, LkiDeltas};
use super::lki::lki_img_patch_fresh;
use super::*;
use crate::event::emit::control::frame;
use crate::event::emit::sets::{COLLECT_NONE, RESOLVE_KIND, tail};
use crate::store::d04_control_stack::FrameResolve;

impl<B: MarkOps> Regions<'_, B> {
    /// The set tail's `run` word and its byte offset.
    fn set_run_word(&self, t: usize) -> Option<(usize, u16)> {
        let at = t + tail::RUN;
        let b = self.frames.get(at..at + 2)?;
        Some((at, u16::from_le_bytes([*b.first()?, *b.get(1)?])))
    }

    /// Whether `batch` is the collecting set's and asked for images (`capture` 1).
    pub fn set_captures(&self, batch: u16) -> bool {
        let Some((t, _)) = self.set_tail() else {
            return false;
        };
        let at = |o: usize| self.frames.get(t + o).copied();
        let b = self.frames.get(t + tail::BATCH..t + tail::BATCH + 2);
        at(tail::CAPTURE) == Some(1)
            && at(tail::COLLECT).is_some_and(|c| c != COLLECT_NONE)
            && b.and_then(|b| b.try_into().ok()).map(u16::from_le_bytes) == Some(batch)
    }

    /// Whether slot `si` is in set register `reg` of the innermost set tail.
    pub fn set_has(&self, reg: usize, si: usize) -> bool {
        let Some((t, k)) = self.set_tail() else {
            return false;
        };
        let len = self.slots.len() / 8;
        reg < k
            && self
                .frames
                .get(t + tail::SETS + reg * len + si / 8)
                .is_some_and(|b| b & (1 << (si % 8)) != 0)
    }

    /// The pool run of the set's images, as `(first, count)`.
    pub fn set_lki_run(&self) -> Option<(usize, usize)> {
        let (t, _) = self.set_tail()?;
        stack_word::run(self.set_run_word(t)?.1)
    }

    /// Journals the release of run `word`; [`Self::set_lki_free_put`] writes.
    pub(in crate::event::emit) fn set_lki_free_save(
        &mut self,
        word: u16,
        k: K,
        batch: u16,
    ) -> Result<(LkiDeltas, GroupRelease), EmitError> {
        let mut deltas = LkiDeltas::EMPTY;
        self.push_group_lki(word, &mut deltas, None)?;
        self.lki_deltas_release_save(&deltas, 0, k, batch)?;
        let run = self.group_run_free_save(word, batch)?;
        Ok((deltas, run))
    }

    /// Writes what [`Self::set_lki_free_save`] planned.
    pub(in crate::event::emit) fn set_lki_free_put(&mut self, plan: (LkiDeltas, GroupRelease)) {
        self.lki_deltas_release_put(&plan.0);
        self.group_run_free_put(plan.1);
    }

    /// The run word of the `Resolve` frame at `top` (the one test a `FramePop` pays).
    #[inline(always)]
    pub(in crate::event::emit) fn frame_set_run(&self, top: usize, size: usize) -> u16 {
        let at = top + FrameResolve::SIZE + tail::RUN;
        if size <= FrameResolve::SIZE
            || self.frames.get(top + frame::KIND) != Some(&RESOLVE_KIND)
            || at + 2 > top + size
        {
            return 0;
        }
        self.frames
            .get(at..at + 2)
            .and_then(|b| b.try_into().ok())
            .map_or(0, u16::from_le_bytes)
    }

    /// `SetLki` cause 1: frees the collecting set's images.
    fn fold_set_lki_drop(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let (t, _) = self.set_tail().ok_or(EmitError::Stale(ev.b))?;
        let (at, word) = self.set_run_word(t).ok_or(EmitError::Stale(ev.b))?;
        if word == 0 {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let plan = self.set_lki_free_save(word, K::SetLki, ev.batch)?;
        self.save_frames(at, 2, ev.batch)?;
        self.set_lki_free_put(plan);
        if let Some(d) = self.frames.get_mut(at..at + 2) {
            d.fill(0);
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// The run entry `i` of `n` lands in: a fresh one (entry 0), or the live one.
    fn set_lki_first(&self, i: usize, n: usize, word: u16) -> Result<usize, EmitError> {
        let bad = EmitError::BadOperand(K::SetLki);
        if i == 0 {
            return if word == 0 {
                self.find_run(n)
            } else {
                Err(bad)
            };
        }
        match stack_word::run(word) {
            Some((f, c))
                if c == n
                    && self.targets.get(f + i) == Some(&ObjRef::from_u32(stack_word::UNCHOSEN)) =>
            {
                Ok(f)
            }
            _ => Err(bad),
        }
    }

    /// `SetLki` cause 0 (see the module doc).
    pub(in crate::event::emit) fn fold_set_lki(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        if ev.cause == 1 {
            return self.fold_set_lki_drop(ev);
        }
        let bad = EmitError::BadOperand(K::SetLki);
        let (t, _) = self.set_tail().ok_or(EmitError::Stale(ev.b))?;
        let (at, word) = self.set_run_word(t).ok_or(bad)?;
        let (i, n) = (ev.b as usize, ev.c() as usize);
        if n == 0 || n > stack_word::MAX_RUN || i >= n {
            return Err(bad);
        }
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let img = words_to_bytes::<{ Lki::SIZE }>(words).ok_or(bad)?;
        if lki_from_bytes(&img).old == 0 {
            return Err(bad);
        }
        let first = self.set_lki_first(i, n, word)?;
        let e = first + i;
        let (row, fresh) = self.group_lki_alloc(&img, 1)?;
        // Journal everything first (all or nothing), then write.
        self.patch_hold_save(lki_img_patch_fresh(fresh, &img), K::SetLki, ev.batch)?;
        self.lki_save(row, fresh, ev.batch)?;
        if i == 0 {
            self.save_free_words(first, first + n, ev.batch)?;
            for p in first..first + n {
                self.save_word(pool::TARGETS, p, ev.batch)?;
            }
            self.save_frames(at, 2, ev.batch)?;
        } else {
            self.save_word(pool::TARGETS, e, ev.batch)?;
        }
        let mut spills = Spills::EMPTY;
        self.lki_hold(row, fresh, &img, 1, None, &mut spills);
        if i == 0 {
            for p in first..first + n {
                self.put_free(p, false);
                if let Some(x) = self.targets.get_mut(p) {
                    *x = ObjRef::from_u32(stack_word::UNCHOSEN);
                }
            }
            if let Some(d) = self.frames.get_mut(at..at + 2) {
                d.copy_from_slice(&stack_word::at(first, n).to_le_bytes());
            }
        }
        if let Some(x) = self.targets.get_mut(e) {
            *x = ObjRef {
                slot: row as u16,
                incarnation: 0,
            };
        }
        let swept = Touched {
            swept: true,
            ..Touched::default()
        };
        Ok((ObjRef::NONE, swept))
    }
}
