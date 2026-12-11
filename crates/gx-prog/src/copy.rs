//! `gx-prog::copy`: compiled copy-exception templates (11 "Patch"; CR 707.9b).
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md); module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::SUBTYPE_CELLS;

/// Maximum 1-based template id in `CREATE_TOKEN_COPY_EXCEPT`'s 12-bit field.
pub const MAX_TEMPLATES: u16 = 0x0FFF;

/// Bit flags on [`CopyExcept::flags`].
pub mod flag {
    /// Replaces colours with [`super::CopyExcept::colours`] (CR 707.9b, 202.2f).
    pub const SET_COLOURS: u8 = 1;
    /// Replaces base P/T with [`super::CopyExcept::power`]/`toughness` (CR 707.9b).
    pub const SET_PT: u8 = 2;
    /// Removes mana cost (`no_cost = true`, `mana_value = 0`; CR 707.9b, 202.3a).
    pub const NO_COST: u8 = 4;
}

/// One copy-exception template served by `Program::copy_except` (CR 707.9b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyExcept {
    pub flags: u8,
    pub colours: u8,
    pub power: i16,
    pub toughness: i16,
    pub add_subtypes: [u16; SUBTYPE_CELLS],
}

impl CopyExcept {
    pub const NONE: Self = Self {
        flags: 0,
        colours: 0,
        power: 0,
        toughness: 0,
        add_subtypes: [0; SUBTYPE_CELLS],
    };
}

/// Packs `(reg, tapped, template)` into `CREATE_TOKEN_COPY_EXCEPT`'s first operand.
pub const fn pack_op(reg: u8, tapped: bool, template: u16) -> u16 {
    (reg as u16 & 7) | ((tapped as u16) << 3) | ((template & MAX_TEMPLATES) << 4)
}
pub const fn op_reg(a: u16) -> u8 {
    (a & 7) as u8
}
pub const fn op_tapped(a: u16) -> bool {
    a & 8 != 0
}
pub const fn op_template(a: u16) -> u16 {
    a >> 4
}
