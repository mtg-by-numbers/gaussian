//! `gx-ir::effect::acts`: the payloads of copy, player-set and keyword-action
//! effects, one module each, moved unchanged out of `effect.rs` for its line cap.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

#[allow(unused_imports)] // the children's doc links name `super::Effect`
use super::Effect;

mod copy_spell;
pub use copy_spell::{CopySpell, CopySpellTo, CopyTo};
mod who;
pub use who::Players;
mod keyword_act;
pub use keyword_act::{AttachHost, CLASHED, KeptChoice, KeywordAct, ManifestKind};

/// The amount of an explore's event whose card is a land card (CR 701.44a).
pub const EXPLORED_LAND: i32 = 1;
/// The amount of an explore's event whose card is no land card.
pub const EXPLORED_NONLAND: i32 = 2;
