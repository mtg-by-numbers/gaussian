//! `PatchAdd` fold and patch-pool reference counts (11 "Patch lifetime",
//! CR 707.9b, 707.3, 608.2h, 111.7).
//!
//! Patch ids are 1-based (`0` is none; id `k` is pool row `k - 1` and free bit
//! `k - 1`). Only event folds change `refs`; dropping `refs` to 0 frees the
//! record, zeroes its 24 bytes, and walks its parent chain in a loop.

use super::*;
use crate::store::d01_store_identity_zones::Lki;
use crate::store::d06_layers::{CeRecord, ChEntry};
use crate::store::d11_copy_faces::Patch;

/// Layer-1a copy-effect code, mirrored from `gx_view::ce::part::layer::L1A`.
pub const LAYER_L1A: u8 = 1;

/// Patch template marks mirrored from `gx_prog::copy` (`SINGLE_FACED`,
/// `SAME_FACES`, `SAME_FACES_BACK`; checked equal in `gx-view`, since
/// `gx-state` never depends on `gx-prog`).
pub const PATCH_SINGLE_FACED: u16 = 0xFFFF;
/// Mirrored `gx_prog::copy::SAME_FACES`.
pub const PATCH_SAME_FACES: u16 = 0xFFFE;
/// Mirrored `gx_prog::copy::SAME_FACES_BACK`.
pub const PATCH_SAME_FACES_BACK: u16 = 0xFFFD;

/// The template of a patch that says the object has the abilities of one more card too: a card under the top of
/// the merged permanent that it is, or that it copies (CR 702.140e, 707.2, 731.2a). `power` holds the card,
/// `toughness` its face ([`part_of`]); it changes no other value.
pub const PATCH_PART: u16 = 0xFFFC;
/// `Patch::flags` bit 1: of the exception that `template` names only the abilities count, for it is one of a
/// copy that lies under the top of a merged permanent (CR 702.140e, 731.2a). `power` holds how many
/// [`PATCH_PART`]s it is an exception for, those next to it towards the root ([`over`]).
pub const PATCH_ABILITIES: u8 = 2;
/// The top bit of the last `patches_free` word, past the pool's rows: some live patch is a [`PATCH_PART`].
const PARTS_LIVE: u32 = 1 << 31;
const _: () = assert!(
    !(crate::store::n2::S / 16).is_multiple_of(64)
        && !(crate::store::n4::S / 16).is_multiple_of(64)
        && !(crate::store::n8::S / 16).is_multiple_of(64)
);
/// The most patches in the chain of a merged permanent; what has more is refused, never cut short.
pub const MAX_CHAIN: usize = 16;

/// Whether some object has the abilities of more than one card: a merged permanent or a copy of one. The one
/// test a game without any pays where what the lower cards have is read apart (CR 702.140e).
#[inline(always)]
pub fn any_part(patches_free: &[u32]) -> bool {
    patches_free.last().is_some_and(|w| w & PARTS_LIVE != 0)
}

/// Whether any row of the pool of `len` patches is in use. The one test a game without copies pays where a waiting
/// frame could hold one ([`super::replace_patches`]).
#[inline(always)]
pub fn any_live(patches_free: &[u32], len: usize) -> bool {
    patches_free.iter().enumerate().any(|(i, &free)| {
        let rows = len.saturating_sub(32 * i).min(32) as u32;
        let all = u32::MAX.checked_shr(32 - rows).unwrap_or(0);
        free & all != all
    })
}

/// The card and face whose abilities patch `p` adds, if it is a [`PATCH_PART`].
#[inline]
pub const fn part_of(p: &Patch) -> Option<(u16, u8)> {
    if p.template == PATCH_PART {
        Some((p.power as u16, p.toughness as u8))
    } else {
        None
    }
}

/// The [`PATCH_PART`] of `face` of `card`.
const fn part(card: u16, face: u8) -> Patch {
    let (power, toughness, template) = (card as i16, face as i16, PATCH_PART);
    Patch {
        power,
        toughness,
        template,
        ..Patch::ZERO
    }
}

