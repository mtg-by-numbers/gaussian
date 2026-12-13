//! `ShieldAdd`, `ShieldUse`, and `ShieldEnd` (CR 615.1a, 615.7, 615.8; 07
//! "Shields"): `ShieldAdd` takes a free row of the shield pool and writes a
//! staged 8-word `Shield` record. `ShieldUse` lowers a prevention shield's
//! remaining amount in place and ends a used-up shield by freeing its row.
//! An "all" shield (`0xFFFF`) keeps its amount; a "once" shield
//! ([`shield_flag::ONCE`]) ends at its first use (CR 615.8). A use that
//! leaves the shield standing journals its prior `remaining` to
//! [`pool::SHIELD_REMAINING`]; a use that spends it goes straight to the free
//! path, whose whole prior row ([`pool::SHIELD_ROW`]) already holds
//! `remaining`. The free word goes to [`pool::SHIELD_FREE`] while a mark is
//! open (D6).
//! `ShieldEnd` (CR 514.2, 615.1, 800.4a) frees a row whose duration ended, or
//! whose source owner or recipient left the game, through the same free path
//! (07 "Shield lifetime").

use super::*;
use crate::store::d07_replacement::Shield;

/// u16 words of a staged shield record (07-shield.toml: 16 bytes = 8 words).
pub const SHIELD_WORDS: usize = Shield::SIZE / 2;

/// A shield's "prevent all" amount (07-shield.toml).
const ALL: u16 = 0xFFFF;

/// The shield row's `flags` bits (07-shield.toml: regeneration, split
/// asked, once, body; 07 "Shield lifetime").
pub mod shield_flag {
    /// A regeneration shield (CR 701.19).
    pub const REGENERATION: u8 = 1;
    /// The split was asked this batch (CR 615.7).
    pub const SPLIT_ASKED: u8 = 2;
    /// "The next time": the first use ends the shield, an "all" shield
    /// included (CR 615.8).
    pub const ONCE: u8 = 4;
    /// A replacement a resolution created: `rider` names its routine, the
    /// program serves its definition (D-M1S-3; CR 614.1).
    pub const BODY: u8 = 8;
}

/// The shield row's `expires` codes (07-shield.toml; 07 "Shield
/// lifetime"): the point that ends the row. A row written before the nibble
/// meant anything holds 0, so it ends at cleanup as every row used to, and
/// every code past [`STATIC`] reads as [`STATIC`] ([`dur`]).
pub mod shield_dur {
    /// The cleanup step ends it (CR 514.2), whoever holds the row.
    pub const END_OF_TURN: u8 = 0;
    /// Its controller's next turn beginning ends it (CR 611.2b).
    pub const UNTIL_YOUR_NEXT_TURN: u8 = 1;
    /// No clock ends it: only a use, a departure or a later effect.
    pub const STATIC: u8 = 2;
    /// The combat phase's end ends it (CR 511.3).
    pub const END_OF_COMBAT: u8 = 3;
}

/// The row's duration code (07-shield.toml `expires`; [`shield_dur`]): the
/// free codes 4 to 15 read as [`shield_dur::STATIC`], a clock that never
/// comes, so no row's clock end can be spelled by a code nobody defined.
pub const fn dur(sh: &Shield) -> u8 {
    match sh.expires() {
        shield_dur::END_OF_TURN => shield_dur::END_OF_TURN,
        shield_dur::UNTIL_YOUR_NEXT_TURN => shield_dur::UNTIL_YOUR_NEXT_TURN,
        shield_dur::END_OF_COMBAT => shield_dur::END_OF_COMBAT,
        _ => shield_dur::STATIC,
    }
}

/// The seat the row's `controller` nibble names (07-shield.toml): whose
/// cleanup or next turn a duration counts from, and the controller of a
/// resolution-created body row (CR 614.1).
pub const fn controller(sh: &Shield) -> u8 {
    sh.controller()
}

