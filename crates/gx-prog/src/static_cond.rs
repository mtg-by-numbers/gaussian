//! Static ability condition codes and their single table ([`gate`]; CR 726.5,
//! 702.131b, 702.131d, 611.3a), shared by `gx-compile`, `gx-view` and
//! `gx-core`.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Static conditions").

use crate::cond_tree::Group;
use crate::filter::Filter;
use crate::op::spec::facet::{self as f, FacetSet};
use crate::touch::{OTHERS_LIFE, Touch};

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
/// (CR 607.2a, 611.3a); with `Program::static_cond_arg`.0 other than 0, that many card types are
/// among those cards instead (CR 205.2a).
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
/// The static's own source passes `Program::static_cond_filter` (CR 611.3a, 122.1), and was cast
/// for the alternative cost `Program::static_cond_arg`.0 (`casting::alt`, CR 118.9, 702.176a)
/// unless that is 0.
pub const SOURCE_MATCHES: u8 = 21;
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
/// The static's controller has completed at least `n` dungeons (CR 309.7, 611.3a).
pub const DUNGEONS_DONE: u8 = 28;
/// The static applies only during a named step of a turn (CR 500.1, 611.3a):
/// `Program::static_cond_arg`.0 is the step id in its low byte and who is
/// active in bits 8 and 9 (0 any player, 1 the controller, 2 an opponent).
pub const DURING_STEP: u8 = 29;
/// At least `n` cards are in exile, whoever owns them (CR 611.3a, 406.1); of those that pass
/// `Program::static_cond_filter`, if it has one.
pub const EXILE_AT_LEAST: u8 = 31;
/// Controller has at least `n` cards in their library (CR 611.3a, 401.3).
pub const LIBRARY_AT_LEAST: u8 = 32;
/// Controller has at least `n` unspent mana (CR 106.4, 611.3a).
pub const UNSPENT_AT_LEAST: u8 = 33;
/// The colours of the permanents (CR 105.1, 611.3a), as `Program::static_cond_arg`.0 asks: the colour of that
/// place, white to green, is the most common one among all permanents or tied for it; the host has such a
/// colour ([`OF_THE_HOST`]); or those that pass the filter all share one ([`SHARED_BY_ALL`]).
/// Any permanent that comes or leaves can begin it or end it.
pub const COLOURS_AMONG: u8 = 34;
/// The static's controller controls permanents that pass the filter and together hold at least `n`
/// different kinds of counters, each kind counted once (CR 122.1, 611.3a).
pub const COUNTER_KINDS_AMONG: u8 = 35;
/// The flag of a [`COLOURS_AMONG`] row that asks for the colours of the permanent the source is attached to.
pub const OF_THE_HOST: u16 = 1 << 14;
/// The flag of a [`COLOURS_AMONG`] row that asks for a colour that all permanents of its filter have.
pub const SHARED_BY_ALL: u16 = 1 << 15;
/// The flag of a [`LINKED_CREATURE_CARD`] row, beside the least number in `Program::static_cond_arg`.0, that
/// counts the linked cards and not the card types among them (CR 607.2a).
pub const CARDS_THEMSELVES: u16 = 1 << 15;
/// The flag of a [`CONTROLS_AT_LEAST`] row, in the place of a card type, that counts the counters on the
/// permanents that pass its filter and not the permanents (CR 122.1, 611.3a).
pub const COUNTERS_ON_THEM: u16 = 1 << 15;
/// The flag of a [`LIBRARY_AT_LEAST`] row that tests whether the top card of the controller's library
/// passes `Program::static_cond_filter` (CR 401.5, 611.3a).
pub const LIBRARY_TOP_MATCHES: u16 = 1 << 15;
/// The word the source's controller chose as it entered is the one of index `arg.1` (CR 607.2d, 607.2f, 614.12b).
pub const CHOSEN_WORD: u8 = 30;
/// The same flag with a second bit: the row counts the unlocked doors of the Rooms that pass its filter
/// (CR 709.5, 611.3a).
pub const DOORS_ON_THEM: u16 = COUNTERS_ON_THEM | 1;
/// `Program::static_cond_arg`.0 of a [`HAND_AT_LEAST`] row that asks for more cards in hand than each
/// opponent has instead (CR 402.3, 611.3a).
pub const MORE_THAN_EACH_OPPONENT: u16 = 1;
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
    pub filter: Option<Filter>,
}

