//! `gx-ir::effect::choose_kinds`: the payload of [`super::Effect::ChooseKinds`]
//! (CR 608.2d, 101.4): one permanent is picked for each of several kinds, and
//! every other permanent of a set is then acted on together.

use super::ChooseActKind;
use crate::filter::{Filter, ObjSet};

/// Who picks, and among whose permanents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KindsChooser {
    /// Each player in turn order from the active player picks among the
    /// permanents they control (CR 101.4).
    EachControls,
    /// The ability's controller picks, for each player in the game, among the
    /// permanents that player controls.
    ForEachPlayer,
    /// The ability's controller picks a different permanent for each kind, as many
    /// as can be, among those they control, and the picks are what `act` is done
    /// to (`pick` and `rest` are the same set; CR 609.3).
    You,
}

/// The choice [`super::Effect::ChooseKinds`] poses and what happens to the rest.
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
    /// The permanents acted on unless picked: a battlefield `Zone` set.
    pub rest: ObjSet,
    /// A pick list may be left empty even when it has candidates.
    pub up_to: bool,
    /// What happens to each permanent of `rest` that was not picked.
    pub act: ChooseActKind,
}
