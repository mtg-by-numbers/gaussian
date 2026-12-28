//! Static ability condition codes and their single table ([`gate`]; CR 726.5,
//! 702.131b, 702.131d, 611.3a), shared by `gx-compile`, `gx-view` and
//! `gx-core`.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Static conditions").

/// Unconditional static ability.
pub const NONE: u8 = 0;
/// Some player is the monarch (CR 726.5).
pub const MONARCH: u8 = 1;
/// A permanent that watches what its controller controls and gives them a designation for the
/// rest of the game, the one `Program::static_cond_arg`.0 names: 0 the city's blessing, by ascend
/// (CR 702.131b), else the id, an enduring story by storied (CR 702.195a); checked by
/// `gx-core::control::ascend`.
pub const TEN_PERMANENTS: u8 = 2;
/// The static's controller holds the city's blessing (CR 702.131c, 702.131d).
pub const CITYS_BLESSING: u8 = 3;
/// The static's source is untapped (CR 611.3a, 110.5).
pub const SOURCE_UNTAPPED: u8 = 4;
/// Controller controls at least `n` phased-in permanents matching a type mask
/// and optional filter (`Program::static_cond_arg`, CR 611.3a, 613.1d).
pub const CONTROLS_AT_LEAST: u8 = 5;
/// Controller controls a phased-in commander it owns (CR 611.3a, 903.3):
/// commander marker set, never a token or copy.
pub const CONTROLS_COMMANDER: u8 = 6;
/// Controller has at least `n` life (CR 611.3a, 119.1).
pub const LIFE_AT_LEAST: u8 = 7;
/// Attack/block restrictions lifted while controller controls another creature
/// with power `n` or greater (CR 508.1c, 509.1b); checked by combat.
pub const UNLESS_OTHER_POWER: u8 = 8;
/// Controller has at least `n` more life than their starting life total
/// (`START_LIFE`, CR 611.3a, 119.1, 103.4).
pub const LIFE_OVER_START: u8 = 9;
/// `Program::static_cond_arg`.0 of a [`LIFE_OVER_START`] row that asks for at most half the
/// starting life total, rounded down, instead (CR 611.3a, 107.1a).
pub const AT_MOST_HALF: u16 = 1;
/// The static's source is an attacking creature (CR 611.3a, 506.4).
pub const SOURCE_ATTACKING: u8 = 10;
/// Controller is the active player (CR 102.1, 500.1, 611.3a).
pub const DURING_YOUR_TURN: u8 = 11;
/// Controller of the source's attached host is the monarch (CR 726.2, 611.3a);
/// false with no host.
pub const HOST_CONTROLLER_MONARCH: u8 = 12;
/// Controller of the source's attached host is not the monarch (CR 726.2,
/// 726.3, 611.3a); false with no host.
pub const HOST_CONTROLLER_NOT_MONARCH: u8 = 13;
/// Controller's graveyard has at least `n` cards matching a type mask (`0` =
/// any card; CR 611.3a, 404.1).
pub const YARD_AT_LEAST: u8 = 14;
/// Some card exiled with the source under link `n` is a creature card
/// (CR 607.2a, 611.3a).
pub const LINKED_CREATURE_CARD: u8 = 15;
/// Controller's this-turn tally `id` is at least `n` (CR 611.3a, 500.4).
pub const TURN_HISTORY: u8 = 16;
/// The source's attached host passes `Program::static_cond_filter` (CR 611.3a,
/// 303.4); false with no host.
pub const HOST_MATCHES: u8 = 17;
/// Controller has max speed (`speed >= 4`, CR 702.178a, 702.179e, 611.3a).
pub const MAX_SPEED: u8 = 18;
/// Start your engines! on a permanent (CR 702.179a); checked by SBAs.
pub const START_YOUR_ENGINES: u8 = 19;
/// Some living opponent has at least `n` seat counters of kind `id`
/// (CR 122.1f, 611.3a, 102.2, 800.4a).
pub const OPPONENT_SEAT_COUNTERS: u8 = 20;
/// The static's own source passes `Program::static_cond_filter` (CR 611.3a,
/// 122.1).
pub const SOURCE_MATCHES: u8 = 21;
/// Mask bit in `Program::static_cond_arg`.0 for [`SOURCE_MATCHES`] requiring
/// that the source's alternative cost was paid (`facts::ALT != 0`, CR 118.9,
/// 702.176a).
pub const SOURCE_ALT_PAID: u16 = 1;
/// Cards in controller's graveyard span at least `n` distinct card types
/// (CR 611.3a, 205.2a, 404.1, 709.4).
pub const YARD_TYPES_AT_LEAST: u8 = 22;
/// Controller has at least `n` cards in hand (CR 611.3a, 402.1).
pub const HAND_AT_LEAST: u8 = 23;
/// Controller's graveyard has at least `n` cards of a subtype (CR 611.3a,
/// 404.1, 205.3).
pub const YARD_SUBTYPE_AT_LEAST: u8 = 24;
/// Controller's devotion to the colours of a mask is at least `n` (CR 611.3a,
/// 700.5).
pub const DEVOTION_AT_LEAST: u8 = 25;
/// A tree of the other codes' conditions (`Program::static_cond_tree`, CR 611.3a). Its row
/// has no wake bit: `ce`'s build records those of the leaves ([`Compound::group_wake`]).
pub const COMPOUND: u8 = 26;
/// The static's controller has the seat designation `Program::static_cond_arg`.0 (CR 702.195b,
/// 611.3a): its id, a bit of the seat's `designations`.
pub const HAS_DESIGNATION: u8 = 27;
/// Top bit of the count byte of `Program::static_cond_arg`: negates the gate's
/// answer (CR 611.3a, 508.1c, 509.1b). Read through `ce::cond::arg` and
/// `ce::cond::negated`, never raw.
pub const NOT: u8 = 0x80;
/// First code at or above which `ce` checks board state (`ce::cond`).
pub const DYNAMIC: u8 = SOURCE_UNTAPPED;