/// The condition of a [`COMPOUND`] static: a tree over the numbers of `leaves`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Compound<'a> {
    /// The tree.
    pub tree: &'a crate::cond_tree::Tree,
    /// Its conditions, by number.
    pub leaves: &'a [Leaf],
}

/// Of whom a condition of a [`COMPOUND`] tree is asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Asked {
    /// The player who controls the static.
    Controller,
    /// Each opponent of that player.
    Opponents,
    /// Each player, and whoever a group inside a group names.
    Everyone,
}

impl Asked {
    /// Whether the player who pays is asked, and whether another one is. `theirs`: another player than the one
    /// who pays controls the static.
    pub const fn who(self, theirs: bool) -> (bool, bool) {
        match self {
            Self::Controller => (!theirs, theirs),
            Self::Opponents => (theirs, true),
            Self::Everyone => (true, true),
        }
    }
}

/// What a payment could change of a condition of code `code` with argument `arg` and filter `filter`
/// (CR 601.2g, 611.3a): what its row reads, of a count of this turn the one it names, and what its
/// filter tests. A condition that another rule asks is not asked while a cost is paid. `theirs`:
/// another player than the one who pays controls the static. No cost taps its source (CR 118.3), and
/// of that player's hand and graveyard it can change only what a permanent brings there (CR 400.3), and
/// their life is another's ([`OTHERS_LIFE`]).
pub fn touch(code: u8, arg: u16, filter: Option<&Filter>, theirs: bool) -> Touch {
    let g = gate(code);
    let r = g.reads;
    if matches!(g.when, When::Elsewhere) {
        return Touch::NONE;
    }
    if r.always {
        return Touch::ALL;
    }
    // What every player holds is asked, so whose static it is makes no difference (CR 402.3).
    let theirs = theirs && !(code == HAND_AT_LEAST && arg == MORE_THAN_EACH_OPPONENT);
    let mut t = Touch::of(r.slot | r.seat & !TALLIES);
    if r.slot | r.own != 0 {
        t = t.and(Touch::at(r.zones));
    }
    if r.seat & TALLIES != 0 {
        t = t.and(crate::spell::tally::touch(arg));
    }
    // Which facet of its source a condition reads is what its filter tests, if it has one.
    t = t.and(filter.map_or(Touch::of(r.own), |of| of.touch(r.zones)));
    if theirs && r.own != 0 {
        t = t.but(f::TAPPED);
    }
    if theirs && t.facets & f::LIFE != 0 {
        t = t.but(f::LIFE).and(Touch::of(OTHERS_LIFE));
    }
    let own = zone_bit::HAND | zone_bit::GRAVEYARD;
    if theirs && t.zones & own != 0 {
        t.zones = t.zones & !own | zone_bit::BATTLEFIELD;
    }
    t
}

/// Whether a condition of code `code` with filter `filter` looks at the source of the static ability and
/// at no other object.
pub fn of_itself(code: u8, filter: Option<&Filter>) -> bool {
    let r = gate(code).reads;
    r.own != 0 && r.slot | r.seat == 0 && filter.is_none_or(Filter::of_itself)
}

impl<'a> Compound<'a> {
    /// Its conditions, each with the group of players it is asked of.
    pub fn asked(self) -> impl Iterator<Item = (&'a Leaf, Asked)> {
        let leaves = self.leaves;
        self.tree.asked().filter_map(move |(k, group)| {
            let of = match group {
                None => Asked::Controller,
                Some(Group::Opponents) => Asked::Opponents,
                Some(Group::Everyone) => Asked::Everyone,
            };
            Some((leaves.get(usize::from(k))?, of))
        })
    }
}

