//! `gx-ir::effect::choose_cards`: the payload of [`super::Effect::ChooseCards`]
//! (CR 608.2d, 400.3). Moved out of [`super`] unchanged (the file-length cap);
//! `gx_ir::effect::ChooseCards` re-exports it.

use super::Destination;

/// The cards [`super::Effect::ChooseCards`] chooses and where they go.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChooseCards {
    /// Who chooses: the owner of the hand or graveyard `set` names, or, for a
    /// graveyard set, any player (CR 608.2d).
    pub player: crate::filter::PlayerRef,
    /// The cards to choose among: a `Zone` set of `player`'s hand or graveyard,
    /// or of any players' graveyards.
    pub set: crate::filter::ObjSet,
    /// How many: `n`, or every candidate when fewer (CR 609.3).
    pub n: u8,
    /// "Up to `n`": the chooser may take fewer, none included.
    pub upto: bool,
    /// Where the chosen cards go; `None` is onto the battlefield under the
    /// chooser's control (CR 110.2a).
    pub to: Option<Destination>,
    /// Onto the battlefield tapped (CR 614.1d); `false` for any other `to`.
    pub tapped: bool,
}
