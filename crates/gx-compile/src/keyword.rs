//! `gx-compile::keyword`: keywords expanded into abilities, statics, replacements, checks.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

pub use crate::layout::keyword_bit;

/// One row of the keyword expansion contract.
#[derive(Clone, Copy, Debug)]
pub struct Contract {
    /// The oracle-grammar kind name (`Keyword::of` accepts it).
    pub kind: &'static str,
    /// The CR id of the keyword's own rule (`702.9`; one letter more for a subrule such as `702.19c`).
    pub cr: &'static str,
    /// The signature bit (`keyword_bit`); one bit, or `0` for a keyword
    /// expanded outside the signature mask (such as `TrampleOverPlaneswalkers`).
    pub bit: u64,
    /// A scenario under `scenarios/702/` that cites `cr` and plays the
    /// keyword; `None` only while no scenario exists.
    pub proof: Option<&'static str>,
}

/// Expansion contract for every unparameterised keyword accepted by `Keyword::of`.
pub const CONTRACT: &[Contract] = &[
    Contract {
        kind: "Flying",
        cr: "702.9",
        bit: kw::FLYING,
        proof: Some("flying-twice-blocked-only-by-reach.scn"),
    },
    Contract {
        kind: "Reach",
        cr: "702.17",
        bit: kw::REACH,
        proof: Some("flying-twice-blocked-only-by-reach.scn"),
    },
    Contract {
        kind: "FirstStrike",
        cr: "702.7",
        bit: kw::FIRST_STRIKE,
        proof: Some("first-strike-twice-strikes-once.scn"),
    },
    Contract {
        kind: "DoubleStrike",
        cr: "702.4",
        bit: kw::DOUBLE_STRIKE,
        proof: Some("double-strike-twice-strikes-twice.scn"),
    },
    Contract {
        kind: "Deathtouch",
        cr: "702.2",
        bit: kw::DEATHTOUCH,
        proof: Some("deathtouch-twice-destroys-the-blocker.scn"),
    },
    Contract {
        kind: "Lifelink",
        cr: "702.15",
        bit: kw::LIFELINK,
        proof: Some("lifelink-twice-gains-once.scn"),
    },
    Contract {
        kind: "Trample",
        cr: "702.19",
        bit: kw::TRAMPLE,
        proof: Some("trample-twice-passes-the-excess.scn"),
    },
    Contract {
        kind: "Vigilance",
        cr: "702.20",
        bit: kw::VIGILANCE,
        proof: Some("vigilance-twice-attacks-untapped.scn"),
    },
    Contract {
        kind: "Haste",
        cr: "702.10",
        bit: kw::HASTE,
        proof: Some("haste-twice-attacks-when-sick.scn"),
    },
    Contract {
        kind: "Menace",
        cr: "702.111",
        bit: kw::MENACE,
        proof: Some("menace-is-an-evasion-ability.scn"),
    },
    Contract {
        kind: "Defender",
        cr: "702.3",
        bit: kw::DEFENDER,
        proof: Some("defender-twice-never-attacks.scn"),
    },
    Contract {
        kind: "Indestructible",
        cr: "702.12",
        bit: kw::INDESTRUCTIBLE,
        proof: Some("indestructible-twice-survives-lethal-damage.scn"),
    },
    Contract {
        kind: "Infect",
        cr: "702.90",
        bit: kw::INFECT,
        proof: Some("infect-twice-deals-minus-counters.scn"),
    },
    Contract {
        kind: "Wither",
        cr: "702.80",
        bit: kw::WITHER,
        proof: Some("wither-twice-deals-minus-counters.scn"),
    },
    Contract {
        kind: "Fear",
        cr: "702.36",
        bit: kw::FEAR,
        proof: Some("fear-twice-blocked-by-black-or-artifact.scn"),
    },
    Contract {
        kind: "Intimidate",
        cr: "702.13",
        bit: kw::INTIMIDATE,
        proof: Some("intimidate-twice-needs-a-shared-colour.scn"),
    },
    Contract {
        kind: "Shadow",
        cr: "702.28",
        bit: kw::SHADOW,
        proof: Some("shadow-twice-blocked-only-by-shadow.scn"),
    },
    Contract {
        kind: "Horsemanship",
        cr: "702.31",
        bit: kw::HORSEMANSHIP,
        proof: Some("horsemanship-twice-blocked-only-by-riders.scn"),
    },
    Contract {
        kind: "Skulk",
        cr: "702.118",
        bit: kw::SKULK,
        proof: Some("skulk-is-an-evasion-ability.scn"),
    },
    Contract {
        kind: "Decayed",
        cr: "702.147",
        bit: kw::DECAYED,
        proof: Some("decayed-creature-cannot-block.scn"),
    },
    Contract {
        kind: "Flash",
        cr: "702.8",
        bit: kw::FLASH,
        proof: Some("flash-twice-casts-at-instant-speed.scn"),
    },
    Contract {
        kind: "Hexproof",
        cr: "702.11",
        bit: kw::HEXPROOF,
        proof: Some("hexproof-twice-is-not-targeted-by-opponents.scn"),
    },
    Contract {
        kind: "Shroud",
        cr: "702.18",
        bit: kw::SHROUD,
        proof: Some("shroud-twice-is-not-targeted-by-anyone.scn"),
    },
    Contract {
        kind: "Devoid",
        cr: "702.114",
        bit: kw::DEVOID,
        proof: Some("devoid-is-colourless-everywhere.scn"),
    },
    Contract {
        kind: "TrampleOverPlaneswalkers",
        cr: "702.19c",
        bit: 0,
        proof: Some("trample-over-planeswalkers-excess-goes-to-its-controller.scn"),
    },
    Contract {
        kind: "Exalted",
        cr: "702.83",
        bit: kw::EXALTED,
        proof: Some("exalted-pumps-a-lone-attacker.scn"),
    },
    Contract {
        kind: "Flanking",
        cr: "702.25",
        bit: kw::FLANKING,
        proof: Some("flanking-weakens-non-flanking-blocker.scn"),
    },
    Contract {
        kind: "Phasing",
        cr: "702.26",
        bit: kw::PHASING,
        proof: Some("a-real-card-with-phasing-phases-out-at-its-controllers-untap-step.scn"),
    },
];