impl Compound<'_> {
    /// Whether some part of it is asked of some player of a group.
    fn asks_players(&self) -> bool {
        let groups =
            |n: &crate::cond_tree::Node| matches!(n, crate::cond_tree::Node::SomePlayer(_));
        self.tree.nodes().iter().any(groups)
    }

    /// The wake bits of the tree itself, beside those of its leaves: a condition asked of some
    /// player of a group moves when a player leaves the game (CR 800.4a).
    pub fn group_wake(&self) -> u16 {
        if self.asks_players() {
            wake::OPPONENT_SEAT_COUNTERS
        } else {
            0
        }
    }

    /// [`zones`] of all its conditions.
    pub fn zones(&self) -> u8 {
        self.leaves.iter().fold(0, |z, l| z | zones(l.code))
    }

    /// [`touch`] of all its conditions, each for the players it is asked of. No player leaves the game while a
    /// cost is paid (CR 704.3).
    pub fn touch(&self, theirs: bool) -> Touch {
        self.asked().fold(Touch::NONE, |t, (l, of)| {
            let one = |theirs| touch(l.code, l.arg.0, l.filter.as_ref(), theirs);
            let (payer, others) = of.who(theirs);
            let own = if payer { one(false) } else { Touch::NONE };
            t.and(own).and(if others { one(true) } else { Touch::NONE })
        })
    }

    /// [`of_itself`] for all its conditions but those that no payment changes, as whose turn it is.
    pub fn of_itself(&self) -> bool {
        self.asked().all(|(l, of)| {
            let f = l.filter.as_ref();
            let kept = |theirs| touch(l.code, l.arg.0, f, theirs) == Touch::NONE;
            of == Asked::Controller && of_itself(l.code, f) || kept(false) && kept(true)
        })
    }
}

/// Whether the gate of `code` may carry [`NOT`].
#[inline]
pub const fn negatable(code: u8) -> bool {
    gate(code).negatable
}

/// Zones ([`zone_bit`]) whose cards `code` reads (CR 611.3a; `chars::seed::unread`).
#[inline]
pub const fn zones(code: u8) -> u8 {
    gate(code).reads.zones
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
    /// it started at, speed). Bit 13 is free.
    pub const SEAT_LIFE: u16 = 1 << 3;
    /// The seat's unspent mana: its `POOL` facet (CR 106.4).
    pub const SEAT_POOL: u16 = 1 << 4;
    /// Own source's `COMBAT` facet.
    pub const SOURCE_ATTACKING: u16 = 1 << 5;
    /// Active seat, compared with `ce::head::ACTIVE_SHIFT`.
    pub const DURING_YOUR_TURN: u16 = 1 << 6;
    /// Active seat and step, compared with `ce::head::ACTIVE_SHIFT`.
    pub const DURING_STEP: u16 = 1 << 13;
    /// Unclassified dynamic code (`>= DYNAMIC`): forces rebuild at every pull.
    pub const OTHER: u16 = 1 << 7;
    /// Host link and monarch seat mask (`ce::head::MONARCH_SEATS_SHIFT`).
    pub const HOST_MONARCH: u16 = 1 << 8;
    /// Graveyard/hand/exile/library zone, incarnation, printed types, and controller.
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

    /// What the codes that set one of `bits` read, together: the rows of [`super::gate`] say it.
    pub const fn reads(bits: u16) -> super::Reads {
        const OF: [super::Reads; 16] = {
            let mut of = [super::Reads::NONE; 16];
            let mut code = u8::MAX;
            while code > 0 {
                let g = super::gate(code);
                let bit = g.wake.trailing_zeros() as usize;
                if let Some((_, [to, ..])) = of.split_at_mut_checked(bit) {
                    *to = to.and(g.reads);
                }
                code -= 1;
            }
            of
        };
        let (mut r, mut left, mut rest) = (super::Reads::NONE, bits, OF.as_slice());
        while let [of, tail @ ..] = rest
            && left != 0
        {
            if left & 1 != 0 {
                r = r.and(*of);
            }
            (rest, left) = (tail, left >> 1);
        }
        r
    }
}

/// The seat facets the tally ids of a seat's `history` row belong to
/// (`gx_state::event::tally::facet_of`).
pub const TALLIES: FacetSet = f::TALLY | f::LIFE_TALLY | f::DRAW_TALLY | f::CAST_TALLY | f::HISTORY;

/// The store facets a condition reads (CR 611.3a).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reads {
    /// Zones ([`zone_bit`]) whose cards it reads.
    pub zones: u8,
    /// Slot facets, of any slot in those zones.
    pub slot: FacetSet,
    /// Slot facets of the condition's own source only.
    pub own: FacetSet,
    /// Seat facets.
    pub seat: FacetSet,
    /// The active player.
    pub active: bool,
    /// The rows that link a card to the source that exiled it, or mark the counters put on an
    /// object this turn.
    pub link: bool,
    /// Nothing is known of what it reads: a code with no row.
    pub always: bool,
}

impl Reads {
    /// Nothing.
    pub const NONE: Self = Self {
        zones: 0,
        slot: 0,
        own: 0,
        seat: 0,
        active: false,
        link: false,
        always: false,
    };