/// The patches of a chain, from the one its holder names to the root.
#[derive(Clone)]
pub struct Chain<'a> {
    patches: &'a [Patch],
    at: u8,
    left: usize,
}

/// The [`Chain`] of patch `id`; 0 has none.
#[inline]
pub fn chain(patches: &[Patch], id: u8) -> Chain<'_> {
    Chain {
        patches,
        at: id,
        left: patches.len(),
    }
}

impl<'a> Iterator for Chain<'a> {
    type Item = &'a Patch;

    #[inline]
    fn next(&mut self) -> Option<&'a Patch> {
        let p = self.patches.get(usize::from(self.at.checked_sub(1)?))?;
        self.left = self.left.checked_sub(1)?;
        self.at = p.parent;
        Some(p)
    }
}

/// The exceptions of the copies that the lower card `nth` of the chain of patch `id` is part of, the leaf's first:
/// a characteristic that one of them sets is not defined by an ability of that card (CR 707.9d, 702.140e).
pub fn over(patches: &[Patch], id: u8, nth: usize) -> impl Iterator<Item = &Patch> {
    let mut parts = 0;
    chain(patches, id)
        .map_while(move |p| {
            let at = parts;
            parts += usize::from(part_of(p).is_some());
            (parts <= nth).then_some((p, at))
        })
        .filter(move |&(p, at)| {
            let all = p.flags & PATCH_ABILITIES == 0;
            part_of(p).is_none() && (all || nth - at < usize::from(p.power.unsigned_abs()))
        })
        .map(|(p, _)| p)
}

/// Patches to put on a chain, the one nearest its root first.
#[derive(Clone, Copy)]
pub(super) struct Links {
    of: [Patch; MAX_CHAIN],
    n: usize,
}

impl Links {
    pub(super) const NONE: Self = Self {
        of: [Patch::ZERO; MAX_CHAIN],
        n: 0,
    };

    fn push(&mut self, p: Patch) -> Result<(), EmitError> {
        *self.of.get_mut(self.n).ok_or(cap(1))? = p;
        self.n += 1;
        Ok(())
    }

    pub(super) fn as_slice(&self) -> &[Patch] {
        self.of.get(..self.n).unwrap_or(&[])
    }

    /// What the copiable value `v` gives as a lower card of a merged permanent: its abilities, those of the
    /// cards under it, and those its exceptions give (CR 702.140e, 707.9a). A face-down one has none
    /// (CR 708.2a).
    pub(super) fn under(&mut self, patches: &[Patch], v: u32) -> Result<(), EmitError> {
        let (card, face) = (v as u16, (v >> 16) as u8);
        if face & 0x80 != 0 {
            return Ok(());
        }
        self.push(part(card, face))?;
        let (id, first) = (copy_val::patch(v), self.n);
        // How many cards lie under `v`'s own, from the patch at hand to the root.
        let mut below = chain(patches, id).filter(|p| part_of(p).is_some()).count() as i16;
        for p in chain(patches, id) {
            // A face mark gives no ability, nor does a size: that one keeps a card from defining it (CR 707.9d).
            if part_of(p).is_some() {
                self.push(*p)?;
                below -= 1;
            } else if p.flags & PATCH_ABILITIES != 0 {
                self.push(*p)?;
            } else if (p.template != 0 || p.flags & PATCH_SIZE != 0)
                && p.template < PATCH_PART
                // Engine point (CR 707.9a, 702.140e): wrong, the lower copy has what it copied alone.
                && !crate::mutant::on("merge-drops-a-copys-exception")
            {
                self.push(Patch {
                    flags: PATCH_ABILITIES | p.flags & PATCH_SIZE,
                    power: 1 + below,
                    toughness: 0,
                    ..*p
                })?;
            }
        }
        // An exception stays on the leaf's side of the cards it is for.
        if let Some(l) = self.of.get_mut(first..self.n) {
            l.reverse();
        }
        Ok(())
    }

