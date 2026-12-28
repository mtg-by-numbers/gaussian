//! Layer-0 face records, face-down profiles, and 4-byte `CopyVal` packing
//! (02 `Face`, 11-copy-value.toml; CR 707.2, 708.2, 701.58a).

use super::attach;

/// Bit mask for the 2-bit `attach` field in byte 0 of `02-face.toml`'s reserve.
const ATTACH_MASK: u8 = 0b11;
/// Bit shift for the 5-bit `landwalk` field in byte 0 of `02-face.toml`'s reserve.
const LANDWALK_SHIFT: u32 = 2;
/// Number of basic land types encoded in `Face::landwalk` (WUBRG order).
const BASIC_LAND_TYPES: u32 = 5;
/// Bit mask for the 5-bit `landwalk` field.
const LANDWALK_MASK: u8 = (1 << BASIC_LAND_TYPES) - 1;

const _: () = {
    assert!(attach::NONE < 4);
    assert!(attach::AURA < 4);
    assert!(attach::EQUIPMENT < 4);
    assert!(attach::FORTIFICATION < 4);
    assert!((LANDWALK_MASK as u16) < (1u16 << 5));
    assert!((ATTACH_MASK as u16 & ((LANDWALK_MASK as u16) << LANDWALK_SHIFT)) == 0);
    assert!(((LANDWALK_MASK as u16) << LANDWALK_SHIFT) < (1u16 << 7));
};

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
    /// Aura enchant restriction (CR 702.5a, 702.5d, 303.4a); 0 is any
    /// permanent, [`attach::ENCHANT_PLAYER`] (`0x8000`) is a player (whose
    /// relation is read from `Program::enchant_controller`). Equipment and
    /// Fortifications read their own rule (301.5, 301.6); an Equipment with
    /// reconfigure holds `CREATURE` here (CR 301.5c, 702.151).
    pub enchant: u16,
    /// Colours of protection (CR 702.16a), read with its protection keyword.
    pub protection: u8,
    /// Basic land types of landwalk (CR 702.14a, 702.14c): WUBRG order
    /// (`Program::basic_land_subtypes`), read with its landwalk keyword.
    pub landwalk: u8,
    /// Printed total toxic value (CR 702.164b), read with `kw::TOXIC`.
    pub toxic: u8,
    /// The face has no mana cost (CR 118.6, 202.1b): unpayable, unlike `{0}`.
    pub no_cost: bool,
    /// Printed trample over planeswalkers (CR 702.19c, 702.19e), read with
    /// `kw::TRAMPLE`.
    pub trample_over_planeswalkers: bool,
    /// The face's spell is cast with sorcery timing (CR 307.5, 117.1a): its
    /// spell's timing is sorcery and it has no printed flash (702.8a), so a
    /// cast listing whose window is shut refuses it without reading the spell.
    /// False when the program does not say (the listing then reads the spell).
    pub sorcery_timed: bool,
}

/// Face-down profiles (`Slot.down`, `TurnFaceDown.cause`, `PushSpell` `c` bits
/// 16..23, CR 708.2, 701.40, 701.58, 702.168).
pub mod face_down {
    /// Plain 2/2 creature with no abilities (CR 708.2a, 701.40a: manifest, morph).
    pub const PLAIN: u8 = 0;
    /// Cloaked 2/2 creature with ward {2} (CR 701.58a).
    pub const CLOAK: u8 = 1;
    /// Disguised 2/2 creature with ward {2} (CR 702.168b): shares the ward {2}
    /// face with cloak, but is distinct from `CLOAK` so turning face up does
    /// not offer the cloak's mana-cost way (CR 701.58c).
    pub const DISGUISE: u8 = 2;
    /// A manifested 2/2 creature with no abilities (CR 701.40a): the plain
    /// face of 708.2a, but distinct from `PLAIN` so turning face up offers the
    /// mana-cost way even for a card with morph or disguise (CR 701.40c,
    /// 701.40d).
    pub const MANIFEST: u8 = 3;
    /// A 2/2 Cyberman artifact creature (CR 708.2: what the effect that put it there lists); its subtype
    /// is [`Program::face_down_subtype`](super::Program::face_down_subtype).
    pub const CYBERMAN: u8 = 4;
    /// A 5/5 artifact creature (CR 708.2).
    pub const ARTIFACT_5_5: u8 = 5;
    /// A Forest land (CR 708.2, 305.6): no creature.
    pub const FOREST: u8 = 6;
}

