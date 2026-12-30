//! The `TargetLki` fold (04 "Data"; CR 608.2h, 400.7): a target of the
//! resolving object that leaves its zone during resolution writes its last
//! known information — a 36-word staged `lki.toml` image at `ev.a` — into
//! entry `ev.c` of the innermost `Resolve` frame's target LKI tail. The
//! frame owns the copy, so `refs` is forced to 0 and no D17 holder exists; it
//! holds the image's copy patch until `FramePop` ([`image_patches`]).
//! A first capture wins: a fold on an entry already written is
//! `BadOperand`, never a silent no-op (gx-core never emits a second one).

use super::triggers::words_to_bytes;
use super::*;
use crate::store::d01_store_identity_zones::Lki;

/// The most target images a frame holds (`lki_n`).
pub(super) const MAX_IMAGES: usize = 8;

/// The patches that the target images of the frame at `at`, `size` bytes long, name: 0 for none.
#[inline(always)]
pub(crate) fn image_patches(frames: &[u8], at: usize, size: usize) -> [u8; MAX_IMAGES] {
    use super::sets::{RESOLVE_KIND, tail};
    use crate::store::d04_control_stack::FrameResolve;
    let mut out = [0; MAX_IMAGES];
    let t = at + FrameResolve::SIZE;
    if size < FrameResolve::SIZE + tail::SETS || frames.get(at) != Some(&RESOLVE_KIND) {
        return out;
    }
    // The images are the last of the frame.
    let n = usize::from(frames.get(t + tail::LKI_N).copied().unwrap_or(0)).min(MAX_IMAGES);
    let Some(first) = (at + size).checked_sub(Lki::SIZE * n) else {
        return out;
    };
    for (i, p) in out.iter_mut().take(n).enumerate() {
        *p = frames
            .get(first + Lki::SIZE * i + patch::LKI_PATCH_AT)
            .copied()
            .unwrap_or(0);
    }
    out
}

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
        // CR 707.2, 608.2h: the values it had may need a patch, which the image keeps until the frame is popped.
        // Engine point: wrong, the image has the values of its card alone.
        if crate::mutant::on("target-image-forgets-its-patch") {
            img[patch::LKI_PATCH_AT] = 0;
        }
        let patch = patch::lki_img_patch(&img);
        // Journal everything first (all or nothing), then write.
        self.patch_hold_save(patch, K::TargetLki, ev.batch)?;
        self.save_frames(at, Lki::SIZE, ev.batch)?;
        self.patch_hold_put(patch);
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
