//! `gx-ir::effect::destination`: [`Destination`], moved out of [`super`] (the file-length cap).

/// The id under which a move beneath a counted number of cards binds that number, just before it: no other
/// `Effect::BindValue` numbers this high.
pub const BENEATH: u8 = 0xFE;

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
    // #3755 (D-LABEL append)
    /// The battlefield under the chooser's control, attached to the object
    /// `ObjRef` names as it enters (CR 303.4h, 303.4i, 301.5e): "put an Aura
    /// or Equipment card onto the battlefield attached to this creature". An
    /// Aura that cannot enchant the host stays where it is; an Equipment that
    /// cannot be attached to it enters unattached. Only a `ChooseCards` names it.
    BattlefieldAttached(crate::filter::ObjRef),
    // #3755 (D-LABEL append)
    /// The battlefield under the ability controller's control, though another
    /// player chose the card from a graveyard (CR 110.2a, 608.2d): "an opponent
    /// chooses an artifact card in their graveyard; put that card onto the
    /// battlefield under your control". Only a `ChooseCards` names it.
    BattlefieldYours,
    // #5152 (D-LABEL append)
    /// Its owner's library, on the bottom in a random order (CR 401.4, 400.3).
    LibraryBottomRandom,
    /// Its owner's library, on top, several in the order the ability's controller picks: the text
    /// gives the order to them, where [`Destination::LibraryTop`] leaves it to the owner (CR 401.4, 101.1).
    LibraryTopYourOrder,
    /// Exile, face down: the player who looked at the card before may look at it as long as it stays
    /// there, and no other player (CR 406.3). The take of a look and the move of a whole hand name it.
    ExileFaceDown,
    /// Its owner's library, on top or on the bottom as the ability's controller chooses on resolution: the
    /// text gives the choice to them, where [`Destination::LibraryTopOrBottom`] leaves it to the owner (CR 608.2d,
    /// 401.4, 101.1). One object only.
    LibraryTopOrBottomYours,
    /// Its owner's library, beneath as many cards from the top as the number an earlier
    /// `Effect::BindValue` of this id counted, or on the bottom when the library holds no more (CR 401.7, 608.2h).
    LibraryBeneath(u8),
    /// The command zone (CR 408.1): "returns each commander they control from the battlefield to the command
    /// zone".
    CommandZone,
    // #8145 (D-LABEL append)
    /// [`Destination::ExileFaceDown`] for a pile that is then shuffled (CR 701.24a): nobody can tell which of its
    /// cards is which, so a later put of the pile onto the battlefield is in a random order.
    ExilePileShuffled,
}

impl Destination {
    /// Whether the move is to a library (CR 401.4, 605.1a).
    #[must_use]
    pub const fn is_library(self) -> bool {
        matches!(
            self,
            Self::LibraryTop
                | Self::LibraryBottom
                | Self::LibraryFromTop(_)
                | Self::LibraryShuffled
                | Self::LibraryTopOrBottom
                | Self::LibraryBottomRandom
                | Self::LibraryTopYourOrder
                | Self::LibraryTopOrBottomYours
                | Self::LibraryBeneath(_)
        )
    }
}