    const fn slot(slot: FacetSet) -> Self {
        Self { slot, ..Self::NONE }
    }

    const fn own(own: FacetSet) -> Self {
        Self { own, ..Self::NONE }.at(zone_bit::BATTLEFIELD)
    }

    const fn seat(seat: FacetSet) -> Self {
        Self { seat, ..Self::NONE }
    }

    /// Of cards in `zones`.
    const fn at(self, zones: u8) -> Self {
        Self { zones, ..self }
    }

    /// Both.
    const fn and(self, o: Self) -> Self {
        Self {
            zones: self.zones | o.zones,
            slot: self.slot | o.slot,
            own: self.own | o.own,
            seat: self.seat | o.seat,
            active: self.active || o.active,
            link: self.link || o.link,
            always: self.always || o.always,
        }
    }
}

/// Permanents, for what they are now.
const PERMANENTS: Reads = Reads::slot(f::ZONE | f::CONTROLLER | f::PHASING | f::CHARS_BASE | f::CE)
    .at(zone_bit::BATTLEFIELD);
/// The permanent that a permanent is attached to.
const HOST: Reads = Reads::slot(f::ATTACH | f::ZONE | f::CONTROLLER).at(zone_bit::BATTLEFIELD);
/// The commanders on the battlefield.
const COMMANDERS: Reads =
    Reads::slot(f::CONTROLLER | f::DESIGNATION | f::ZONE | f::PHASING).at(zone_bit::BATTLEFIELD);
/// The cards of a player in a zone, for what is printed on them.
const CARDS: Reads = Reads::slot(f::ZONE | f::INCARNATION | f::CHARS_BASE | f::CONTROLLER);
/// The cards that the source exiled (CR 607.2a).
const LINKED: Reads = Reads {
    link: true,
    ..Reads::slot(f::ZONE | f::INCARNATION | f::CHARS_BASE).at(zone_bit::EXILE)
};
/// The mark of what the source's controller chose as it entered, which is that object's alone (CR 607.2d, 400.7).
const CHOICE: Reads = Reads {
    link: true,
    ..Reads::slot(f::ZONE | f::INCARNATION).at(zone_bit::BATTLEFIELD)
};
/// What happened this turn.
const TURN: Reads = Reads {
    link: true,
    ..Reads::seat(TALLIES).at(zone_bit::ALL & !zone_bit::STACK)
};
/// A designation of a player, or their speed.
const MARK: Reads = Reads::seat(f::DESIGNATION);
/// A life total.
const LIFE: Reads = Reads::seat(f::LIFE);
/// Unspent mana.
const POOL: Reads = Reads::seat(f::POOL);
/// What the source is itself.
const TAPPED: Reads = Reads::own(f::TAPPED);
const FIGHTS: Reads = Reads::own(f::COMBAT);
const STATE: Reads = Reads::own(f::COUNTERS | f::TAPPED | f::COMBAT);
/// Whose turn it is.
const ACTIVE: Reads = Reads {
    active: true,
    ..Reads::NONE
};
/// Nothing is known of it.
const UNKNOWN: Reads = Reads {
    always: true,
    ..Reads::NONE.at(zone_bit::ALL)
};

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
    /// The store facets the condition reads, and the zones whose cards it reads.
    pub reads: Reads,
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
    /// The facets that a payment can write to end the condition and never to start it: a tap where
    /// the source has to be untapped, a permanent that leaves where so many have to be there.
    pub ends: FacetSet,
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

const fn row(reads: Reads, wake: u16, when: When, tap: Tap, flags: u8) -> Gate {
    Gate {
        reads,
        wake,
        when,
        arg: flags & ARG != 0,
        negatable: flags & NEG != 0,
        tap,
        tap_dynamic: flags & DYN != 0,
        enters: flags & ENT != 0,
        ends: 0,
    }
}

