//! `ShieldUse` (CR 615.7; 07 "Shields"): lowers a prevention shield's
//! remaining amount in place and ends a used-up shield by freeing its row.
//! An "all" shield (`0xFFFF`) keeps its amount; a "once" shield
//! ([`shield_flag::ONCE`]) ends at its first use (CR 615.8). The prior `remaining` is
//! journalled to [`pool::SHIELD_REMAINING`] and the free word to
//! [`pool::SHIELD_FREE`] while a mark is open (D6).

use super::*;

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
            self.save_word(pool::SHIELD_FREE, k / 32, ev.batch)?;
            if let Some(w) = self.shields_free.get_mut(k / 32) {
                *w |= 1 << (k % 32);
            }
        }
        if let Some(sh) = self.shields.get_mut(k) {
            sh.remaining = left;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}