    /// The chain of `id` with each lower card that `turned` names showing another face: the patch that stays as it
    /// is, and what goes on it. Two cards alike are told apart by which was named first.
    pub(super) fn turned(
        patches: &[Patch],
        id: u8,
        turned: &mut [Option<(u16, u8, u8)>],
    ) -> Result<(u8, Self), EmitError> {
        let (mut all, mut last, mut keep) = (Self::NONE, 0, id);
        for p in chain(patches, id) {
            let mut p = *p;
            let is = |t: &&mut Option<(u16, u8, u8)>| t.map(|t| (t.0, t.1)) == part_of(&p);
            let hit = (part_of(&p).is_some()).then(|| turned.iter_mut().find(is));
            if let Some((card, _, to)) = hit.flatten().and_then(Option::take) {
                (last, keep) = (all.n + 1, p.parent);
                p = Patch {
                    parent: p.parent,
                    ..part(card, to)
                };
            }
            all.push(p)?;
        }
        // Root first, from the lowest one that changed.
        all.n = last;
        if let Some(l) = all.of.get_mut(..last) {
            l.reverse();
        }
        Ok((keep, all))
    }
}

/// Rows of the patch pool taken for [`Links`].
pub(super) struct Taken([u8; MAX_CHAIN]);

/// Whether the leaf-most face mark in `patch`'s chain is [`PATCH_SAME_FACES_BACK`]
/// (CR 707.8a): a created token copy of a back-face-up double-faced permanent
/// that is itself a copy enters with `status::TRANSFORMED` set.
#[cold]
#[inline(never)]
pub fn enters_same_faces_back(patches: &[Patch], mut patch: u8) -> bool {
    let mut steps = 0;
    while patch != 0 && steps < 16 {
        let Some(p) = patches.get(usize::from(patch - 1)) else {
            return false;
        };
        match p.template {
            PATCH_SAME_FACES_BACK => return true,
            PATCH_SAME_FACES | PATCH_SINGLE_FACED => return false,
            _ => {
                patch = p.parent;
                steps += 1;
            }
        }
    }
    false
}

/// `CopyVal` packing helpers mirrored from `gx_view::ce::part::copy_val`
/// (checked equal by a `gx-view` test; `gx-state` never depends on `gx-view`).
pub mod copy_val {
    /// Packs card, face (or profile) and 1-based patch id (`0` none).
    pub const fn pack(card: u16, face: u8, patch: u8) -> u32 {
        card as u32 | (face as u32) << 16 | (patch as u32) << 24
    }
    /// The 1-based patch id (`0` none; CR 707.9b).
    #[inline(always)]
    pub const fn patch(v: u32) -> u8 {
        (v >> 24) as u8
    }
    /// The `regs` of a copy effect's `CeRecord` holding `v`.
    pub const fn to_regs(v: u32) -> [i16; 3] {
        [v as u16 as i16, (v >> 16) as u16 as i16, 0]
    }
    /// The `CopyVal` a copy effect's `regs` hold.
    #[inline(always)]
    pub const fn from_regs(r: [i16; 3]) -> u32 {
        r[0] as u16 as u32 | (r[1] as u16 as u32) << 16
    }
}

/// u16 words of a staged `PatchAdd` payload:
/// `[parent as u16, template, power, toughness, flags]` (11 "Patch": a size
/// is set when a token is made, CR 111.3, 707.2).
pub const PATCH_WORDS: usize = 5;

/// `Patch::flags` bit 0: the patch holds a size (`power`, `toughness`).
pub const PATCH_SIZE: u8 = 1;

/// The most patches a store of any seat count holds.
pub const MAX_PATCHES: usize = 80;
const _: () = assert!(crate::store::n8::S / 16 <= MAX_PATCHES);

