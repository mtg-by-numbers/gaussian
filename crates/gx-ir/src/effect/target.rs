//! `gx-ir::effect::target`: [`Target`], moved out of [`super`] (the file-length cap).

#[cfg(doc)]
use super::Body;
mod recipient;
use super::{Filter, PlayerSet, Players, Value, Zone};
pub use recipient::Recipient;

/// One target specification: its kind and the filter an object target
/// must pass (CR 115.1, 115.2).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Target {
    /// What it may be.
    pub kind: TargetKind,
    /// What an object target must also be.
    pub filter: Filter,
    /// Which players it may name, when it may name one.
    pub players: Players,
}

/// The plain target kinds a conditional target reuses (CR 115.1): the base
/// [`TargetKind`] of a later conditional-target variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetBase {
    /// A player.
    Player,
    /// An object in a zone.
    Object(Zone),
    /// A creature, planeswalker or battle on the battlefield, or a player
    /// (CR 115.4, "any target"). With the filter `Filter::Permanent`, any permanent or a player.
    Any,
    /// An object in either of two zones, as [`TargetKind::Either`] ("up to three target creatures or
    /// creature cards in graveyards").
    Either(Zone, Zone),
}

/// What one target may be (CR 115.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetKind {
    /// A player.
    Player,
    /// An object in a zone.
    Object(Zone),
    /// A creature, planeswalker or battle on the battlefield, or a player
    /// (CR 115.4, "any target").
    Any,
    /// Chosen only if the gift was promised (CR 702.174m).
    GiftOnly(TargetBase),
    // SEAM-LOW-1 (seam 12-04)
    /// Chosen only if the spell was kicked (CR 702.33g, 601.2c): "if this
    /// spell was kicked, also target ...".
    KickedOnly(TargetBase),
    // M1T-4 (D-LABEL append)
    /// One target of an "up to N target ..." word (CR 115.1, 601.2c): it may
    /// be left unchosen, which leaves the word's later targets unchosen too.
    /// The `u8` is its place in the word, 0 for the first: a later place is
    /// a new target of the same word, never the same object again.
    UpTo(TargetBase, u8),
    /// An object in either of two zones (CR 115.1, 601.2c, 707.10c): "target
    /// spell or permanent", one target whose legal set is the union of both
    /// zones rather than a mode announced first.
    Either(Zone, Zone),
    // #3942 (D-LABEL append)
    /// Chosen only when the spell's alternative cost was not paid (CR 118.9,
    /// 601.2c, 702.96a, 702.148a).
    UnpaidAltOnly(TargetBase),
    /// Chosen only when the spell's alternative cost was paid (CR 118.9,
    /// 601.2c, 702.148a).
    PaidAltOnly(TargetBase),
    // #6074 (owner decision 12-17, append)
    /// Chosen only if the spell was not kicked (CR 702.33d, 601.2c): a
    /// required target of the unkicked branch replaced when kicked.
    UnkickedOnly(TargetBase),
    /// An object in any of three zones (CR 115.1, 601.2c): "target spell, permanent or card in
    /// a graveyard", one target as [`TargetKind::Either`] is.
    Among([Zone; 3]),
}

/// How many objects or players one target word announces (CR 115.1, 601.2c).
/// [`Body::targets`] still holds one [`Target`] per target (M1S-11 moves it
/// onto this form); only [`TargetForm::Divided`] is read from [`Body::divided`].
///
/// Grown only by appending variants (additive IR).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TargetForm {
    /// One target (CR 115.1).
    One(Target),
    // M1S-11
    /// One target announced once for each player of `players` (CR 115.1c:
    /// "for each opponent, up to one target ... that player controls"):
    /// `min` to `max` per player, `0` min for "up to".
    PerPlayer {
        /// What each target may be.
        spec: Target,
        /// The players one target is announced for, in seat order.
        players: PlayerSet,
        /// The fewest targets per player.
        min: u8,
        /// The most targets per player.
        max: u8,
    },
    // M1T-4
    /// Zero to `max` targets, each passing `spec`, no object chosen twice for
    /// this one word "target" (CR 115.1, 601.2c).
    UpTo {
        /// What each target may be.
        spec: Target,
        /// The most targets.
        max: u8,
    },
    // M1T-5
    /// Up to `up_to` targets passing `spec` among which `total` is divided as
    /// the spell is put on the stack, at least one to each (CR 601.2d); an
    /// effect reads each target's share through `Value::Share`.
    Divided {
        /// What each target may be.
        spec: Target,
        /// The most targets.
        up_to: Value,
        /// The amount divided among them, locked at announcement (CR 601.2d).
        total: Value,
    },
    /// Up to `up_to` targets passing `spec` among which **up to** `total` is divided as the
    /// spell or ability is put on the stack (each target takes at least 1, sum at most `total`,
    /// CR 601.2d, 603.3d).
    DividedUpTo {
        /// What each target may be.
        spec: Target,
        /// The most targets.
        up_to: Value,
        /// The upper bound on the sum of shares, locked at announcement (CR 601.2d).
        total: Value,
    },
}
