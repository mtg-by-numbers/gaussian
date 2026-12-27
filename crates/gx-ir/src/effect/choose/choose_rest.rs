//! `gx-ir::effect::choose_rest`: the payload of [`super::Effect::ChooseRest`]
//! (CR 608.2d, 609.3, 101.4): permanents are chosen, then every other
//! permanent of a set is acted on, together.

use super::ChooseActKind;
use crate::filter::{ObjSet, PlayerRef};
use crate::value::Value;

/// Who chooses, and among whose permanents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RestChooser {
    /// The player chooses among the permanents they control.
    Controls(PlayerRef),
    /// Each player in turn order from the active player chooses among the
    /// permanents they control (CR 101.4); the choices are made before any act.
    EachControls,
    /// The ability's controller chooses up to `n` of any player's permanents.
    Any,
}

/// The choice [`super::Effect::ChooseRest`] poses and what happens to the rest.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChooseRest {
    /// Who chooses and among whose permanents.
    pub chooser: RestChooser,
    /// The permanents offered: a battlefield `Zone` set (what the chooser
    /// controls is the chooser's own, not part of the set).
    pub pick: ObjSet,
    /// The permanents acted on unless chosen: a battlefield `Zone` set.
    pub rest: ObjSet,
    /// How many each chooser picks; one that is not fixed is counted once, before the first
    /// chooser picks, and never beside `up_to`.
    pub n: Value,
    /// A chooser may pick fewer, none included.
    pub up_to: bool,
    /// What happens to each permanent of `rest` that was not chosen.
    pub act: ChooseActKind,
}