/// A patch's staged content: its parent, program template, and optional size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchBody {
    /// Parent patch id (`0` none).
    pub parent: u8,
    /// Program copy-exception template id (`0` none).
    pub template: u16,
    /// `Some((power, toughness))`: the patch sets the size (CR 111.3, 208.2).
    pub size: Option<(i16, i16)>,
}

/// Stages `{parent, template}` (no size) into `PatchAdd` words.
pub fn patch_to_words(parent: u8, template: u16, out: &mut [u16]) -> bool {
    patch_body_to_words(
        &PatchBody {
            parent,
            template,
            size: None,
        },
        out,
    )
}

/// Stages a [`PatchBody`] into `PATCH_WORDS` words for `PatchAdd`.
pub fn patch_body_to_words(b: &PatchBody, out: &mut [u16]) -> bool {
    let Some([w0, w1, w2, w3, w4, ..]) = out.get_mut(..) else {
        return false;
    };
    let (p, t) = b.size.unwrap_or((0, 0));
    (*w0, *w1) = (u16::from(b.parent), b.template);
    (*w2, *w3) = (p as u16, t as u16);
    *w4 = u16::from(b.size.is_some());
    true
}

/// Decodes `{parent, template}` from a staged `PatchAdd` payload.
pub fn patch_from_words(w: &[u16]) -> Option<(u8, u16)> {
    patch_body_from_words(w).map(|b| (b.parent, b.template))
}

/// Decodes a [`PatchBody`] from a staged `PatchAdd` payload.
pub fn patch_body_from_words(w: &[u16]) -> Option<PatchBody> {
    let &[w0, w1, w2, w3, w4, ..] = w else {
        return None;
    };
    let size = match w4 {
        0 => None,
        1 => Some((w2 as i16, w3 as i16)),
        _ => return None,
    };
    Some(PatchBody {
        parent: u8::try_from(w0).ok()?,
        template: w1,
        size,
    })
}

/// [`patch_row`]'s bit for a patch that has a size.
const ROW_SIZE: u32 = 1 << 24;

/// The `b` of the `PatchAdd` row that makes patch `b`, for what reads the batch before it is written: the template,
/// or a size, whose patch has no template, as two bytes; and the parent above them. A number past a byte is the
/// nearest that fits. The fold reads the payload, but of a row with [`super::CE_ADD_MADE`], which has none: a mark
/// that a replacement adds to a creation it changed (CR 707.8a).
pub fn patch_row(b: &PatchBody) -> u32 {
    let byte = |n: i16| u32::from(n.clamp(-128, 127) as i8 as u8);
    let low = match b.size {
        Some((p, t)) => ROW_SIZE | byte(p) | byte(t) << 8,
        None => u32::from(b.template),
    };
    low | u32::from(b.parent) << 16
}

/// The patch that `PatchAdd` row `ev` makes, by [`patch_row`]; `None` for a row that does not say (0).
pub fn patch_from_row(ev: &Event) -> Option<Patch> {
    let (b, sized) = (ev.b, ev.b & ROW_SIZE != 0);
    let byte = |at: u32| i16::from((b >> at) as u8 as i8);
    (b != 0).then(|| Patch {
        parent: (b >> 16) as u8,
        refs: 0,
        template: if sized { 0 } else { b as u16 },
        power: if sized { byte(0) } else { 0 },
        toughness: if sized { byte(8) } else { 0 },
        flags: if sized { PATCH_SIZE } else { 0 },
        reserve: [0; 15],
    })
}

/// A `Patch` record as its 24 spec bytes.
pub fn patch_to_bytes(p: &Patch) -> [u8; Patch::SIZE] {
    let mut b = [0u8; Patch::SIZE];
    (b[0], b[1]) = (p.parent, p.refs);
    b[2..4].copy_from_slice(&p.template.to_le_bytes());
    b[4..6].copy_from_slice(&p.power.to_le_bytes());
    b[6..8].copy_from_slice(&p.toughness.to_le_bytes());
    b[8] = p.flags;
    b[9..24].copy_from_slice(&p.reserve);
    b
}

