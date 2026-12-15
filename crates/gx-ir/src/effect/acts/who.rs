//! `gx-ir::effect::who`: [`Players`], moved out of [`super`] (the file-length cap).

/// Which players a target that may name a player may name (CR 102.2, 115.1c).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Players {
    /// Any player in the game.
    #[default]
    All,
    /// Only an opponent of the controller ("target opponent").
    Opponents,
}
