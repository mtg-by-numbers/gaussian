//! Layer-0 face records, face-down profiles, and 4-byte `CopyVal` packing
//! (02 `Face`, 11-copy-value.toml; CR 707.2, 708.2, 701.58a).

#[cfg(doc)]
use super::attach;

/// A face's characteristics before any effect: layer 0 of the walk (02 `Face`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Face {
    /// Card types (02-signature bit order).
    pub types: u16,
    /// Supertypes.
    pub supertypes: u8,
    /// Colours.
    pub colours: u8,
    /// Printed keywords (48 bits).
    pub keywords: u64,
    /// Printed power.
    pub power: i16,
    /// Printed toughness.
    pub toughness: i16,
    /// Name id.
    pub name: u32,
    /// Mana value.
    pub mana_value: u8,
    /// What kind of attachment the face is ([`attach`], CR 301.5, 301.6, 303.4).
    pub attach: u8,
    /// Aura enchant restriction (CR 702.5a, 303.4a); 0 is any permanent.
    /// Equipment and Fortifications read their own rule (301.5, 301.6).
    pub enchant: u16,
    /// Colours of protection (CR 702.16a), read with its protection keyword.
    pub protection: u8,
    /// Basic land types of landwalk (CR 702.14a, 702.14c): WUBRG order
    /// (`Program::basic_land_subtypes`), read with its landwalk keyword.
    pub landwalk: u8,
    /// The face has no mana cost (CR 118.6, 202.1b): unpayable, unlike `{0}`.
    pub no_cost: bool,
    /// Printed trample over planeswalkers (CR 702.19c, 702.19e), read with
    /// `kw::TRAMPLE`.
    pub trample_over_planeswalkers: bool,
}

/// Face-down profiles (`Slot.down`, `TurnFaceDown.cause`, CR 708.2, 701.40,
/// 701.58, 702.168).
pub mod face_down {
    /// Plain 2/2 creature with no abilities (CR 708.2a, 701.40a: manifest, morph).
    pub const PLAIN: u8 = 0;
    /// Cloaked or disguised 2/2 creature with ward {2} (CR 701.58a, 702.168b).
    pub const CLOAK: u8 = 1;
}

impl Face {
    /// The plain face-down profile (CR 708.2a): a 2/2 creature with no
    /// name, mana cost, colour, subtype or ability.
    pub const FACE_DOWN: Face = Face {
        types: crate::sba_cand::ty::CREATURE,
        supertypes: 0,
        colours: 0,
        keywords: 0,
        power: 2,
        toughness: 2,
        name: 0,
        mana_value: 0,
        attach: 0,
        enchant: 0,
        protection: 0,
        landwalk: 0,
        no_cost: true,
        trample_over_planeswalkers: false,
    };

    /// The cloaked face-down profile (CR 701.58a, 702.168b): a 2/2 creature
    /// with ward {2} and no name, mana cost, colour, subtype or other ability.
    pub const FACE_DOWN_CLOAK: Face = Face {
        keywords: crate::chars::kw::WARD,
        ..Self::FACE_DOWN
    };
}

/// `CopyVal` (11-copy-value.toml): copiable values by reference, 4 bytes.
pub mod copy_val {
    /// The face byte's bit that names a face-down profile, not a face.
    pub const PROFILE: u8 = 0x80;
    /// Packs card, face (or profile) and patch.
    pub const fn pack(card: u16, face: u8, patch: u8) -> u32 {
        card as u32 | (face as u32) << 16 | (patch as u32) << 24
    }
    /// The card.
    pub const fn card(v: u32) -> u16 {
        v as u16
    }
    /// The face byte.
    pub const fn face(v: u32) -> u8 {
        (v >> 16) as u8
    }
    /// The patch id (707.9b; 0 none).
    pub const fn patch(v: u32) -> u8 {
        (v >> 24) as u8
    }
    /// The `regs` of a copy effect's `CeRecord` holding `v` (06-ce-record).
    pub const fn to_regs(v: u32) -> [i16; 3] {
        [v as u16 as i16, (v >> 16) as u16 as i16, 0]
    }
    /// The `CopyVal` a copy effect's `regs` hold.
    pub const fn from_regs(r: [i16; 3]) -> u32 {
        r[0] as u16 as u32 | (r[1] as u16 as u32) << 16
    }
}
