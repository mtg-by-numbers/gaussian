//! `gx-prog::spell::enchant`: who must control what an Aura enchants (CR 702.5a,
//! 303.4a: "enchant creature you control", "enchant artifact an opponent
//! controls"), relative to the Aura's controller (`Program::enchant_controller`).

/// Anyone.
pub const ANY: u8 = 0;
/// The Aura's controller.
pub const YOU: u8 = 1;
/// An opponent of the Aura's controller.
pub const OPPONENT: u8 = 2;