impl Gate {
    /// [`Self::ends`] by `ends`.
    const fn ending(self, ends: FacetSet) -> Self {
        Self { ends, ..self }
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
        NONE => row(Reads::NONE.at(z::ALL), 0, Build, None, ENT),
        MONARCH => row(MARK.at(z::ALL), 0, Build, None, 0),
        TEN_PERMANENTS => row(PERMANENTS.at(z::ALL), 0, Elsewhere, None, 0),
        CITYS_BLESSING => row(MARK, 0, Walk, None, ARG | NEG | ENT),
        SOURCE_UNTAPPED => {
            row(TAPPED, w::SOURCE_UNTAPPED, Build, Own, DYN).ending(f::TAPPED | f::ZONE)
        }
        CONTROLS_AT_LEAST | COUNTER_KINDS_AMONG => {
            row(PERMANENTS, w::CONTROLS_AT_LEAST, Walk, Passing, WALK).ending(f::ZONE)
        }
        CONTROLS_COMMANDER => row(COMMANDERS, w::CONTROLS_COMMANDER, Walk, None, DYN | ENT),
        LIFE_AT_LEAST | LIFE_OVER_START => row(LIFE, w::SEAT_LIFE, Walk, None, WALK),
        UNSPENT_AT_LEAST => row(POOL, w::SEAT_POOL, Walk, None, WALK),
        HAS_DESIGNATION | DUNGEONS_DONE => row(MARK, w::SEAT_LIFE, Walk, None, WALK),
        MAX_SPEED => row(MARK, w::SEAT_LIFE, Walk, None, DYN | ENT),
        UNLESS_OTHER_POWER => row(PERMANENTS.at(z::ALL), 0, Elsewhere, None, 0),
        SOURCE_ATTACKING => row(FIGHTS, w::SOURCE_ATTACKING, Build, None, DYN),
        DURING_YOUR_TURN => row(ACTIVE, w::DURING_YOUR_TURN, Walk, None, ARG | NEG | ENT),
        DURING_STEP => row(ACTIVE, w::DURING_STEP, Walk, None, ARG | NEG | ENT),
        HOST_CONTROLLER_MONARCH | HOST_CONTROLLER_NOT_MONARCH => {
            row(HOST.and(MARK), w::HOST_MONARCH, Walk, None, DYN)
        }
        YARD_AT_LEAST | YARD_TYPES_AT_LEAST | YARD_SUBTYPE_AT_LEAST => {
            row(CARDS.at(z::GRAVEYARD), w::YARD_AT_LEAST, Walk, None, WALK)
        }
        HAND_AT_LEAST => row(CARDS.at(z::HAND), w::YARD_AT_LEAST, Walk, None, WALK),
        EXILE_AT_LEAST => row(CARDS.at(z::EXILE), w::YARD_AT_LEAST, Walk, None, WALK),
        LIBRARY_AT_LEAST => row(CARDS.at(z::LIBRARY), w::YARD_AT_LEAST, Walk, None, WALK),
        LINKED_CREATURE_CARD => row(LINKED, w::LINKED_CREATURE_CARD, Walk, None, ARG | DYN | ENT),
        CHOSEN_WORD => row(CHOICE, w::LINKED_CREATURE_CARD, Walk, None, ARG | DYN),
        TURN_HISTORY => row(TURN, w::TURN_HISTORY, Walk, None, WALK),
        HOST_MATCHES => row(
            HOST.and(PERMANENTS),
            w::HOST_CHARS,
            Walk,
            Passing,
            ARG | DYN,
        ),
        START_YOUR_ENGINES => row(MARK.at(z::ALL), 0, Elsewhere, None, DYN),
        OPPONENT_SEAT_COUNTERS => {
            let reads = Reads::seat(f::SEAT_COUNTERS | f::SEAT_STATUS);
            row(
                reads,
                w::OPPONENT_SEAT_COUNTERS,
                Walk,
                None,
                ARG | DYN | ENT,
            )
        }
        SOURCE_MATCHES => row(STATE, w::SOURCE_STATE, Walk, OwnFilter, WALK),
        DEVOTION_AT_LEAST => row(PERMANENTS, w::CONTROLS_AT_LEAST, Walk, None, WALK),
        // What leaves can begin it as well as end it: no `ending`.
        COLOURS_AMONG => row(HOST.and(PERMANENTS), w::HOST_CHARS, Walk, None, WALK),
        // The zones of a hand and a graveyard gate, which share a wake bit; the leaves' bits
        // give the others, and the leaves say what it reads ([`Compound::touch`]).
        COMPOUND => row(
            Reads::NONE.at(z::HAND | z::GRAVEYARD),
            0,
            Walk,
            All,
            ARG | DYN | ENT,
        ),
        _ => row(UNKNOWN, w::OTHER, Build, All, DYN),
    }
}
