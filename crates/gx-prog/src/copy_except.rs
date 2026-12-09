//! `gx-prog::copy_except`: copy-exception templates (CR 707.9b, 702.128a, 702.129a).
//!
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Subtypes;

/// Flag bits of [`CopyExcept::flags`].
pub mod flag {
    /// Replace copied colours with [`CopyExcept::colours`] (WUBRG bits; 0 = colourless).
    pub const SET_COLOURS: u8 = 1 << 0;
    /// Replace base power and toughness with `power` and `toughness`.
    pub const SET_PT: u8 = 1 << 1;
    /// Strip the copied mana cost (mana value 0; CR 707.9b, 202.3a).
    pub const NO_MANA_COST: u8 = 1 << 2;
}

/// One program copy-exception template (`Program::copy_except`, CR 707.9b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyExcept {
    /// Active modification bits ([`flag`]).
    pub flags: u8,
    /// Replacement colours when `SET_COLOURS` is set (WUBRG bits 0..=4).
    pub colours: u8,
    /// Replacement base power when `SET_PT` is set.
    pub power: i16,
    /// Replacement base toughness when `SET_PT` is set.
    pub toughness: i16,
    /// Subtype ids added in addition to copied subtypes (`0` = empty).
    pub add_subtypes: Subtypes,
}

impl CopyExcept {
    /// No modification.
    pub const NONE: CopyExcept = Self::new(0, 0, (0, 0), [0; 4]);
    /// Builds one template from `(flags, colours, (power, toughness), add_subtypes)`.
    pub const fn new(flags: u8, colours: u8, pt: (i16, i16), add_subtypes: Subtypes) -> Self {
        let (power, toughness) = pt;
        Self {
            flags,
            colours,
            power,
            toughness,
            add_subtypes,
        }
    }
    /// Whether this template makes no change at all.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.flags == 0 && matches!(self.add_subtypes, [0, 0, 0, 0])
    }
}
