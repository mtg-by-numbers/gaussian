//! Runtime condition codes for [`super::StaticRow::cond`]: 0 is unconditional, 1 is
//! monarch (CR 726.5), 2 is ten or more permanents (CR 702.131b), 4 the source
//! untapped (CR 110.5), 5 a count of one card type (CR 611.3a), 6 a commander
//! its controller owns (CR 903.3), 7 a life total (CR 119.1), 8 an "unless"
//! on its own attack and block restrictions (CR 508.1c, 509.1b), 9 life
//! over the seat's starting total (CR 611.3a, 119.1, 103.4), 10 the source
//! attacking (CR 611.3a, 506.4) and 11 the controller's own turn (CR 102.1,
//! 500.1). Code 3 is the
//! controller's city's blessing (CR 702.131d). Matches
//! `gx_view::ce::part::static_cond`; `gx-bench::real::statics` asserts the two
//! tables agree.

/// Unconditional static ability.
pub const NONE: u8 = 0;
/// Applies only while some player is the monarch (CR 726.5).
pub const MONARCH: u8 = 1;
/// Ascend on a permanent: controller has ten or more permanents (CR 702.131b).
pub const TEN_PERMANENTS: u8 = 2;
/// Applies only while its controller has the city's blessing (CR 702.131c,
/// 702.131d).
pub const CITYS_BLESSING: u8 = 3;
/// Applies only while the static's source is untapped (CR 110.5).
pub const SOURCE_UNTAPPED: u8 = 4;
/// Applies only while its controller controls at least `n` permanents of a
/// card type ([`super::StaticRow::arg`], CR 611.3a).
pub const CONTROLS_AT_LEAST: u8 = 5;
/// Applies only while its controller controls a commander it owns (CR 903.3).
pub const CONTROLS_COMMANDER: u8 = 6;
/// Applies only while its controller has at least `n` life
/// ([`super::StaticRow::arg`], CR 119.1).
pub const LIFE_AT_LEAST: u8 = 7;
/// "Can't attack or block unless you control another creature with power
/// `n` or greater" ([`super::StaticRow::arg`], CR 508.1c, 509.1b): combat checks
/// it at declaration, never a layer entry.
pub const UNLESS_OTHER_POWER: u8 = 8;
/// Applies only while its controller has at least `n` more life than their
/// starting life total ([`super::StaticRow::arg`] `(0, n)`, CR 611.3a, 119.1,
/// 103.4): the seat fact `START_LIFE` is the base.
pub const LIFE_OVER_START: u8 = 9;
/// Applies only while the static's source is attacking (CR 611.3a, 506.4).
pub const SOURCE_ATTACKING: u8 = 10;
/// Applies only while its controller is the active player (CR 102.1,
/// 500.1, 611.3a).
pub const DURING_YOUR_TURN: u8 = 11;
/// Applies only while the controller of the static's host (the object its
/// source is attached to) is the monarch (CR 726.2, 611.3a).
pub const HOST_CONTROLLER_MONARCH: u8 = 12;
/// Applies only while the controller of the static's host is not the
/// monarch, or nobody is (CR 726.2, 611.3a).
pub const HOST_CONTROLLER_NOT_MONARCH: u8 = 13;
/// Applies only while its controller has at least `n` cards of a card-type
/// mask (`0`: any card) in their own graveyard ([`super::StaticRow::arg`],
/// CR 611.3a, 404.1).
pub const YARD_AT_LEAST: u8 = 14;
/// Applies only while some card exiled with the source under link `n`
/// ([`super::StaticRow::arg`] `(0, n)`) is a creature card (CR 607.2a, 611.3a).
pub const LINKED_CREATURE_CARD: u8 = 15;
/// Applies only while its controller's this-turn tally ([`super::StaticRow::arg`]
/// `(id, n)`) is at least `n` (CR 611.3a, 500.4).
pub const TURN_HISTORY: u8 = 16;
/// Applies only while the object the static's source is attached to passes
/// the filter beside the row ([`super::StaticRow::cond_filter`], CR 611.3a,
/// 303.4, 301.5): decided in the layer walk, never with no host.
pub const HOST_MATCHES: u8 = 17;
/// Applies only while the static's controller has max speed (`speed >= 4`,
/// CR 702.178a, 702.179e, 611.3a).
pub const MAX_SPEED: u8 = 18;
/// Start your engines! on a permanent (CR 702.179a): 0-part static row checked
/// by `gx-view::sba_cand` and `gx-core::control::sba`, never a layer entry.
pub const START_YOUR_ENGINES: u8 = 19;
/// Applies only while some living opponent of the static's controller has at
/// least `n` seat counters of kind `id` ([`super::StaticRow::arg`] `(id, n)`,
/// CR 122.1f, 611.3a, 102.2, 800.4a).
pub const OPPONENT_SEAT_COUNTERS: u8 = 20;
/// Applies only while the static's own source passes the filter beside the
/// row ([`super::StaticRow::cond_filter`], CR 611.3a, 122.1): decided in the
/// layer walk against the source's walk entry, counters and status.
pub const SOURCE_MATCHES: u8 = 21;
/// Mask bit in [`super::StaticRow::arg`].0 for [`SOURCE_MATCHES`] requiring
/// that the source's alternative cost was paid (`facts::ALT != 0`, CR 118.9,
/// 702.176a).
pub const SOURCE_ALT_PAID: u16 = 1;
/// Applies only while the cards in its controller's own graveyard have at
/// least `n` different card types among them ([`super::StaticRow::arg`]
/// `(0, n)`, CR 611.3a, 205.2a, 404.1, 709.4).
pub const YARD_TYPES_AT_LEAST: u8 = 22;
/// Applies only while its controller has at least `n` cards in their hand
/// ([`super::StaticRow::arg`] `(0, n)`, CR 611.3a, 402.1).
pub const HAND_AT_LEAST: u8 = 23;
/// Applies only while its controller has at least `n` cards of a subtype in
/// their own graveyard ([`super::StaticRow::arg`] `(subtype id, n)`, CR 611.3a,
/// 404.1, 205.3).
pub const YARD_SUBTYPE_AT_LEAST: u8 = 24;
/// Applies only while its controller's devotion to the colours of a mask is at
/// least `n` ([`super::StaticRow::arg`] `(mask, n)`, CR 611.3a, 700.5).
pub const DEVOTION_AT_LEAST: u8 = 25;
/// The flag of a negated gate: the top bit of the count byte of
/// [`super::StaticRow::arg`] (CR 611.3a, 508.1c, 509.1b). The code stays the
/// inner gate's.
pub const NOT: u8 = 0x80;

/// Whether the gate of `code` may carry the flag [`NOT`]: the gates the layer
/// walk decides from a count, a total, a tally, the active turn or the
/// source's own state.
pub const fn negatable(code: u8) -> bool {
    matches!(
        code,
        CONTROLS_AT_LEAST
            | LIFE_AT_LEAST
            | LIFE_OVER_START
            | DURING_YOUR_TURN
            | YARD_AT_LEAST
            | YARD_TYPES_AT_LEAST
            | YARD_SUBTYPE_AT_LEAST
            | HAND_AT_LEAST
            | DEVOTION_AT_LEAST
            | TURN_HISTORY
            | SOURCE_MATCHES
            | CITYS_BLESSING
    )
}
