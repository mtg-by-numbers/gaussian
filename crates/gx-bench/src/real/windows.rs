//! The routine id windows of [`super::RealBook`]'s program, and the proof that
//! they stay apart and below the engine's.

use super::statics;
use gx_core::trigger::keyword;
use gx_prog::spell::MAX_TRIGGERS;

/// Routine ids of mana abilities: `ABILITIES + card * 8 + i`.
pub(super) const ABILITIES: u16 = 0x2800;
/// Routine ids of a card's first [`NEAR`] triggered abilities:
/// `TRIGGERS + card * 8 + i`, below [`keyword::ENGINE_BASE`] for up to 1,023
/// cards. Every id of a face of up to eight triggers is where it always was.
pub const TRIGGERS: u16 = 0x4800;
/// Triggered abilities a card holds in the [`TRIGGERS`] window.
pub const NEAR: u8 = 8;
/// Routine ids of triggered abilities `NEAR..MAX_TRIGGERS` of a card (a face
/// of nine to twelve): `FAR + card * 4 + (i - 8)`, above the [`TRIGGERS`]
/// window and below [`keyword::ENGINE_BASE`] (owner decision 12-15, #3495).
pub const FAR: u16 = 0x6800;
/// Triggered abilities a card holds in the [`FAR`] window.
const FAR_PER_CARD: u16 = 4;

/// The routine id of triggered ability `i` of card row `card`: the one place
/// the trigger window's packing is written. `None` past [`MAX_TRIGGERS`], or
/// for a card whose id leaves the window.
pub fn trigger_routine(card: u16, i: u8) -> Option<u16> {
    let r = if i < NEAR {
        card.checked_mul(8)?.checked_add(TRIGGERS + u16::from(i))?
    } else if i < MAX_TRIGGERS {
        card.checked_mul(FAR_PER_CARD)?
            .checked_add(FAR + u16::from(i - NEAR))?
    } else {
        return None;
    };
    (r < keyword::ENGINE_BASE).then_some(r)
}

/// The card row and trigger index of triggered-ability routine `routine`
/// (the inverse of [`trigger_routine`]); `None` for any other id.
pub fn trigger_split(routine: u16) -> Option<(u16, u8)> {
    if (FAR..keyword::ENGINE_BASE).contains(&routine) {
        let k = routine - FAR;
        Some((k / FAR_PER_CARD, NEAR + (k % FAR_PER_CARD) as u8))
    } else {
        let k = routine.checked_sub(TRIGGERS)?;
        (k < FAR - TRIGGERS).then_some((k / 8, (k % 8) as u8))
    }
}

// The program's four windows, all below the engine's (D-1459-29): spells are
// card ids (`1..`), statics `0x0800`, abilities `0x2800`, triggers
// `0x4800`, each 8 per card over 1,023 cards; the engine's `keyword::ENGINE_BASE..=0x7FFF` never meets them (`tests/keyword_routine_window.rs`).
const _: () = assert!(keyword::ENGINE_BASE == 0x7C00);
const _: () = assert!(statics::BASE < statics::END);
const _: () = assert!(statics::END == ABILITIES);
const _: () = assert!(ABILITIES < TRIGGERS);
const _: () = assert!(TRIGGERS + 0x2000 == FAR);
const _: () = assert!(FAR + 1_023 * FAR_PER_CARD + FAR_PER_CARD <= keyword::ENGINE_BASE);
const _: () = assert!(MAX_TRIGGERS - NEAR <= FAR_PER_CARD as u8);
const _: () = assert!(keyword::WARD_LIFE_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::WARD_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::EXALTED_PUMP >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::FLANKING_DEBUFF >= keyword::ENGINE_BASE);