/// One condition of a [`COMPOUND`] tree: a code the layer walk decides, with what the program
/// holds beside a static of that code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Leaf {
    /// The code.
    pub code: u8,
    /// `Program::static_cond_arg`, with the [`NOT`] flag.
    pub arg: (u16, u8),
    /// `Program::static_cond_filter`.
    pub filter: Option<crate::filter::Filter>,
}

/// The condition of a [`COMPOUND`] static: a tree over the numbers of `leaves`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Compound<'a> {
    /// The tree.
    pub tree: &'a crate::cond_tree::Tree,
    /// Its conditions, by number.
    pub leaves: &'a [Leaf],
}

impl Compound<'_> {
    /// The wake bits of the tree itself, beside those of its leaves: a condition asked of some
    /// player of a group moves when a player leaves the game (CR 800.4a).
    pub fn group_wake(&self) -> u16 {
        let groups =
            |n: &crate::cond_tree::Node| matches!(n, crate::cond_tree::Node::SomePlayer(_));
        if self.tree.nodes().iter().any(groups) {
            wake::OPPONENT_SEAT_COUNTERS
        } else {
            0
        }
    }
}

/// Whether the gate of `code` may carry [`NOT`].
#[inline]
pub const fn negatable(code: u8) -> bool {
    gate(code).negatable
}

/// Zones ([`zone_bit`]) whose cards `code` reads beside the battlefield and
/// exile (CR 611.3a; `chars::seed::unread`).
#[inline]
pub const fn zones(code: u8) -> u8 {
    gate(code).zones
}

/// Zone bits of a static's zone mask and of the signature's zone byte (02).
pub mod zone_bit {
    /// Library.
    pub const LIBRARY: u8 = 1;
    /// Hand.
    pub const HAND: u8 = 2;
    /// Battlefield.
    pub const BATTLEFIELD: u8 = 4;
    /// Graveyard.
    pub const GRAVEYARD: u8 = 8;
    /// Stack.
    pub const STACK: u8 = 16;
    /// Exile.
    pub const EXILE: u8 = 32;
    /// Command.
    pub const COMMAND: u8 = 64;
    /// Every zone (a CDA, CR 604.3).
    pub const ALL: u8 = 0x7f;
}

