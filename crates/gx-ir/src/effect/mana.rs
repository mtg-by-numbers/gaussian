//! `gx-ir::effect::mana`: [`Mana`], moved out of [`super`] (the file-length cap).

/// One mana type `ADD_MANA` adds: W, U, B, R, G, colourless (CR 106.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mana {
    /// White.
    W,
    /// Blue.
    U,
    /// Black.
    B,
    /// Red.
    R,
    /// Green.
    G,
    /// Colourless.
    C,
    /// The colour its source's controller chose as it entered (CR 607.2,
    /// 106.1). Its number, 7, is the engine's chosen-colour mana type.
    Chosen = 7,
    // M1DB-1 (IR 105)
    /// One mana of any one colour, chosen as it is added (CR 106.1, 106.4):
    /// only in a restricted production (`crate::mana::ManaMore`), which
    /// `gx-compile` splits into one mana ability per colour (CR 605.1a), so
    /// no unit of this type is ever added. It prints no symbol (CR 903.4).
    Any = 8,
}
