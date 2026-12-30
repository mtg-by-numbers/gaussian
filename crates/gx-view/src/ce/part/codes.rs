//! Bitmasks and enum-like byte codes shared by [`super::Face`],
//! [`super::Static`] and [`super::Program`].

pub use gx_prog::static_cond::zone_bit;

/// A card definition's layout byte (02-card-def.toml `layout`): which
/// faces a card may be cast or played as (11 "Choosing a face").
pub mod layout {
    /// One face.
    pub const NORMAL: u8 = 0;
    /// Two halves, faces 1 and 2; face 0 is their combination (CR 709.4).
    pub const SPLIT: u8 = 1;
    /// A flip card (CR 710).
    pub const FLIP: u8 = 2;
    /// A transforming double-faced card (CR 712.2): cast front face up.
    pub const TRANSFORMING: u8 = 3;
    /// A modal double-faced card (CR 712.3): either face, chosen as cast
    /// or played (712.8b, 712.9).
    pub const MODAL: u8 = 4;
    /// A meld card (CR 713.1).
    pub const MELD: u8 = 5;
    /// An Adventurer card (CR 716.1): face 0 the creature, face 1 the inset.
    pub const ADVENTURE: u8 = 6;
    /// A Prototype card (CR 719.1): face 0 normal, face 1 prototyped inset.
    pub const PROTOTYPE: u8 = 7;
    /// A Class enchantment (CR 717.1).
    pub const CLASS: u8 = 8;
    /// A Case enchantment (CR 720.1).
    pub const CASE: u8 = 9;
    /// An Omen card (CR 721.1).
    pub const OMEN: u8 = 10;
    /// A Station card (CR 722.1).
    pub const STATION: u8 = 11;
    /// A Prepare card (CR 723.1).
    pub const PREPARE: u8 = 12;
    /// A Room split enchantment (CR 709.5).
    pub const ROOM: u8 = 13;
    /// A card with bestow (CR 702.103): face 0 the card, face 1 the bestowed
    /// Aura (702.103b).
    pub const BESTOW: u8 = 14;
    /// A card with mutate (CR 702.140): face 0 the card, face 1 the mutating creature spell
    /// (702.140a).
    pub const MUTATE: u8 = 15;

    /// Whether face 1 of a card of layout `l` is the card itself cast for an alternative cost of its
    /// own (CR 118.9, 702.103a, 702.140a), with the abilities of face 0.
    #[inline]
    pub const fn own_cost(l: u8) -> bool {
        matches!(l, BESTOW | MUTATE)
    }

    /// Whether a card of layout `l` is double-faced (CR 712.1): the one that
    /// transforms, converts, enters transformed and is a "transformed
    /// permanent". Any other second face (a flip card's lower half, an inset, a
    /// half, a prototype) is on the card's one front.
    #[inline]
    pub const fn double_faced(l: u8) -> bool {
        matches!(l, TRANSFORMING | MODAL)
    }
}

/// The `split` bits of a split card's flags (`Program::split_flags`).
pub mod split {
    /// The card has fuse: from a hand its two halves may be cast together as
    /// one fused split spell (CR 702.102a).
    pub const FUSE: u8 = 1;
    /// Face 2 has aftermath: it is cast only from its owner's graveyard
    /// (CR 702.127a).
    pub const AFTERMATH: u8 = 2;
}

/// Case trigger gating modes (CR 720.3a, 720.3c).
pub mod case_gate {
    /// Ordinary trigger (not gated by Case solved designation).
    pub const NONE: u8 = 0;
    /// `"Solved —"` trigger: functions only while solved (CR 720.3c).
    pub const REQUIRES_SOLVED: u8 = 1;
    /// `"To solve —"` trigger: functions only while unsolved (CR 720.3a).
    pub const TO_SOLVE: u8 = 2;

    /// Whether a trigger with `gate` functions given the permanent's solved state.
    #[inline]
    pub const fn active(gate: u8, solved: bool) -> bool {
        match gate {
            REQUIRES_SOLVED => solved,
            TO_SOLVE => !solved,
            _ => true,
        }
    }
}

/// Static ability condition codes, re-exported from [`gx_prog::static_cond`].
pub mod static_cond {
    pub use gx_prog::static_cond::*;

    /// Whether a static with condition `code` applies given `monarch` and
    /// whether its controller holds the city's blessing.
    #[inline]
    pub const fn active(code: u8, monarch: bool, controller_blessed: bool) -> bool {
        match code {
            MONARCH => monarch,
            TEN_PERMANENTS => false,
            CITYS_BLESSING => controller_blessed,
            _ => true,
        }
    }
}

/// Linked part codes (CR 607.2a, 613.4b, 613.1d): the low byte of the `arg` of
/// a layer-7b `SetPt` or layer-4 `AddChosenType` part, the link in bits 8..16.
/// The walk resolves it against the last card exiled with its source
/// (`ce::linked::part_of`); a plain part of either op has `arg` 0.
pub mod linked {
    /// Base size becomes the last linked card's printed one (CR 613.4b).
    pub const SET_PT: u64 = 1;
    /// The last linked card's creature types are added (CR 613.1d, 205.3m).
    pub const ADD_TYPES: u64 = 2;

    /// No link: the chosen land type is set, not added (CR 205.1a, 305.7; `chars::chosen`).
    pub const SET_LAND: u64 = 3;

    /// The `arg` of a linked part of kind `kind` under link `link`.
    pub const fn arg(kind: u64, link: u8) -> u64 {
        kind | ((link as u64) << 8)
    }
}

/// [`super::Face::attach`] codes.
pub mod attach {
    /// Not an attachment: attached to anything, it becomes unattached (704.5p).
    pub const NONE: u8 = 0;
    /// An Aura (CR 303.4): attached illegally, it goes to the graveyard (704.5m).
    pub const AURA: u8 = 1;
    /// Equipment (CR 301.5): attaches to a creature; otherwise unattached (704.5n).
    pub const EQUIPMENT: u8 = 2;
    /// A Fortification (CR 301.6): attaches to a land; otherwise unattached (704.5n).
    pub const FORTIFICATION: u8 = 3;
    /// Bit in [`super::Face::enchant`] (bit 15, the spare bit no card type
    /// uses; `02-signature.toml`): this Aura enchants a player rather than a
    /// permanent (CR 702.5d, 303.4a). Which player is read from
    /// [`super::Program::enchant_controller`] (`ANY`, `YOU`, or `OPPONENT`).
    pub const ENCHANT_PLAYER: u16 = 0x8000;
}