/// Wake bits of `ce::head::DYN_CODES` (CR 611.3a): each bit names the facet
/// class whose writes wake a refresh (`derive::dynamic::reads`).
pub mod wake {
    /// Own source's `TAPPED` facet.
    pub const SOURCE_UNTAPPED: u16 = 1 << 0;
    /// Battlefield zones, types/mana costs, phasing, and control.
    pub const CONTROLS_AT_LEAST: u16 = 1 << 1;
    /// Commander control, designation, zone, and phasing.
    pub const CONTROLS_COMMANDER: u16 = 1 << 2;
    /// The seat's life and designation: its `LIFE` and `DESIGNATION` facets (life, the life
    /// it started at, speed). Bits 4 and 13 are free.
    pub const SEAT_LIFE: u16 = 1 << 3;
    /// Own source's `COMBAT` facet.
    pub const SOURCE_ATTACKING: u16 = 1 << 5;
    /// Active seat, compared with `ce::head::ACTIVE_SHIFT`.
    pub const DURING_YOUR_TURN: u16 = 1 << 6;
    /// Unclassified dynamic code (`>= DYNAMIC`): forces rebuild at every pull.
    pub const OTHER: u16 = 1 << 7;
    /// Host link and monarch seat mask (`ce::head::MONARCH_SEATS_SHIFT`).
    pub const HOST_MONARCH: u16 = 1 << 8;
    /// Graveyard/hand zone, incarnation, printed types, and controller.
    pub const YARD_AT_LEAST: u16 = 1 << 9;
    /// Exile zone, incarnation, printed types, and `LINK` rows.
    pub const LINKED_CREATURE_CARD: u16 = 1 << 10;
    /// Seat this-turn tally facets (`TALLIES`).
    pub const TURN_HISTORY: u16 = 1 << 11;
    /// Host characteristics and attach link.
    pub const HOST_CHARS: u16 = 1 << 12;
    /// Seat counters and departure status (`SEAT_COUNTERS`, `SEAT_STATUS`).
    pub const OPPONENT_SEAT_COUNTERS: u16 = 1 << 14;
    /// Own source's `COUNTERS`, `TAPPED`, and `COMBAT` facets.
    pub const SOURCE_STATE: u16 = 1 << 15;
    /// Wake bits of `When::Build` codes: false sources have no entry.
    pub const BUILD_TIME: u16 = SOURCE_UNTAPPED | SOURCE_ATTACKING | OTHER;
}

/// When a static ability's condition is decided (CR 611.3a).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When {
    /// When the effect list is built (`ce::cond::dynamic_holds`).
    Build,
    /// In the layer walk (`chars::Walk::cond_holds_plain`).
    Walk,
    /// By another rule (combat, state-based actions): never a layer entry.
    Elsewhere,
}

/// Whose tapping a static ability's condition could read (`afford::tapped`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tap {
    /// The static's own source.
    Own,
    /// The static's own source when its filter tests tapped status.
    OwnFilter,
    /// Permanents passing the static's filter when it tests tapped status.
    Passing,
    /// No permanent.
    None,
    /// Any permanent (unknown dynamic code).
    All,
}

/// What every list asks of one static condition code (CR 611.3a).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Gate {
    /// Zones ([`zone_bit`]) whose cards the condition reads beside the
    /// battlefield and exile.
    pub zones: u8,
    /// Wake bit in `ce::head::DYN_CODES` ([`wake`]), or `0`.
    pub wake: u16,
    /// When the condition is decided.
    pub when: When,
    /// Whether `walk_reserve` packs the static's printed index in the high byte.
    pub arg: bool,
    /// Whether the condition may carry the [`NOT`] flag.
    pub negatable: bool,
    /// Whose tapping the condition could read in attack-cost affordability.
    pub tap: Tap,
    /// Whether attack-cost affordability treats the condition as read anew
    /// (differs from `wake != 0` on `DURING_YOUR_TURN` and `START_YOUR_ENGINES`).
    pub tap_dynamic: bool,
    /// Whether the condition can be asked of a permanent as it enters, "as it would exist on the
    /// battlefield" (CR 614.12; `gx-view` `chars::entered`). A static that decides what enters is
    /// compiled with no other.
    pub enters: bool,
}

