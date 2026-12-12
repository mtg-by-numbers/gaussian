//! The routine id windows of [`super::RealBook`]'s program, and the proof that
//! they stay apart and below the engine's.

use super::statics;
use gx_core::trigger::keyword;

/// Routine ids of mana abilities: `ABILITIES + card * 8 + i`.
pub(super) const ABILITIES: u16 = 0x2800;
/// Routine ids of triggered abilities: `TRIGGERS + card * 8 + i`, below
/// [`keyword::ENGINE_BASE`] for up to 1,023 cards.
pub const TRIGGERS: u16 = 0x4800;

// The program's four windows, all below the engine's (D-1459-29): spells are
// card ids (`1..`), statics `0x0800`, abilities `0x2800`, triggers
// `0x4800`, each 8 per card over 1,023 cards; the engine's `keyword::ENGINE_BASE..=0x7FFF` never meets them (`tests/keyword_routine_window.rs`).
const _: () = assert!(keyword::ENGINE_BASE == 0x7C00);
const _: () = assert!(statics::BASE < statics::END);
const _: () = assert!(statics::END == ABILITIES);
const _: () = assert!(ABILITIES < TRIGGERS);
const _: () = assert!(TRIGGERS + 0x2000 <= keyword::ENGINE_BASE);
const _: () = assert!(keyword::WARD_LIFE_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::WARD_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::EXALTED_PUMP >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::FLANKING_DEBUFF >= keyword::ENGINE_BASE);
