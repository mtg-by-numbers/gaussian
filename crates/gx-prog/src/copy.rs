//! `gx-prog::copy`: compiled copy-exception templates (11 "Patch"; CR 707.9b).
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md); module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::SUBTYPE_CELLS;

/// Maximum 1-based template id in the 12-bit field of [`pack_op`].
pub const MAX_TEMPLATES: u16 = 0x0FFF;
/// The patch template that marks a single-faced token (CR 707.8a): a token
/// copy of an object that is not double-faced, whose copiable values are a
/// double-faced card's (or carry a double-faced token's mark). It never
/// transforms or converts, and a copy of it takes the mark with the patch
/// chain. Past [`MAX_TEMPLATES`], so it names no exception.
pub const SINGLE_FACED: u16 = 0xFFFF;
/// The patch template that marks a double-faced token whose front and back
/// faces both hold the same copied values (CR 707.8a, 712.6d): a token copy of
/// a double-faced permanent that is itself a copy, entering front face up.
/// Which face is up lives in `status::TRANSFORMED` rather than `slot.face`,
/// and its mana value is its copied face's (never the copied card's front
/// face, CR 202.3b). Past [`MAX_TEMPLATES`], so it names no exception.
pub const SAME_FACES: u16 = 0xFFFE;
/// As [`SAME_FACES`], except the token enters with its back face up
/// (CR 707.8a, 701.27h): `ZoneMove{Create}` sets `status::TRANSFORMED` on the
/// new battlefield permanent.
pub const SAME_FACES_BACK: u16 = 0xFFFD;
/// No exception's template reaches the marks.
const _: () = assert!(MAX_TEMPLATES < SAME_FACES_BACK);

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
    /// [`super::CopyExcept::add_types`] are the only card types of the copy: "it loses all other card
    /// types" (CR 707.9b, 205.1a). A subtype of a type it lost is lost too.
    pub const SET_TYPES: u8 = 16;
    /// The subtypes of [`super::CopyExcept::add_subtypes`] are the copy's only ones of their kind, the creature
    /// types or the artifact types (CR 707.9b, 205.1a); subtypes of other card types stay.
    pub const SET_SUBTYPES: u8 = 32;
    /// [`super::CopyExcept::colours`] are added: "in addition to its other colors" (CR 707.9b).
    pub const ADD_COLOURS: u8 = 64;
}

/// How many abilities one exception gives at most.
pub const GIVEN: usize = 2;

/// An ability that an exception gives, by where its routine is (CR 707.9a).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Given {
    #[default]
    None,
    /// The abilities of this entry of the effect table of the routine that makes the copy: only until
    /// the program is linked, which puts their routines here.
    Table(u8),
    /// The ability whose routine makes the copy ("it has this ability"): only until the program is
    /// linked, as [`Given::Table`].
    This,
    /// A triggered ability, by its routine.
    Trigger(u16),
    /// An activated ability, by its routine.
    Activated(u16),
    /// A static ability, by its routine.
    Static(u16),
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
    /// Supertype bits added to the face's (CR 707.9b, 205.4).
    pub add_supertypes: u8,
    /// Signature keyword bits added to the face's (CR 707.9a).
    pub add_keywords: u64,
    /// The other abilities added to the face's (CR 707.9a).
    pub given: [Given; GIVEN],
    /// The routine of "when you do", for a permanent that enters as this copy (CR 603.12, 707.9e); 0 for none.
    pub then: u16,
    /// The name id the copy has (CR 707.9b, 201.2), `0` for the copied name.
    pub name: u32,
    /// The copy was made by its card's own embalm ability (CR 702.128a).
    pub embalmed: bool,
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
        add_supertypes: 0,
        add_keywords: 0,
        given: [Given::None; GIVEN],
        then: 0,
        name: 0,
        embalmed: false,
    };
}

/// Packs `(reg, tapped, template)` into the first operand of `CREATE_TOKEN_COPY_EXCEPT`, and of
/// `COPY_STACK_OBJECT_EXCEPT`, whose flag says that new targets may be chosen (CR 707.10c).
pub const fn pack_op(reg: u8, tapped: bool, template: u16) -> u16 {
    (reg as u16 & 7) | ((tapped as u16) << 3) | ((template & MAX_TEMPLATES) << 4)
}
// Each part has its own bits: a later raise of the registers or of the templates breaks the build.
const _: () = assert!(crate::op::REGS <= 8 && MAX_TEMPLATES == u16::MAX >> 4);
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