impl Face {
    /// The default face-down face of profile `profile` (`Program::face_down`,
    /// moved here unchanged for the file-length cap).
    pub const fn of_profile(profile: u8) -> Face {
        use gx_prog::subtype_kinds::ty;
        match profile {
            face_down::CLOAK | face_down::DISGUISE => Face::FACE_DOWN_CLOAK,
            face_down::CYBERMAN => Face {
                types: ty::ARTIFACT | ty::CREATURE,
                ..Face::FACE_DOWN
            },
            face_down::ARTIFACT_5_5 => Face {
                types: ty::ARTIFACT | ty::CREATURE,
                power: 5,
                toughness: 5,
                ..Face::FACE_DOWN
            },
            face_down::FOREST => Face {
                types: ty::LAND,
                ..Face::NOTHING
            },
            _ => Face::FACE_DOWN,
        }
    }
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
        toxic: 0,
        no_cost: true,
        trample_over_planeswalkers: false,
        sorcery_timed: false,
    };

    /// A card with no characteristics, as one face down in exile (CR 406.3a).
    pub const NOTHING: Face = Face {
        types: 0,
        power: 0,
        toughness: 0,
        ..Self::FACE_DOWN
    };

    /// The cloaked face-down profile (CR 701.58a, 702.168b): a 2/2 creature
    /// with ward {2} and no name, mana cost, colour, subtype or other ability.
    pub const FACE_DOWN_CLOAK: Face = Face {
        keywords: crate::chars::kw::WARD,
        ..Self::FACE_DOWN
    };

    /// Packs `attach`, `landwalk`, `enchant` and `protection` into the 4-byte
    /// reserve of `02-face.toml` (little endian): byte 0 holds `attach` in
    /// bits 0..=1 and `landwalk` in bits 2..=6 (bit 7 free), bytes 1..=2 hold
    /// `enchant`, and byte 3 holds `protection`.
    pub const fn mech_bytes(&self) -> [u8; 4] {
        let [en_lo, en_hi] = self.enchant.to_le_bytes();
        [
            (self.attach & ATTACH_MASK) | ((self.landwalk & LANDWALK_MASK) << LANDWALK_SHIFT),
            en_lo,
            en_hi,
            self.protection,
        ]
    }

    /// Unpacks the 4-byte `02-face.toml` reserve (little endian) into
    /// `attach`, `landwalk`, `enchant` and `protection`.
    pub const fn with_mech_bytes(mut self, b: [u8; 4]) -> Face {
        self.attach = b[0] & ATTACH_MASK;
        self.landwalk = (b[0] >> LANDWALK_SHIFT) & LANDWALK_MASK;
        self.enchant = u16::from_le_bytes([b[1], b[2]]);
        self.protection = b[3];
        self
    }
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
    /// Whether `v` names more than a card's face: a face-down profile or a patch. One test of the word.
    pub const fn more_than_a_face(v: u32) -> bool {
        v >> 23 != 0
    }
    /// The `regs` of a copy effect's `CeRecord` holding `v` (06-ce-record).
    pub const fn to_regs(v: u32) -> [i16; 3] {
        // Fits: the u32 `v` split into two 16-bit halves, each stored bit for bit.
        [v as u16 as i16, (v >> 16) as u16 as i16, 0]
    }
    /// The `CopyVal` a copy effect's `regs` hold.
    pub const fn from_regs(r: [i16; 3]) -> u32 {
        r[0] as u16 as u32 | (r[1] as u16 as u32) << 16
    }
}