/// A `Patch` record from its 24 spec bytes.
pub fn patch_from_bytes(p: &[u8]) -> Option<Patch> {
    let b: &[u8; Patch::SIZE] = p.try_into().ok()?;
    let mut reserve = [0u8; 15];
    reserve.copy_from_slice(&b[9..24]);
    Some(Patch {
        parent: b[0],
        refs: b[1],
        template: u16::from_le_bytes([b[2], b[3]]),
        power: i16::from_le_bytes([b[4], b[5]]),
        toughness: i16::from_le_bytes([b[6], b[7]]),
        flags: b[8],
        reserve,
    })
}

/// Lowest free 1-based patch id in `patches_free` (`1..=len`), or `None`.
pub fn alloc_patch(patches_free: &[u32], len: usize) -> Option<u8> {
    crate::free_scan::first_set_from(patches_free, 0, len).and_then(|i| u8::try_from(i + 1).ok())
}

/// Patch id named by an LKI row's copied `ChEntry::copy`.
#[inline(always)]
pub(crate) fn lki_patch(chars_copy: &[u8; 56]) -> u8 {
    const AT: usize = core::mem::offset_of!(ChEntry, copy) + 3;
    chars_copy.get(AT).copied().unwrap_or(0)
}

/// Where a raw 72-byte LKI image names its patch.
pub(super) const LKI_PATCH_AT: usize =
    core::mem::offset_of!(Lki, chars_copy) + core::mem::offset_of!(ChEntry, copy) + 3;

/// Patch id named by a raw 72-byte staged LKI image.
#[inline(always)]
pub(super) fn lki_img_patch(img: &[u8; Lki::SIZE]) -> u8 {
    img.get(LKI_PATCH_AT).copied().unwrap_or(0)
}

/// Patch id named by a `CeRecord` (non-zero only for layer 1a).
#[inline(always)]
pub(crate) fn ce_patch(rec: &CeRecord) -> u8 {
    if super::ce::record_layer(rec) == LAYER_L1A {
        copy_val::patch(copy_val::from_regs(rec.regs))
    } else {
        0
    }
}

fn is_free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_none_or(|w| w & (1 << (i % 32)) != 0)
}

fn cap(need: u32) -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::Patch,
        need,
        free: 0,
    })
}

