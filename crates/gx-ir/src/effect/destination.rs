//! `gx-ir::effect::destination`: [`Destination`], moved out of [`super`] (the file-length cap).

/// A destination of a move (CR 400.3: a card goes to its owner's zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Destination {
    /// Its owner's hand.
    Hand,
    /// Its owner's graveyard.
    Graveyard,
    /// Exile.
    Exile,
    /// Its owner's library, on top.
    LibraryTop,
    /// Its owner's library, on the bottom.
    LibraryBottom,
    // M1T-15c (D-LABEL append)
    /// Its owner's library, `n`th from the top (`n` from 2): `n - 1` cards
    /// above it, or on the bottom when the library holds fewer than `n`
    /// cards (CR 401.7).
    LibraryFromTop(u8),
    // RS-701-24d (D-LABEL append)
    /// Its owner's library, shuffled in: the object joins the library and
    /// that library is shuffled, even when the object goes elsewhere or is
    /// gone (CR 701.24a, 701.24c); moving a set shuffles each library once,
    /// even when the set is empty (CR 701.24d).
    LibraryShuffled,
    // #2368 (D-LABEL append)
    /// Its owner's library, on top or on the bottom as that owner chooses on
    /// resolution (CR 401.4, 400.3). One object only; the compiler refuses a
    /// set.
    LibraryTopOrBottom,
}
