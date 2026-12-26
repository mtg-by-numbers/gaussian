//! `gx-ir::effect::choose_kinds`: the payload of [`super::Effect::ChooseKinds`]
//! (CR 608.2d, 101.4): one permanent is picked for each of several kinds, and
//! either the picks themselves (`rest: None`) or every other permanent of a set
//! (`rest: Some(_)`) is then acted on together.

use super::ChooseActKind;
use crate::filter::{Filter, ObjSet, PlayerRef};

/// Who picks, and among whose permanents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KindsChooser {
    /// Each player in turn order from the active player picks among the
    /// permanents they control (CR 101.4).
    EachControls,
    /// The ability's controller picks, for each player in the game, among the
    /// permanents that player controls.
    ForEachPlayer,
    /// One player picks among the permanents they control (CR 608.2d).
    Controls(PlayerRef),
}

/// The choice [`super::Effect::ChooseKinds`] poses and what happens to the
/// chosen permanents or to the rest.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChooseKinds {
    /// Who picks and among whose permanents.
    pub chooser: KindsChooser,
    /// One pick list per entry: the permanents of `pick` that pass it. A
    /// permanent that passes two entries may be picked for both.
    pub kinds: Vec<Filter>,
    /// The permanents offered, a battlefield `Zone` set (control is the
    /// chooser's business, not part of the set).
    pub pick: ObjSet,
    /// The permanents acted on unless picked (`Some`: battlefield `Zone` set),
    /// or `None` when the picked permanents themselves are acted on.
    pub rest: Option<ObjSet>,
    /// A pick list may be left empty even when it has candidates.
    pub up_to: bool,
    /// What happens to each affected permanent.
    pub act: ChooseActKind,
}