impl<B: MarkOps> Regions<'_, B> {
    fn save_patch(&mut self, row: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let prior = self.patches.get(row).map(patch_to_bytes).ok_or(cap(1))?;
        self.save::<{ region::POOLS }>(pool::PATCHES, Patch::SIZE * row, &prior, ev)
    }

    fn save_patch_free(&mut self, row: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = self.patches_free.get(row / 32).copied().unwrap_or(0);
        self.save::<{ region::POOLS }>(pool::PATCHES_FREE, 4 * (row / 32), &w.to_le_bytes(), ev)
    }

    /// Journals [`any_part`]'s word.
    fn save_parts_live(&mut self, ev: u16) -> Result<(), EmitError> {
        self.save_patch_free(32 * self.patches_free.len().saturating_sub(1), ev)
    }

    /// Journals `links` on top of patch `parent` in place of the chain `drop` that the same object held. They take
    /// the last free rows, one each, for the batch may have named the first ones; none free is a counted stall.
    #[cold]
    #[inline(never)]
    pub(super) fn chain_save(
        &mut self,
        (parent, drop): (u8, u8),
        links: &[Patch],
        (k, ev): (K, u16),
    ) -> Result<Taken, EmitError> {
        let mut rows = [0u8; MAX_CHAIN];
        if links.len() + chain(self.patches, parent).count() > MAX_CHAIN {
            return Err(cap(1));
        }
        let mut free = (0..self.patches.len()).rev();
        for row in rows.iter_mut().take(links.len()) {
            let i = free.find(|&i| is_free(self.patches_free, i));
            *row = (i.and_then(|i| u8::try_from(i + 1).ok())).ok_or(cap(links.len() as u32))?;
        }
        for &id in rows.iter().take(links.len()) {
            let row = usize::from(id - 1);
            self.save_patch(row, ev)?;
            self.save_patch_free(row, ev)?;
        }
        self.save_parts_live(ev)?;
        self.patch_hold_save(parent, k, ev)?;
        self.patch_drop_save(drop, k, ev)?;
        Ok(Taken(rows))
    }

    /// The write half of [`Self::chain_save`]; the patch the object holds now.
    #[cold]
    #[inline(never)]
    pub(super) fn chain_put(
        &mut self,
        (parent, drop): (u8, u8),
        links: &[Patch],
        rows: &Taken,
    ) -> u8 {
        let mut top = parent;
        self.patch_hold_put(top);
        for (l, &id) in links.iter().zip(&rows.0) {
            let row = usize::from(id - 1);
            if let Some(p) = self.patches.get_mut(row) {
                // The hold on the one below goes over to this patch, whose own holder is the next.
                (*p, top) = (
                    Patch {
                        parent: top,
                        refs: 1,
                        ..*l
                    },
                    id,
                );
            }
            zone::set_bit(self.patches_free, row, false);
        }
        if links.iter().any(|l| part_of(l).is_some())
            && let Some(w) = self.patches_free.last_mut()
        {
            *w |= PARTS_LIVE;
        }
        self.patch_drop_put(drop);
        top
    }

    /// `PatchAdd` (ordinal 128, internal; CR 707.9b): allocates patch id `c`
    /// with staged `{parent, template, size}` at `a`, linking `parent` if nonzero.
    pub(super) fn fold_patch_add(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::PatchAdd);
        let id = u8::try_from(ev.c()).ok().filter(|&x| x != 0).ok_or(bad)?;
        let row = usize::from(id - 1);
        if row >= self.patches.len() || !is_free(self.patches_free, row) {
            return Err(bad);
        }
        let PatchBody {
            parent,
            template,
            size,
        } = if ev.flags() & super::ce::ADD_MADE != 0 {
            patch_from_row(ev).map(|p| PatchBody {
                parent: p.parent,
                template: p.template,
                size: None,
            })
        } else {
            payload.get(ev.a as usize..).and_then(patch_body_from_words)
        }
        .ok_or(bad)?;
        let (power, toughness) = size.unwrap_or((0, 0));
        self.patch_hold_save(parent, K::PatchAdd, ev.batch)?;
        self.save_patch(row, ev.batch)?;
        self.save_patch_free(row, ev.batch)?;
        if let Some(p) = self.patches.get_mut(row) {
            *p = Patch {
                parent,
                refs: 0,
                template,
                power,
                toughness,
                flags: if size.is_some() { PATCH_SIZE } else { 0 },
                reserve: [0; 15],
            };
        }
        zone::set_bit(self.patches_free, row, false);
        self.patch_hold_put(parent);
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// The internal patch kinds' folds, one dispatch arm in `fold_kind`.
    pub(super) fn fold_patch(
        &mut self,
        kind: K,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        match kind {
            K::PatchRef => self.fold_patch_ref(ev),
            _ => self.fold_patch_add(ev, payload),
        }
    }

    /// `PatchRef` (ordinal 129, internal; CR 608.2h, 603.10a, 800.4a): `+1`
    /// (cause 0) or `-1` (cause 1) on live patch `c`. A batch that ceases a
    /// token or copy holds the patch its base names before the ceasing row
    /// folds, so the batch's `TriggerPend` rows can hold it through their
    /// last-known images, and releases it after them (11 "Patch lifetime").
    pub(super) fn fold_patch_ref(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::PatchRef);
        let id = u8::try_from(ev.c()).ok().filter(|&x| x != 0).ok_or(bad)?;
        match ev.cause {
            0 => {
                self.patch_hold_save(id, K::PatchRef, ev.batch)?;
                self.patch_hold_put(id);
            }
            1 => {
                self.patch_drop_save(id, K::PatchRef, ev.batch)?;
                self.patch_drop_put(id);
            }
            _ => return Err(bad),
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// Validates and journals `+1` on patch `id` (`0` no-op).
    #[inline(always)]
    pub(super) fn patch_hold_save(&mut self, id: u8, k: K, ev: u16) -> Result<(), EmitError> {
        if id == 0 {
            Ok(())
        } else {
            self.patch_holds_save_cold(&[id], k, ev)
        }
    }

    /// Validates and journals `+1` on each nonzero id in `ids`.
    #[inline(always)]
    pub(super) fn patch_holds_save(&mut self, ids: &[u8], k: K, ev: u16) -> Result<(), EmitError> {
        if ids.iter().all(|&id| id == 0) {
            Ok(())
        } else {
            self.patch_holds_save_cold(ids, k, ev)
        }
    }

    #[cold]
    #[inline(never)]
    fn patch_holds_save_cold(&mut self, ids: &[u8], k: K, ev: u16) -> Result<(), EmitError> {
        let mut inc = [0u8; MAX_PATCHES];
        for &id in ids {
            if id == 0 {
                continue;
            }
            let row = usize::from(id - 1);
            if row >= self.patches.len() || is_free(self.patches_free, row) {
                return Err(EmitError::BadOperand(k));
            }
            let (cur, add) = (
                self.patches.get(row).map_or(0, |p| p.refs),
                inc.get(row).copied().unwrap_or(0),
            );
            if u16::from(cur) + u16::from(add) + 1 > u16::from(u8::MAX) {
                return Err(cap(1));
            }
            if add == 0 {
                self.save_patch(row, ev)?;
            }
            if let Some(c) = inc.get_mut(row) {
                *c += 1;
            }
        }
        Ok(())
    }

    /// Writes a validated `+1` on patch `id` (`0` no-op).
    #[inline(always)]
    pub(super) fn patch_hold_put(&mut self, id: u8) {
        if id != 0
            && let Some(p) = self.patches.get_mut(usize::from(id - 1))
        {
            p.refs += 1;
        }
    }

    /// Journals a `+1` on `hold` and a `-1` on `drop` (`0`: none), as a
    /// zone move that creates or ceases a token or copy does.
    #[inline(always)]
    pub(super) fn patch_move_save(
        &mut self,
        hold: u8,
        drop: u8,
        k: K,
        ev: u16,
    ) -> Result<(), EmitError> {
        self.patch_hold_save(hold, k, ev)?;
        self.patch_drop_save(drop, k, ev)
    }

    /// The write half of [`Self::patch_move_save`].
    #[inline(always)]
    pub(super) fn patch_move_put(&mut self, hold: u8, drop: u8) {
        self.patch_hold_put(hold);
        self.patch_drop_put(drop);
    }

    /// Validates and journals `-1` on patch `id` and any freed parent chain.
    #[inline(always)]
    pub(super) fn patch_drop_save(&mut self, id: u8, k: K, ev: u16) -> Result<(), EmitError> {
        if id == 0 {
            Ok(())
        } else {
            self.patch_drops_save_cold(&[id], k, ev)
        }
    }

    /// Validates and journals `-1` on each nonzero id in `ids` and any freed parents.
    #[inline(always)]
    pub(super) fn patch_drops_save(&mut self, ids: &[u8], k: K, ev: u16) -> Result<(), EmitError> {
        if ids.iter().all(|&id| id == 0) {
            Ok(())
        } else {
            self.patch_drops_save_cold(ids, k, ev)
        }
    }

    #[cold]
    #[inline(never)]
    fn patch_drops_save_cold(&mut self, ids: &[u8], k: K, ev: u16) -> Result<(), EmitError> {
        let (mut dec, limit) = ([0u8; MAX_PATCHES], self.patches.len());
        for &id in ids {
            let (mut cur, mut steps) = (id, 0);
            while cur != 0 && steps < limit {
                let row = usize::from(cur - 1);
                let Some(p) = self
                    .patches
                    .get(row)
                    .copied()
                    .filter(|_| !is_free(self.patches_free, row))
                else {
                    return Err(EmitError::BadOperand(k));
                };
                let d = dec.get(row).copied().unwrap_or(0);
                if p.refs <= d {
                    return Err(EmitError::BadOperand(k));
                }
                if d == 0 {
                    self.save_patch(row, ev)?;
                }
                if let Some(c) = dec.get_mut(row) {
                    *c += 1;
                }
                if p.refs - d == 1 {
                    self.save_patch_free(row, ev)?;
                    if part_of(&p).is_some() {
                        self.save_parts_live(ev)?;
                    }
                    (cur, steps) = (p.parent, steps + 1);
                } else {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Journals patch `id` and all its parents whole, for a drop whose count another drop of the same event
    /// may change.
    pub(super) fn patch_chain_save(&mut self, id: u8, ev: u16) -> Result<(), EmitError> {
        let mut cur = id;
        for _ in 0..self.patches.len() {
            let Some(row) = cur.checked_sub(1).map(usize::from) else {
                break;
            };
            let Some(p) = self.patches.get(row).copied() else {
                break;
            };
            self.save_patch(row, ev)?;
            self.save_patch_free(row, ev)?;
            if part_of(&p).is_some() {
                self.save_parts_live(ev)?;
            }
            cur = p.parent;
        }
        Ok(())
    }

    /// Writes a validated `-1` on patch `id`, freeing it and walking parents on 0.
    #[inline(always)]
    pub(super) fn patch_drop_put(&mut self, id: u8) {
        if id != 0 {
            self.patch_drop_put_cold(id);
        }
    }

    #[cold]
    #[inline(never)]
    fn patch_drop_put_cold(&mut self, mut cur: u8) {
        let (limit, mut steps) = (self.patches.len(), 0);
        while cur != 0 && steps < limit {
            let row = usize::from(cur - 1);
            let Some(p) = self.patches.get_mut(row) else {
                break;
            };
            p.refs = p.refs.saturating_sub(1);
            if p.refs == 0 {
                let (parent, was) = (p.parent, part_of(p).is_some());
                *p = Patch::ZERO;
                zone::set_bit(self.patches_free, row, true);
                if was
                    && !self.patches.iter().any(|p| part_of(p).is_some())
                    && let Some(w) = self.patches_free.last_mut()
                {
                    *w &= !PARTS_LIVE;
                }
                (cur, steps) = (parent, steps + 1);
            } else {
                break;
            }
        }
    }
}

/// Checks every `PatchAdd` row in a committed batch has at least one holder.
pub(super) fn check_batch_patches<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
) -> Result<(), (usize, EmitError)> {
    let r = g.regions();
    for (i, ev) in rows.iter().enumerate() {
        if ev.kind == K::PatchAdd as u8 {
            let row = (ev.c() as usize).saturating_sub(1);
            if !is_free(r.patches_free, row) && r.patches.get(row).is_some_and(|p| p.refs == 0) {
                return Err((i, EmitError::PatchWithoutHolder));
            }
        }
    }
    Ok(())
}

/// Rollback of a `PATCHES` or `PATCHES_FREE` pool record.
pub(super) fn restore<B>(
    r: &mut Regions<'_, B>,
    facets: &mut FacetSet,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if target == pool::PATCHES {
        match (r.patches.get_mut(off / Patch::SIZE), patch_from_bytes(p)) {
            (Some(x), Some(v)) if off.is_multiple_of(Patch::SIZE) => *x = v,
            _ => return false,
        }
    } else {
        match (r.patches_free.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
            (Some(w), Ok(v)) if off.is_multiple_of(4) => *w = u32::from_le_bytes(v),
            _ => return false,
        }
    }
    *facets |= facet::CHARS_BASE;
    true
}
