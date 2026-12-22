//! `gx-prog::copy`: compiled copy-exception templates (11 "Patch"; CR 707.9b).
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md); module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::SUBTYPE_CELLS;

/// Maximum 1-based template id in `CREATE_TOKEN_COPY_EXCEPT`'s 12-bit field.
pub const MAX_TEMPLATES: u16 = 0x0FFF;
/// The patch template that marks a single-faced token (CR 707.8a): a token
/// copy of an object that is not double-faced, whose copiable values are a
/// double-faced card's. It never transforms or converts, and a copy of it
/// takes the mark with the patch chain. Past [`MAX_TEMPLATES`], so it names no
/// exception.
pub const SINGLE_FACED: u16 = 0xFFFF;

/// Bit flags on [`CopyExcept::flags`].
pub mod flag {
    /// Replaces colours with [`super::CopyExcept::colours`] (CR 707.9b, 202.2f).
    pub const SET_COLOURS: u8 = 1;
    /// Replaces base P/T with [`super::CopyExcept::power`]/`toughness` (CR 707.9b).
    pub const SET_PT: u8 = 2;
    /// Removes mana cost (`no_cost = true`, `mana_value = 0`; CR 707.9b, 202.3a).
    pub const NO_COST: u8 = 4;
    /// The keywords of [`super::CopyExcept::add_keywords`] are the copy's only
    /// when the copy, with the exception's other changes, is a creature
    /// (CR 707.9f).
    pub const IF_CREATURE: u8 = 8;
}

/// One copy-exception template served by `Program::copy_except` (CR 707.9b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyExcept {
    pub flags: u8,
    pub colours: u8,
    pub power: i16,
    pub toughness: i16,
    pub add_subtypes: [u16; SUBTYPE_CELLS],
    /// Card types added to the face's (`Face::types` bits; CR 707.9b).
    pub add_types: u16,
    /// Supertype bits removed from the face's (CR 707.9b, 205.4).
    pub remove_supertypes: u8,
    /// Signature keyword bits added to the face's (CR 707.9a).
    pub add_keywords: u64,
    /// The name id the copy has (CR 707.9b, 201.2), `0` for the copied name.
    pub name: u32,
}

impl CopyExcept {
    pub const NONE: Self = Self {
        flags: 0,
        colours: 0,
        power: 0,
        toughness: 0,
        add_subtypes: [0; SUBTYPE_CELLS],
        add_types: 0,
        remove_supertypes: 0,
        add_keywords: 0,
        name: 0,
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

/// Packs `(dst, size)` registers into `CREATE_TOKEN_SIZED`'s first operand
/// (CR 111.3, 208.2): `dst` receives the token, `size` holds its power and
/// toughness, read once (a negative number is 0, CR 107.1b).
pub const fn pack_sized(dst: u8, size: u8) -> u16 {
    (dst as u16 & 7) | ((size as u16 & 7) << 3)
}
/// The register that receives the token (`CREATE_TOKEN_SIZED`).
pub const fn sized_dst(a: u16) -> u8 {
    (a & 7) as u8
}
/// The register that holds the token's size (`CREATE_TOKEN_SIZED`); its power
/// when the toughness has a register of its own ([`sized_toughness_reg`]).
pub const fn sized_reg(a: u16) -> u8 {
    ((a >> 3) & 7) as u8
}
/// Packs `(dst, power, toughness)` registers into `CREATE_TOKEN_SIZED`'s first
/// operand (CR 111.3, 208.2): a size whose two numbers differ ("a 1/X token").
/// Bit 9 says the toughness has its own register, bits 6 to 8.
pub const fn pack_sized_pt(dst: u8, power: u8, toughness: u8) -> u16 {
    pack_sized(dst, power) | ((toughness as u16 & 7) << 6) | SIZED_PT
}
/// The register that holds the toughness, when it is not the power's.
pub const fn sized_toughness_reg(a: u16) -> Option<u8> {
    if a & SIZED_PT != 0 {
        Some(((a >> 6) & 7) as u8)
    } else {
        None
    }
}
const SIZED_PT: u16 = 1 << 9;
