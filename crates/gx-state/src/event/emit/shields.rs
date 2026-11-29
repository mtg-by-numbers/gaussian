//! `ShieldUse` (CR 615.7; 07 "Shields"): lowers a prevention shield's
//! remaining amount in place and ends a used-up shield by freeing its row.
//! An "all" shield (`0xFFFF`) keeps its amount. The prior `remaining` is
//! journalled to [`pool::SHIELD_REMAINING`] and the free word to
//! [`pool::SHIELD_FREE`] while a mark is open (D6).

use super::*;

/// A shield's "prevent all" amount (07-shield.toml).
const ALL: u16 = 0xFFFF;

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
        let left = if before == ALL {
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
