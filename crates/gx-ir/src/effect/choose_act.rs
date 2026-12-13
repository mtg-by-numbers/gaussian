//! `gx-ir::effect::choose_act`: the payload of [`super::Effect::ChooseAct`]
//! (CR 608.2d, 609.3): one player chooses permanents they control, then the
//! choice is acted on together.

use super::Destination;

/// What happens to the permanents a [`ChooseAct`] chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChooseActKind {
    /// They move to the destination, one batch (CR 400.3).
    Move(Destination),
    /// They are destroyed (CR 701.8a).
    Destroy,
    /// They are destroyed and cannot be regenerated (CR 701.8c).
    DestroyNoRegen,
    /// They tap (CR 701.26a).
    Tap,
    /// They untap (CR 701.26b).
    Untap,
    /// Their controllers sacrifice them (CR 701.21a).
    Sacrifice,
}

/// The choice [`super::Effect::ChooseAct`] poses and what it does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChooseAct {
    /// Who chooses; the choice offers only the permanents this player controls.
    pub player: crate::filter::PlayerRef,
    /// A battlefield `Zone` set; whose is not said, the choice is among the
    /// chooser's own.
    pub set: crate::filter::ObjSet,
    /// How many: `n`, or every candidate when fewer (CR 609.3).
    pub n: u8,
    /// What the chosen permanents do.
    pub act: ChooseActKind,
}
