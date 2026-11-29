//! `ShieldUse` (CR 615.7; 07 "Shields") lowers a prevention shield's
//! remaining amount in place and ends a used-up shield by freeing its row.
//! An "all" shield (`0xFFFF`) keeps its amount; a "once" shield
//! ([`shield_flag::ONCE`]) ends at its first use (CR 615.8). The prior `remaining` is
//! journalled to [`pool::SHIELD_REMAINING`] and the free word to
//! [`pool::SHIELD_FREE`] while a mark is open (D6). `ShieldEnd` (CR 514.2,
//! 615.1, 800.4a) frees a row whose duration ended, or whose source owner or
//! recipient left the game, through the same free path (07 "Shield lifetime").

use super::*;
use crate::store::d07_replacement::Shield;

/// A shield's "prevent all" amount (07-shield.toml).
const ALL: u16 = 0xFFFF;

/// The shield row's `flags` bits (07-shield.toml: regeneration, split
/// asked, once; 07 "Shield lifetime").
pub mod shield_flag {
    /// A regeneration shield (CR 701.19).
    pub const REGENERATION: u8 = 1;
    /// The split was asked this batch (CR 615.7).
    pub const SPLIT_ASKED: u8 = 2;
    /// "The next time": the first use ends the shield, an "all" shield
    /// included (CR 615.8; REVIEW-main-c078104 F22).
    pub const ONCE: u8 = 4;
}

impl<B: MarkOps> Regions<'_, B> {
    /// `ShieldUse`: `c` the shield row, `b` the amount used.
    pub(super) fn fold_shield_use(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::ShieldUse);
        let k = ev.c() as usize;
        let free = self
            .shields_free
            .get(k / 32)
            .is_none_or(|w| w & (1 << (k % 32)) != 0);
        let before = self.shields.get(k).ok_or(bad)?.remaining;
        if free {
            return Err(bad);
        }
        let used = u16::try_from(ev.b).unwrap_or(u16::MAX);
        let once = self
            .shields
            .get(k)
            .is_some_and(|sh| sh.flags & shield_flag::ONCE != 0);
        let left = if once {
            0
        } else if before == ALL {
            ALL
        } else {
            before.saturating_sub(used)
        };
        if self.mb.is_open() {
            self.save(
                region::POOLS,
                pool::SHIELD_REMAINING,
                2 * k,
                &before.to_le_bytes(),
                ev.batch,
            )?;
        }
        if left == 0 {
            return self.free_shield(k, ev.batch);
        }
        if let Some(sh) = self.shields.get_mut(k) {
            sh.remaining = left;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `ShieldEnd` (CR 514.2, 615.1, 800.4a; 07 "Shield lifetime"): `c` the
    /// shield row, which must be in use. The whole row is freed and zeroed.
    pub(super) fn fold_shield_end(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = ev.c() as usize;
        let used = self
            .shields_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) == 0);
        if !used || self.shields.get(k).is_none() {
            return Err(EmitError::BadOperand(K::ShieldEnd));
        }
        self.free_shield(k, ev.batch)
    }

    /// Frees shield row `k`: the free word and the whole row are journalled
    /// (`SHIELD_FREE`, `SHIELD_ROW`), then the row is zeroed, so the blob and
    /// its hash never carry a dead shield's fields (F22).
    fn free_shield(&mut self, k: usize, batch: u16) -> Result<(ObjRef, Touched), EmitError> {
        self.save_word(pool::SHIELD_FREE, k / 32, batch)?;
        if self.mb.is_open()
            && let Some(sh) = self.shields.get(k)
        {
            let prior = row_bytes(sh);
            self.save(
                region::POOLS,
                pool::SHIELD_ROW,
                Shield::SIZE * k,
                &prior,
                batch,
            )?;
        }
        if let Some(w) = self.shields_free.get_mut(k / 32) {
            *w |= 1 << (k % 32);
        }
        if let Some(sh) = self.shields.get_mut(k) {
            *sh = Shield::ZERO;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}

/// A shield row's bytes in layout order (07-shield.toml).
pub(super) fn row_bytes(sh: &Shield) -> [u8; Shield::SIZE] {
    let mut b = [0u8; Shield::SIZE];
    let parts: [&[u8]; 7] = [
        &sh.recipient.to_le_bytes(),
        &sh.source.to_le_bytes(),
        &sh.remaining.to_le_bytes(),
        &sh.source_filter.to_le_bytes(),
        &sh.rider.to_le_bytes(),
        &[sh.bits_controller],
        &[sh.flags],
    ];
    let mut at = 0;
    for p in parts {
        if let Some(dst) = b.get_mut(at..at + p.len()) {
            dst.copy_from_slice(p);
        }
        at += p.len();
    }
    b
}

/// The shield row of `b` (07-shield.toml), `None` unless 16 bytes.
pub(super) fn row_from_bytes(b: &[u8]) -> Option<Shield> {
    let b: &[u8; Shield::SIZE] = b.try_into().ok()?;
    let [
        r0,
        r1,
        r2,
        r3,
        s0,
        s1,
        s2,
        s3,
        m0,
        m1,
        f0,
        f1,
        d0,
        d1,
        ctl,
        flags,
    ] = *b;
    Some(Shield {
        recipient: u32::from_le_bytes([r0, r1, r2, r3]),
        source: u32::from_le_bytes([s0, s1, s2, s3]),
        remaining: u16::from_le_bytes([m0, m1]),
        source_filter: u16::from_le_bytes([f0, f1]),
        rider: u16::from_le_bytes([d0, d1]),
        bits_controller: ctl,
        flags,
    })
}