impl<B: MarkOps> Regions<'_, B> {
    /// `ShieldAdd` (CR 615.1a, 615.7; 07 "Shields"): `c` the shield row to
    /// take (must be free), `a` the offset of the staged 8-word `Shield`
    /// record in `payload` (`remaining` must be non-zero unless
    /// [`shield_flag::BODY`] is set).
    pub(super) fn fold_shield_add(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::ShieldAdd);
        let k = ev.c() as usize;
        let prior = *self.shields.get(k).ok_or(bad)?;
        let free = self
            .shields_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        if !free {
            return Err(bad);
        }
        let sh = payload
            .get(ev.a as usize..)
            .and_then(shield_from_words)
            .filter(|s| s.remaining != 0 || s.flags & shield_flag::BODY != 0)
            .ok_or(bad)?;
        // Journal, then write (a failed emit changes nothing).
        self.save_word(pool::SHIELD_FREE, k / 32, ev.batch)?;
        if self.mb.is_open() {
            let bytes = row_bytes(&prior);
            self.save::<{ region::POOLS }>(pool::SHIELD_ROW, Shield::SIZE * k, &bytes, ev.batch)?;
        }
        if let Some(row) = self.shields.get_mut(k) {
            *row = sh;
        }
        if let Some(w) = self.shields_free.get_mut(k / 32) {
            *w &= !(1 << (k % 32));
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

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
        // Engine point `shield-ends-at-first-use` (CR 615.3): wrong, every
        // shield ends at its first use, not when it is used up or runs out.
        let once = crate::mutant::on("shield-ends-at-first-use")
            || self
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
        if left == 0 {
            // A spent shield is freed, and the free path journals the whole
            // prior row (`SHIELD_ROW`, `remaining` included), so the
            // in-place `remaining` record would only repeat 2 of its bytes
            // (#469): rollback restores both from the row.
            return self.free_shield(k, ev.batch);
        }
        if self.mb.is_open() {
            self.save::<{ region::POOLS }>(
                pool::SHIELD_REMAINING,
                2 * k,
                &before.to_le_bytes(),
                ev.batch,
            )?;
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
    /// its hash never carry a dead shield's fields.
    fn free_shield(&mut self, k: usize, batch: u16) -> Result<(ObjRef, Touched), EmitError> {
        self.save_word(pool::SHIELD_FREE, k / 32, batch)?;
        if self.mb.is_open()
            && let Some(sh) = self.shields.get(k)
        {
            let prior = row_bytes(sh);
            self.save::<{ region::POOLS }>(pool::SHIELD_ROW, Shield::SIZE * k, &prior, batch)?;
        }
        if let Some(w) = self.shields_free.get_mut(k / 32) {
            *w |= 1 << (k % 32);
        }
        if let Some(sh) = self.shields.get_mut(k) {
            *sh = Shield::ZERO;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// CR 400.7b, 609.7a, 615.8: a permanent spell moving from the stack to
    /// the battlefield (`from`, `to`; never a `Create`) carries live shields
    /// naming it in `source` or `recipient` to the permanent it becomes.
    /// Journals each matching live shield row (`SHIELD_ROW`) and reports
    /// whether any row matched; [`Self::shield_carry_put`] re-keys them once
    /// the move is made.
    pub(super) fn shield_carry_save(
        &mut self,
        old: u32,
        (from, to): (u8, u8),
        create: bool,
        batch: u16,
    ) -> Result<bool, EmitError> {
        if create || from != zone::stack(self.n) || to != zone::battlefield(self.n) {
            return Ok(false);
        }
        let mut matched = false;
        let mut base = 0usize;
        for w_idx in 0..self.shields_free.len() {
            let left = self.shields.len().saturating_sub(base);
            if left == 0 {
                break;
            }
            let word = self.shields_free.get(w_idx).copied().unwrap_or(u32::MAX);
            let mut used = !word;
            if left < 32 {
                used &= (1u32 << left) - 1;
            }
            while used != 0 {
                let k = base + used.trailing_zeros() as usize;
                used &= used - 1;
                let Some(&sh) = self.shields.get(k) else {
                    continue;
                };
                if sh.source == old || sh.recipient == old {
                    if self.mb.is_open() {
                        let bytes = row_bytes(&sh);
                        self.save::<{ region::POOLS }>(
                            pool::SHIELD_ROW,
                            Shield::SIZE * k,
                            &bytes,
                            batch,
                        )?;
                    }
                    matched = true;
                }
            }
            base += 32;
        }
        Ok(matched)
    }

    /// CR 400.7b, 609.7a, 615.8: re-keys every live shield row naming the
    /// resolving permanent spell `old` in `source` or `recipient` to `new`.
    /// Returns whether any row changed.
    pub(super) fn shield_carry_put(&mut self, old: u32, new: ObjRef) -> bool {
        let mut any = false;
        if crate::mutant::on("shield-carry-dropped") {
            return any;
        }
        let new = new.to_u32();
        let mut base = 0usize;
        for w_idx in 0..self.shields_free.len() {
            let left = self.shields.len().saturating_sub(base);
            if left == 0 {
                break;
            }
            let word = self.shields_free.get(w_idx).copied().unwrap_or(u32::MAX);
            let mut used = !word;
            if left < 32 {
                used &= (1u32 << left) - 1;
            }
            while used != 0 {
                let k = base + used.trailing_zeros() as usize;
                used &= used - 1;
                if let Some(sh) = self.shields.get_mut(k) {
                    if sh.source == old {
                        sh.source = new;
                        any = true;
                    }
                    if sh.recipient == old {
                        sh.recipient = new;
                        any = true;
                    }
                }
            }
            base += 32;
        }
        any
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

/// The shield row from 8 staged u16 words (little-endian `row_bytes` order).
pub fn shield_from_words(w: &[u16]) -> Option<Shield> {
    let mut b = [0u8; Shield::SIZE];
    for (pair, x) in b
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(w.get(..SHIELD_WORDS)?)
    {
        *pair = x.to_le_bytes();
    }
    row_from_bytes(&b)
}

/// Stages `sh` as 8 u16 words (the `ShieldAdd` payload, little-endian
/// `row_bytes` order).
pub fn shield_to_words(sh: &Shield, out: &mut [u16]) -> bool {
    let b = row_bytes(sh);
    let Some(dst) = out.get_mut(..SHIELD_WORDS) else {
        return false;
    };
    for (x, pair) in dst.iter_mut().zip(b.as_chunks::<2>().0) {
        *x = u16::from_le_bytes(*pair);
    }
    true
}
