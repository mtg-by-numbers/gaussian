//! The `TargetLki` fold (04 "Data"; CR 608.2h, 400.7): a target of the
//! resolving object that leaves its zone during resolution writes its last
//! known information — a 36-word staged `lki.toml` image at `ev.a` — into
//! entry `ev.c` of the innermost `Resolve` frame's target LKI tail. The
//! frame owns the copy, so `refs` is forced to 0 and no D17 holder exists.
//! A first capture wins: a fold on an entry already written is
//! `BadOperand`, never a silent no-op (gx-core never emits a second one).

use super::triggers::words_to_bytes;
use super::*;
use crate::store::d01_store_identity_zones::Lki;

impl<B: MarkOps> Regions<'_, B> {
    /// `TargetLki` (CR 608.2h, 400.7): see the module doc. Journals the
    /// prior entry bytes with [`Self::save_frames`] (the frame-write rule),
    /// then writes the staged image with `refs` forced to 0.
    pub(in crate::event::emit) fn fold_target_lki(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let t = self.target_lki_tail().ok_or(EmitError::Stale(ev.b))?;
        let bad = EmitError::BadOperand(K::TargetLki);
        let i = ev.c() as usize;
        if t.obj != ev.b || i >= t.n {
            return Err(bad);
        }
        let at = t.at + Lki::SIZE * i;
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let mut img = words_to_bytes::<{ Lki::SIZE }>(words).ok_or(bad)?;
        // A capture is an object leaving a zone (CR 608.2h, 400.7): a staged
        // row with no `old` names none, so it can never be a capture.
        let old = core::mem::offset_of!(Lki, old);
        if img.get(old..old + 4) == Some(&[0u8; 4][..]) {
            return Err(bad);
        }
        let entry = self.frames.get(at..at + Lki::SIZE).ok_or(bad)?;
        if entry.iter().any(|&b| b != 0) {
            return Err(bad);
        }
        // Journal everything first (all or nothing), then write.
        self.save_frames(at, Lki::SIZE, ev.batch)?;
        // The frame owns the copy: no D17 holder, so `refs` is 0.
        img[core::mem::offset_of!(Lki, refs)] = 0;
        if let Some(dst) = self.frames.get_mut(at..at + Lki::SIZE) {
            dst.copy_from_slice(&img);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                swept: true,
                ..Touched::default()
            },
        ))
    }
}