const ARG: u8 = 1;
const NEG: u8 = 2;
const DYN: u8 = 4;
const ENT: u8 = 8;
const WALK: u8 = ARG | NEG | DYN | ENT;

const fn row(zones: u8, wake: u16, when: When, tap: Tap, flags: u8) -> Gate {
    Gate {
        zones,
        wake,
        when,
        arg: flags & ARG != 0,
        negatable: flags & NEG != 0,
        tap,
        tap_dynamic: flags & DYN != 0,
        enters: flags & ENT != 0,
    }
}

/// The row of static condition `code`, with `_` holding today's defaults for
/// unclassified dynamic codes (`>= DYNAMIC`).
#[inline]
pub const fn gate(code: u8) -> Gate {
    use Tap::*;
    use When::*;
    use wake as w;
    use zone_bit as z;
    match code {
        NONE => row(z::ALL, 0, Build, None, ENT),
        MONARCH => row(z::ALL, 0, Build, None, 0),
        TEN_PERMANENTS => row(z::ALL, 0, Elsewhere, None, 0),
        CITYS_BLESSING => row(z::ALL, 0, Walk, None, ARG | NEG | ENT),
        SOURCE_UNTAPPED => row(0, w::SOURCE_UNTAPPED, Build, Own, DYN),
        CONTROLS_AT_LEAST => row(0, w::CONTROLS_AT_LEAST, Walk, Passing, WALK),
        CONTROLS_COMMANDER => row(0, w::CONTROLS_COMMANDER, Walk, None, DYN | ENT),
        LIFE_AT_LEAST | HAS_DESIGNATION => row(0, w::SEAT_LIFE, Walk, None, WALK),
        UNLESS_OTHER_POWER => row(z::ALL, 0, Elsewhere, None, 0),
        LIFE_OVER_START => row(0, w::SEAT_LIFE, Walk, None, WALK),
        SOURCE_ATTACKING => row(0, w::SOURCE_ATTACKING, Build, None, DYN),
        DURING_YOUR_TURN => row(0, w::DURING_YOUR_TURN, Walk, None, ARG | NEG | ENT),
        HOST_CONTROLLER_MONARCH | HOST_CONTROLLER_NOT_MONARCH => {
            row(0, w::HOST_MONARCH, Walk, None, DYN)
        }
        YARD_AT_LEAST | YARD_TYPES_AT_LEAST | YARD_SUBTYPE_AT_LEAST => {
            row(z::GRAVEYARD, w::YARD_AT_LEAST, Walk, None, WALK)
        }
        LINKED_CREATURE_CARD => row(0, w::LINKED_CREATURE_CARD, Walk, None, ARG | DYN | ENT),
        TURN_HISTORY => row(z::ALL & !z::STACK, w::TURN_HISTORY, Walk, None, WALK),
        HOST_MATCHES => row(0, w::HOST_CHARS, Walk, Passing, ARG | DYN),
        MAX_SPEED => row(0, w::SEAT_LIFE, Walk, None, DYN | ENT),
        START_YOUR_ENGINES => row(z::ALL, 0, Elsewhere, None, DYN),
        OPPONENT_SEAT_COUNTERS => row(0, w::OPPONENT_SEAT_COUNTERS, Walk, None, ARG | DYN | ENT),
        SOURCE_MATCHES => row(0, w::SOURCE_STATE, Walk, OwnFilter, WALK),
        HAND_AT_LEAST => row(z::HAND, w::YARD_AT_LEAST, Walk, None, WALK),
        DEVOTION_AT_LEAST => row(0, w::CONTROLS_AT_LEAST, Walk, None, WALK),
        // The zones of a hand and a graveyard gate, which share a wake bit; the leaves' bits
        // give the others.
        COMPOUND => row(z::HAND | z::GRAVEYARD, 0, Walk, All, ARG | DYN),
        _ => row(z::ALL, w::OTHER, Build, All, DYN),
    }
}
