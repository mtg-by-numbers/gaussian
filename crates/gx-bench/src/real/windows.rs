//! The routine id windows of [`super::RealBook`]'s program, and the proof that
//! they stay apart and below the engine's.

use super::statics;
use gx_core::trigger::keyword;
use gx_prog::spell::{MAX_ABILITIES, MAX_TRIGGERS};

/// Routine ids of a card's first [`NEAR`] activated abilities: `ABILITIES + card * 8 + i`.
const ABILITIES: u16 = 0x2C00;
/// Routine ids of activated abilities `NEAR..MAX_ABILITIES` of a card: `FAR_ABILITIES + card * FAR_ABILITIES_PER_CARD + (i - 8)`,
/// between the statics' window and [`ABILITIES`].
pub const FAR_ABILITIES: u16 = 0x1C00;
/// Activated abilities a card holds in the [`FAR_ABILITIES`] window.
const FAR_ABILITIES_PER_CARD: u16 = 4;
/// Routine ids of a card's first [`NEAR`] triggered abilities:
/// `TRIGGERS + card * 8 + i`, below [`keyword::ENGINE_BASE`] for up to 1,023
/// cards. Every id of a face of up to eight triggers is where it always was.
pub const TRIGGERS: u16 = 0x4C00;
/// Triggered abilities a card holds in the [`TRIGGERS`] window, and activated ones in the [`ABILITIES`] window.
pub const NEAR: u8 = 8;
/// Routine ids of triggered abilities `NEAR..MAX_TRIGGERS` of a card (a face
/// of nine to twelve): `FAR + card * 4 + (i - 8)`, above the [`TRIGGERS`]
/// window and below [`keyword::ENGINE_BASE`] (owner decision 12-15, #3495).
pub const FAR: u16 = 0x6C00;
/// Triggered abilities a card holds in the [`FAR`] window.
const FAR_PER_CARD: u16 = 4;

/// The routine id of activated ability `i` of card row `card`: the one place that window's packing is written. `None`
/// past [`MAX_ABILITIES`], or for a card whose id leaves the window.
#[inline]
pub fn ability_routine(card: u16, i: u8) -> Option<u16> {
    let (r, end) = if i < NEAR {
        let r = card.checked_mul(8)?.checked_add(ABILITIES + u16::from(i));
        (r?, TRIGGERS)
    } else if i < MAX_ABILITIES {
        let r = card.checked_mul(FAR_ABILITIES_PER_CARD)?;
        (
            r.checked_add(FAR_ABILITIES + u16::from(i - NEAR))?,
            ABILITIES,
        )
    } else {
        return None;
    };
    (r < end).then_some(r)
}

/// The card row and ability index of activated-ability routine `routine` (the inverse of [`ability_routine`]);
/// `None` for any other id.
#[inline]
pub fn ability_split(routine: u16) -> Option<(u16, u8)> {
    if (ABILITIES..TRIGGERS).contains(&routine) {
        let k = routine - ABILITIES;
        Some((k / 8, (k % 8) as u8))
    } else {
        let k = routine.checked_sub(FAR_ABILITIES)?;
        (k < ABILITIES - FAR_ABILITIES).then_some((
            k / FAR_ABILITIES_PER_CARD,
            NEAR + (k % FAR_ABILITIES_PER_CARD) as u8,
        ))
    }
}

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
// card ids (`1..`), statics `0x0800` (5,120 of them), abilities `0x1C00` and `0x2C00`, triggers
// `0x4C00`, over 1,023 cards; the engine's `keyword::ENGINE_BASE..=0x7FFF` never meets them (`tests/keyword_routine_window.rs`).
const _: () = assert!(keyword::ENGINE_BASE == 0x7C00);
const _: () = assert!(statics::BASE < statics::END);
const _: () = assert!(statics::END == FAR_ABILITIES);
const _: () = assert!(FAR_ABILITIES + 1_024 * FAR_ABILITIES_PER_CARD == ABILITIES);
const _: () = assert!(MAX_ABILITIES - NEAR <= FAR_ABILITIES_PER_CARD as u8);
const _: () = assert!(ABILITIES < TRIGGERS);
const _: () = assert!(TRIGGERS + 0x2000 == FAR);
const _: () = assert!(FAR + 1_023 * FAR_PER_CARD + FAR_PER_CARD <= keyword::ENGINE_BASE);
const _: () = assert!(MAX_TRIGGERS - NEAR <= FAR_PER_CARD as u8);
const _: () = assert!(keyword::WARD_LIFE_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::WARD_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::EXALTED_PUMP >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::FLANKING_DEBUFF >= keyword::ENGINE_BASE);
