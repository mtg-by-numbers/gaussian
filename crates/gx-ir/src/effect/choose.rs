//! `gx-ir::effect::choose`: the payloads of the choose effects (CR 608.2c, 701),
//! one module each, moved unchanged out of `effect.rs` for its line cap.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::Destination;
#[allow(unused_imports)] // the children's doc links name `super::Effect`
use super::Effect;

mod choose_act;
pub use choose_act::{ChooseAct, ChooseActKind};
mod choose_rest;
pub use choose_rest::{ChooseRest, RestChooser};
mod pick;
pub use pick::{ChoosePile, KEPT, Pick, PickRule, Share};
mod choose_kinds;
pub use choose_kinds::{ChooseKinds, KindsChooser};
mod choose_each;
pub use choose_each::{ChooseEach, EachChooser, EachSeats};
mod choose_cards;
pub use choose_cards::ChooseCards;
