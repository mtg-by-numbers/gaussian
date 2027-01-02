//! `gx-prog::spell::tally`: the this-turn tallies a trigger condition can name
//! (CR 603.2).
//!
//! The ids are those of the seat's `history` row, which `gx_state::event::tally`
//! owns and `GET_TALLY` reads. They are restated here because `gx-compile` has
//! no `gx-state` edge; renumbering the row in `gx-state` must renumber these
//! too (the scenarios under `scenarios/603/` fail otherwise).

use crate::op::spec::facet as f;
use crate::static_cond::zone_bit as z;
use crate::touch::Touch;

/// Life gained this turn (CR 119.9): its points, so "the first time" compares
/// the tally with the gain's own amount.
pub const LIFE_GAINED: u16 = 0;
/// Cards drawn this turn (CR 121.2), one tally per card.
pub const DRAWS: u16 = 2;
/// Spells cast this turn (CR 601.2), one tally per cast spell.
pub const CASTS: u16 = 3;
/// Damage dealt to the seat as a player this turn, the amount summed
/// (CR 120.3a); every source, combat or not.
pub const DAMAGE_TAKEN: u16 = 6;
/// Life lost this turn (CR 119.3), the points summed.
pub const LIFE_LOST: u16 = 1;
/// Creatures the seat owned that died this turn (CR 700.4), a token included
/// (CR 111.7).
pub const CREATURES_DIED: u16 = 5;
/// Nonland permanents that entered the battlefield under the seat's control
/// this turn, one each (CR 110.1, 205.2a).
pub const NONLAND_ENTERED: u16 = 7;
/// Permanents the seat controlled that left the battlefield this turn, one
/// each (CR 400.7), whatever zone they went to: the first open id of the row
/// (`gx_state::event::tally::FIRST`), which gx-core's `act` writes beside the
/// move.
pub const LEFT_BATTLEFIELD: u16 = 8;
/// Creatures the seat controlled that left the battlefield this turn, one
/// each (CR 400.7): the row's second open id, written beside
/// [`LEFT_BATTLEFIELD`].
pub const CREATURE_LEFT_BATTLEFIELD: u16 = 9;
/// Creatures that died under the seat's control this turn (CR 700.4), a token
/// included: the row's third open id, written beside [`CREATURES_DIED`], which
/// counts by owner.
pub const CREATURE_DIED_CONTROLLED: u16 = 10;
/// Creatures that entered the battlefield under the seat's control this turn,
/// one each (CR 110.1), a token included: the row's fourth open id, written
/// beside [`NONLAND_ENTERED`].
pub const CREATURE_ENTERED: u16 = 11;
/// Combat damage dealt to a player this turn by an Assassin or a commander the
/// seat controlled (CR 702.173a, 510.2): the row's fifth open id, written
/// beside combat `DamageDealt` rows in `gx-core::act::tally`.
pub const FREERUNNING_DAMAGE: u16 = 12;
/// Whether the seat's CR 702.179d inherent speed-up trigger has already
/// triggered this turn (1 once triggered, 0 before): the row's sixth open id,
/// written by `gx-core::trigger::inherent` and cleared at `TurnBegin`.
pub const SPEED_TRIGGERED: u16 = 13;
/// Noncreature spells the seat cast this turn (CR 601.2i, 205.2a): the row's
/// seventh open id, written beside `CastCommitted` in `gx-core::act::tally`.
pub const NONCREATURE_SPELLS_CAST: u16 = 14;
/// Instant and sorcery spells the seat cast this turn (CR 601.2i, 205.2a): the
/// row's eighth open id, written beside `CastCommitted` in
/// `gx-core::act::tally`.
pub const INSTANT_SORCERY_SPELLS_CAST: u16 = 15;
/// Permanents the seat sacrificed this turn (CR 701.21a): the row's ninth open
/// id, written beside sacrifice `ZoneMove` rows in `gx-core::act::tally`.
pub const SACRIFICES: u16 = 16;
/// Crimes the seat committed this turn (CR 700.13): the row's tenth open id,
/// written by `gx-core::trigger::crime` with the `Act` row it observes.
pub const CRIMES: u16 = 17;
/// Permanent cards the seat owned that were put into its graveyard this turn
/// (CR 700.11), from any zone: the row's eleventh open id, written beside
/// `ZoneMove` rows in `gx-core::act::tally`.
pub const DESCENDED: u16 = 18;
/// Tokens the seat created this turn (CR 111.2), whoever they enter under:
/// the row's twelfth open id, written beside `Cause::Create` `ZoneMove` rows in
/// `gx-core::act::tally`.
pub const TOKENS_CREATED: u16 = 19;
/// The opponents the seat attacked this turn (CR 508.6, 500.4), a mask: bit
/// `s` is set once a creature the seat controls is declared as an attacker of
/// seat `s` (the row's thirteenth open id, written beside `DeclareAttacker`
/// rows in `gx-core::act::tally`). A planeswalker or a battle attacked sets
/// none (CR 508.1b); a creature put onto the battlefield attacking did not
/// attack (CR 508.4). The number is not a count: a read carries
/// [`BIT_COUNT`], which `GET_TALLY` answers with the bits set.
pub const OPPONENTS_ATTACKED: u16 = 20;
/// Spells the seat cast this turn from a graveyard (CR 601.2a, 601.2i): the
/// row's id 21, written beside `CastCommitted` in `gx-core::act::tally`.
pub const CAST_FROM_YARD: u16 = 21;
/// Abilities of cards in a graveyard the seat activated this turn (CR 602.2):
/// the row's id 22, written as the ability goes on the stack
/// (`gx-core::control::activate`). A mana ability is no stack object and is
/// not counted.
pub const ACTIVATED_FROM_YARD: u16 = 22;
/// Lands the seat played this turn (CR 305.1, 500.4): the row's id 23. Not a
/// `history` row: a read answers the seat record's `lands_played`, which a land
/// play (not a land an effect puts onto the battlefield) counts and a turn's
/// start clears.
pub const LANDS_PLAYED: u16 = 23;
/// Mana the seat spent to cast spells this turn (CR 700.14, 601.2h): the row's
/// id 24, written as a spell's cost is paid (`gx-core::mana::expend`) for a
/// program that reads it. Mana spent on an ability is not counted.
pub const CAST_MANA: u16 = 24;
/// Dilemmas the seat faced this turn (CR 700.17): the spells and abilities it
/// chose one or more modes for, the row's id 25 (`gx-core::trigger::dilemma`),
/// for a program that reads it or hears a dilemma.
pub const DILEMMAS: u16 = 25;
/// Abilities of permanents the seat activated this turn (CR 700.10): the row's
/// id 26. Its read bit is also what makes `gx-core::control::activate` set
/// each source's per-object activated-this-turn bit.
pub const ACTIVATIONS: u16 = 26;
/// Cards that left the seat's graveyard this turn (CR 404.1, 603.10a, 500.4):
/// the row's id 27, written beside graveyard-leaving `ZoneMove` and
/// `CastCommitted` rows in `gx-core::act::tally` for a program that reads it.
/// Tokens and copies ceasing to exist (CR 108.2b, 111.7) and undone casts
/// (CR 601.2, 734.1) are not counted.
pub const LEFT_GRAVEYARD: u16 = 27;
/// Every this-turn tally id above, with its name: the registry the id
/// test reads (no id twice, every constant listed, every id under
/// [`WATCH_FROM`]); and what moves it ([`touch`]). A new tally is a line here.
pub const ALL: &[(u16, &str, Touch)] = &[
    (LIFE_GAINED, "LIFE_GAINED", LIFE),
    (DRAWS, "DRAWS", Touch::at(z::LIBRARY)),
    (CASTS, "CASTS", BEFORE),
    (DAMAGE_TAKEN, "DAMAGE_TAKEN", LIFE),
    (LIFE_LOST, "LIFE_LOST", LIFE),
    (CREATURES_DIED, "CREATURES_DIED", FIELD),
    (NONLAND_ENTERED, "NONLAND_ENTERED", FIELD),
    (LEFT_BATTLEFIELD, "LEFT_BATTLEFIELD", FIELD),
    (
        CREATURE_LEFT_BATTLEFIELD,
        "CREATURE_LEFT_BATTLEFIELD",
        FIELD,
    ),
    (CREATURE_DIED_CONTROLLED, "CREATURE_DIED_CONTROLLED", FIELD),
    (CREATURE_ENTERED, "CREATURE_ENTERED", FIELD),
    (FREERUNNING_DAMAGE, "FREERUNNING_DAMAGE", LIFE),
    (SPEED_TRIGGERED, "SPEED_TRIGGERED", LIFE),
    (NONCREATURE_SPELLS_CAST, "NONCREATURE_SPELLS_CAST", BEFORE),
    (
        INSTANT_SORCERY_SPELLS_CAST,
        "INSTANT_SORCERY_SPELLS_CAST",
        BEFORE,
    ),
    (SACRIFICES, "SACRIFICES", FIELD),
    (CRIMES, "CRIMES", BEFORE),
    (DESCENDED, "DESCENDED", Touch::at(z::GRAVEYARD)),
    (TOKENS_CREATED, "TOKENS_CREATED", FIELD),
    (OPPONENTS_ATTACKED, "OPPONENTS_ATTACKED", BEFORE),
    (CAST_FROM_YARD, "CAST_FROM_YARD", BEFORE),
    (ACTIVATED_FROM_YARD, "ACTIVATED_FROM_YARD", BEFORE),
    (LANDS_PLAYED, "LANDS_PLAYED", FIELD),
    (CAST_MANA, "CAST_MANA", Touch::of(f::POOL)),
    (DILEMMAS, "DILEMMAS", BEFORE),
    (ACTIVATIONS, "ACTIVATIONS", Touch::of(f::ACT_LOG)),
    (LEFT_GRAVEYARD, "LEFT_GRAVEYARD", Touch::at(z::GRAVEYARD)),
];

/// Life a player pays, loses or gains, and damage to them (CR 119.2).
const LIFE: Touch = Touch::of(f::LIFE);
/// A permanent that comes or leaves.
const FIELD: Touch = Touch::at(z::BATTLEFIELD);
/// Nothing a payment does: a spell is cast, a mode or a target chosen, an ability put on the stack and an
/// attack declared before a cost is paid or after it (CR 601.2i, 602.2b, 603.3, 508.1).
const BEFORE: Touch = Touch::of(f::TALLY);

/// What moves the count `id`, its flags left aside. What a watch counts only its program knows; what is
/// kept of an earlier turn is written as a turn begins (CR 500.1).
pub fn touch(id: u16) -> Touch {
    let id = id & 0xFF;
    if id >= KEPT_FROM {
        return BEFORE;
    }
    let row = ALL.iter().find(|r| r.0 == id);
    row.map_or(Touch::ALL, |r| r.2)
}

/// The tallies `act` writes only for a program that reads them
/// (`Program::tally_reads`), a mask by id: [`DESCENDED`], [`TOKENS_CREATED`],
/// [`OPPONENTS_ATTACKED`], [`CAST_FROM_YARD`], [`ACTIVATED_FROM_YARD`],
/// [`CAST_MANA`], [`DILEMMAS`], [`ACTIVATIONS`], [`LEFT_GRAVEYARD`].
pub const GATED: u64 = 1 << DESCENDED
    | 1 << TOKENS_CREATED
    | 1 << OPPONENTS_ATTACKED
    | 1 << CAST_FROM_YARD
    | 1 << ACTIVATED_FROM_YARD
    | 1 << CAST_MANA
    | 1 << DILEMMAS
    | 1 << ACTIVATIONS
    | 1 << LEFT_GRAVEYARD;

/// The ids whose stored number is a mask of seats, not a count: a read must
/// carry [`BIT_COUNT`] (a read without it is a compile error).
pub const MASKS: u64 = 1 << OPPONENTS_ATTACKED;

/// The tallies of the player: what they did, and the life they gained or lost and the damage they were
/// dealt, a mask by id. The others count what happened to their objects.
const OF_THE_PLAYER: u64 = 1 << LIFE_GAINED
    | 1 << LIFE_LOST
    | 1 << DAMAGE_TAKEN
    | 1 << DRAWS
    | 1 << CASTS
    | 1 << NONCREATURE_SPELLS_CAST
    | 1 << INSTANT_SORCERY_SPELLS_CAST
    | 1 << SACRIFICES
    | 1 << CRIMES
    | 1 << TOKENS_CREATED
    | 1 << OPPONENTS_ATTACKED
    | 1 << CAST_FROM_YARD
    | 1 << ACTIVATED_FROM_YARD
    | 1 << LANDS_PLAYED
    | 1 << CAST_MANA
    | 1 << DILEMMAS
    | 1 << ACTIVATIONS;

/// Whether tally `id` (no watch, flags ignored) is still found after its player left the game, as this
/// turn's history of the player is (CR 800.4i).
pub const fn found_after_leaving(id: u16) -> bool {
    OF_THE_PLAYER & (1 << ((id & 0xFF) as u32 % 64)) != 0
}

/// Whether the count `id` of a player who left the game is still found, where "an opponent" is asked (CR
/// 800.4i): of a program's watches `of` and rows kept of earlier turns `kept`, or a fixed tally.
pub fn found_of_one_who_left(id: u16, of: &[Watch], kept: &[Kept]) -> bool {
    let id = id & 0xFF;
    // What is kept of an earlier turn is found as the tally it was kept from is; a turn-start
    // snapshot of a player (CR 500.1, 800.4i) stays readable after they leave the game.
    let row = (id.checked_sub(KEPT_FROM)).and_then(|k| kept.get(usize::from(k)));
    if row.is_some_and(|r| r.span == span::TURN_BEGAN) {
        return true;
    }
    let id = row.map_or(id, |row| row.of);
    match id.checked_sub(WATCH_FROM) {
        None => found_after_leaving(id),
        Some(k) => (of.get(usize::from(k))).is_some_and(|w| edge::of_the_player(w.edge)),
    }
}

/// Whether a read of tally `id` is one the id allows: a mask of seats
/// ([`MASKS`]) is read only with [`BIT_COUNT`], and no other id carries it.
pub fn readable(id: u16) -> bool {
    let mask = MASKS & (1u64 << (id & 0xFF).min(63)) != 0;
    mask == (id & BIT_COUNT != 0)
}

/// The guard against a silent zero: an engine read of tally `id` (flags
/// ignored) whose id is gated asserts the program's `reads` mask holds it, so
/// a reader the mask missed fails in every debug test.
#[inline]
pub fn assert_read(reads: u64, id: u16) {
    debug_assert!(
        GATED & (1 << (id & 0xFF).min(63)) == 0 || reads & (1 << (id & 0xFF)) != 0,
        "tally {id} is read but not in Program::tally_reads"
    );
    debug_assert!(
        MASKS & (1 << (id & 0xFF).min(63)) == 0 || id & BIT_COUNT != 0,
        "tally {id} is a mask of seats and is read without BIT_COUNT"
    );
}

/// The first id of the watched filters (#4400): watch `k` of the program counts
/// in id `WATCH_FROM + k`. Ids from
/// `gx_state::event::tally::HISTORY_FROM` (60) are other history, which the
/// `Tally` fold rejects and a turn's start does not clear (gx-core asserts
/// `WATCH_FROM + MAX_WATCHES <= HISTORY_FROM`).
pub const WATCH_FROM: u16 = 28;
/// Most watched filters one program holds (ids 28 to 58); more is a build error, never a wrap. The
/// index plus one must fit the 5-bit fields of [`super::impulse_bits`], so 31 is the most there is.
pub const MAX_WATCHES: usize = 31;
/// A flag on the id of a watch in a routine or row the compiler built: the
/// low byte is `WATCH_FROM` plus the watch's index in that routine's own list
/// (`Row::watches`); the program's link rewrites it to the program's id and
/// drops the flag.
pub const WATCH_LOCAL: u16 = 0x0800;

/// The routine-local id of its watch `k` (`k < MAX_WATCHES`).
pub const fn watch_local(k: usize) -> u16 {
    WATCH_LOCAL | (WATCH_FROM + k as u16)
}

/// The crossing a [`Watch`] counts.
pub mod edge {
    /// Whether an event of the edge is of the player it counts for: an action of theirs, or damage
    /// dealt to them, which stays true once they have left the game (CR 800.4i).
    pub const fn of_the_player(edge: u8) -> bool {
        matches!(
            edge,
            ATTACKED
                | CREATED
                | CAST
                | CAST_VALUES
                | CAST_GREATEST
                | CAST_TYPES
                | DISCARDED
                | SACRIFICED
                | COMBAT_DAMAGE
                | NONCOMBAT_DAMAGE
                | COUNTERS_PUT
                | PLUS_ONE_PUT
                | SCRIED
                | SURVEILLED
                | CYCLED
                | UPKEEP_BEGAN
                | INVESTIGATED
                | EXCESS_DEALT
                | LOYALTY_ACTIVATED
                | EXHAUST_BEGUN
                | EXTRA_TURN_BEGAN
                | VISITED
                | ATTACKED_DEFENDERS
                | ATTACK_POWER
                | OPPONENT_CROWNED
        )
    }

    /// A permanent entering the battlefield (CR 603.6a): read after the batch.
    pub const ENTERED: u8 = 0;
    /// A permanent put into a graveyard from the battlefield (CR 700.4): read
    /// as it last was there (CR 608.2h).
    pub const DIED: u8 = 1;
    /// A creature declared as an attacker (CR 508.1a): counted as the
    /// declaration is made, as it was then; not one put onto the battlefield
    /// attacking (CR 508.4).
    pub const ATTACKED: u8 = 2;
    /// A token created (CR 111.2) and put onto the battlefield: counted for the
    /// creator, whoever the token enters under, tested on the post-batch
    /// `chars` (a `Cause::Create` row only; a spell copy is none, CR 608.3f).
    pub const CREATED: u8 = 3;
    // fam-records
    /// A spell cast (CR 601.2i): counted for its caster, on the characteristics
    /// it has as it becomes cast (its X counted, CR 202.3e). A copy is not cast
    /// (CR 707.10), nor is a land played (CR 305.1).
    pub const CAST: u8 = 4;
    /// A card discarded, for the player who discarded it (CR 701.9a), as it was in that player's
    /// hand, wherever it went (CR 701.9c).
    pub const DISCARDED: u8 = 5;
    /// A permanent sacrificed (CR 701.21a), for the player who controlled it, as it last existed
    /// on the battlefield, wherever it went (CR 614.6).
    pub const SACRIFICED: u8 = 6;
    /// A card put into a graveyard from anywhere (CR 404.1), for the graveyard's owner, as the
    /// card is there: a token or a copy is no card (CR 111.7, 707.10).
    pub const PUT_INTO_GRAVEYARD: u8 = 7;
    /// A permanent that left the battlefield (CR 603.6c), for the player who controlled it, as it
    /// last existed there, wherever it went.
    pub const LEFT_BATTLEFIELD: u8 = 13;
    /// Combat damage dealt to a player (CR 510.2, 120.3): its points count for that player, the
    /// filter is asked of the source as the damage is dealt, or as it last existed (CR 608.2h).
    pub const COMBAT_DAMAGE: u8 = 12;
    /// Any other damage dealt to a player (CR 120.2b), counted as [`COMBAT_DAMAGE`] is.
    pub const NONCOMBAT_DAMAGE: u8 = 14;
    /// A permanent entering the battlefield, for a text that asks for another than its source: it
    /// counts as [`ENTERED`] does, and each permanent it counts carries [`super::OWN_ENTRY`], which
    /// the read takes off for the source ([`super::own_entry`]).
    pub const ANOTHER_ENTERED: u8 = 9;
    /// Counters put on an object (CR 122.6), those it entered with included: each counts for the
    /// player who put it, the filter asked once the batch is written, `you` being that player.
    pub const COUNTERS_PUT: u8 = 11;
    /// +1/+1 counters, counted as [`COUNTERS_PUT`] are.
    pub const PLUS_ONE_PUT: u8 = 15;
    /// A player scried (CR 701.22d); the filter is any.
    pub const SCRIED: u8 = 16;
    /// A player surveilled (CR 701.25d); the filter is any.
    pub const SURVEILLED: u8 = 17;
    /// A card cycled (CR 702.29c), counted as [`DISCARDED`] is, which it is too.
    pub const CYCLED: u8 = 19;
    /// An upkeep step began (CR 503.1), counted for the active player; the filter is any.
    pub const UPKEEP_BEGAN: u8 = 20;
    /// A player investigated (CR 701.16a); the filter is any.
    pub const INVESTIGATED: u8 = 22;
    /// Excess damage dealt to a permanent (CR 120.10), one for each batch that deals it some: counted
    /// for the player who controls it as it is dealt, the filter asked of it then.
    pub const EXCESS_DEALT: u8 = 21;
    /// Damage dealt to a permanent (CR 120.3): no seat's count. Its points are kept on the permanent
    /// (`gx-core::marks::link::DAMAGE_SUM`), apart for each controller of a source; the filter is asked of the
    /// source as the damage is dealt, its own source being the permanent.
    pub const DEALT_TO: u8 = 23;
    /// Damage a source dealt (CR 120.4): no seat's count. Its points are kept on the source
    /// (`gx-core::marks::link::DAMAGE_SUM`), apart for each player who controlled it as it dealt some; the filter
    /// is asked of the source then.
    pub const DEALT_BY: u8 = 24;
    /// [`DEALT_BY`] of combat damage dealt to a player alone (CR 510.2).
    pub const COMBAT_DEALT_BY: u8 = 25;
    /// Whether a watch of edge `e` is a sum kept on an object (`gx-core::marks::link::DAMAGE_SUM`).
    pub const fn is_sum(e: u8) -> bool {
        matches!(e, DEALT_TO | DEALT_BY | COMBAT_DEALT_BY)
    }
    /// A loyalty ability activated (CR 606.2, 602.2a), for the player who activated it, as it is put on
    /// the stack; the filter is any.
    pub const LOYALTY_ACTIVATED: u8 = 26;
    /// An extra turn began (CR 500.7), counted for the player whose turn it is; the filter is any.
    pub const EXTRA_TURN_BEGAN: u8 = 27;
    /// [`CAST`], of which the row holds the total mana value and not the number.
    pub const CAST_VALUES: u8 = 28;
    /// [`CAST`], of which the row holds the greatest mana value.
    pub const CAST_GREATEST: u8 = 29;
    /// [`CAST`], of which the row holds the card types, a bit each: read with [`super::BIT_COUNT`].
    pub const CAST_TYPES: u8 = 30;
    /// An exhaust ability begun to be activated (CR 702.177b), a mana ability too, for the player who
    /// activates it; the filter is any.
    pub const EXHAUST_BEGUN: u8 = 31;
    /// An Attraction visited (CR 701.52a), for the player who rolled: each Attraction once a turn; the filter is any.
    pub const VISITED: u8 = 32;
    /// A land the player played (CR 305.1), from any zone, as it was there: never one that was put onto the
    /// battlefield. The filter reads the zone it was played from as [`CAST`]'s does.
    pub const LAND_PLAYED: u8 = 33;
    /// The energy a player paid or lost (CR 107.14, 122.1), one for each. The filter is not asked.
    pub const ENERGY_LOST: u8 = 34;
    /// Noncombat damage dealt to a player or a permanent (CR 120.2b): its points count for the player who
    /// controls the source as it is dealt, or last did (CR 608.2h), the filter asked of the source then.
    pub const NONCOMBAT_DEALT_BY: u8 = 35;
    /// A permanent turned face up (CR 708.8), for the player whose special action, spell or ability did it (CR
    /// 116.2b, 608.2c); the filter is any.
    pub const TURNED_UP: u8 = 36;
    /// Combat damage dealt to a player (CR 510.2, 702.76a): its points count for the player who
    /// controlled the source as it dealt that damage, or last did (CR 608.2h), the filter asked of the source then.
    pub const COMBAT_DEALT_BY_PLAYER: u8 = 37;
    /// Declared attackers against a player or a planeswalker that player controls (CR 508.1, 508.4):
    /// a per-seat bitmask of defending seats (`1 << def`), never set for a battle or a creature put
    /// onto the battlefield attacking; the filter is any.
    pub const ATTACKED_DEFENDERS: u8 = 38;
    /// A permanent destroyed (CR 701.8a) by a spell or ability that an opponent of its controller controls as it
    /// is destroyed: counted for the player who controlled the permanent, as it last was there (CR 608.2h),
    /// wherever it went.
    pub const DESTROYED_BY_OPPONENT: u8 = 39;
    /// A declaration of attackers (CR 508.1), one for each that passes, counted for the attacking player: the filter is
    /// asked of the declaration as a whole, whose power is the total power of the declared attackers.
    pub const ATTACK_POWER: u8 = 48;
    /// A time an opponent of the player became the monarch (CR 102.2, 726.3); the filter is any. A triggered
    /// ability of the source's own entering whose routine reads it has as `ctx.x` what the count was as it
    /// triggered (CR 610.3b).
    pub const OPPONENT_CROWNED: u8 = 49;
    /// The edge a watch of `e` crosses, whatever its row holds of it.
    pub const fn crossed(e: u8) -> u8 {
        if matches!(e, CAST_VALUES | CAST_GREATEST | CAST_TYPES) {
            CAST
        } else {
            e
        }
    }
    /// The edge of a permanent that left the battlefield for a zone of kind `to`, a zone code (CR 400.7,
    /// 603.6c): counted for the player who controlled it, as it last was there (CR 608.2h).
    pub const fn left_to(to: u8) -> u8 {
        0x28 | (to & 7)
    }
    /// The flag of the edge of an object that moved between two zones ([`moved`]).
    pub const MOVED: u8 = 0x40;
    /// The zone codes of [`moved`], `gx_state::zone::ZoneKind`'s numbers.
    pub const LIBRARY: u8 = 0;
    /// A hand.
    pub const HAND: u8 = 1;
    /// A graveyard.
    pub const GRAVEYARD: u8 = 2;
    /// The battlefield.
    pub const BATTLEFIELD: u8 = 3;
    /// The stack.
    pub const STACK: u8 = 4;
    /// Exile.
    pub const EXILE: u8 = 5;
    /// The command zone.
    pub const COMMAND: u8 = 6;
    /// Any zone.
    pub const ANY_ZONE: u8 = 7;
    /// The flag of the edge that is a fixed tally ([`tally`]).
    pub const TALLY: u8 = 0x80;

    /// The fixed tally `id` in the place of an edge: what a watch of an earlier turn keeps
    /// ([`super::Watch::span`]) when the seat's row counts it anyway.
    pub const fn tally(id: u16) -> u8 {
        TALLY | (id & 0x3F) as u8
    }

    /// The edge of an object that moved from a zone of kind `from` into one of kind `to` (CR
    /// 400.7), each a zone code: counted for its owner
    /// (CR 400.3), as it last was in the zone it left (CR 608.2h).
    pub const fn moved(from: u8, to: u8) -> u8 {
        MOVED | (from & 7) << 3 | (to & 7)
    }
}

/// One watched filter: the objects that cross `edge` under a seat's control
/// and pass `filter` count once for that seat in the watch's tally id. The
/// filter holds no controller test, but for the counters edges.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Watch {
    /// An [`edge`] code.
    pub edge: u8,
    /// What the object must be.
    pub filter: crate::filter::Filter,
    /// The objects that pass at one time count once together, not each: "whenever you discard one
    /// or more cards for the first time each turn" (CR 603.2c).
    pub batches: bool,
    /// The turns it counts, a [`span`] code. A watch of earlier turns is no count of its own: the
    /// link makes it a [`Kept`] row over the count of the same events in one turn.
    pub span: u8,
}

/// The turns a [`Watch`] counts (CR 500.1).
pub mod span {
    /// This turn.
    pub const THIS_TURN: u8 = 0;
    /// The turn just before this one, whoever took it.
    pub const LAST_TURN: u8 = 1;
    /// The turns since the seat's own last turn ended, this turn left out: 1 when it happened in
    /// one of them, else 0.
    pub const SINCE_OWN_TURN: u8 = 2;
    /// The turns of the game before this one: 1 when it happened in one of them, else 0. Never a number:
    /// the turn that ends may be written twice, where the next one is skipped (CR 500.11, 614.10).
    pub const THIS_GAME: u8 = 3;
    /// The seat's own last turn that is over, whole: a number, or a mask of seats.
    pub const OWN_LAST_TURN: u8 = 4;
    /// A per-seat value recorded as the turn began (CR 500.1, 608.2h): `Kept.of` is a
    /// [`turn_began`] code rather than a tally id.
    pub const TURN_BEGAN: u8 = 5;
}

/// Which per-seat value a [`Kept`] row with [`span::TURN_BEGAN`] records as each turn begins.
pub mod turn_began {
    /// The seat's life total (clamped at 0 for positive-only uses, CR 107.1b).
    pub const LIFE: u16 = 0;
    /// The number of cards in the seat's hand.
    pub const CARDS_IN_HAND: u16 = 1;
    /// The number of untapped lands the seat controlled (before the untap step, CR 502.1).
    pub const UNTAPPED_LANDS: u16 = 2;
    /// 1 if the seat was the monarch, else 0 (CR 726.2).
    pub const MONARCH: u16 = 3;
}

/// The first id of what the row keeps of earlier turns (`gx_state::event::tally::HISTORY_FROM`):
/// row `k` of `Program::history_kept` is id `KEPT_FROM + k`, which no turn's start clears.
pub const KEPT_FROM: u16 = 60;
/// Most rows of earlier turns one program keeps; one more is a build error, never a wrap.
pub const MAX_KEPT: usize = IDS - KEPT_FROM as usize;

/// What the seat's row keeps of an earlier turn: written for every seat as the next turn begins,
/// from what tally `of` holds of the turn that ends (CR 500.1, 603.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Kept {
    /// A [`span`] code, not `THIS_TURN`.
    pub span: u8,
    /// The tally of one turn it reads.
    pub of: u16,
}

impl Kept {
    /// What the row holds once the turn ends in which its tally came to `now`: `was` it held, `own`
    /// the turn was the seat's own.
    pub fn next(self, was: u16, now: u16, own: bool) -> u16 {
        match self.span {
            span::LAST_TURN => now,
            span::OWN_LAST_TURN if own => now,
            span::OWN_LAST_TURN => was,
            span::SINCE_OWN_TURN if own => 0,
            _ => u16::from(was != 0 || now != 0),
        }
    }
}

/// Whether tally `id` is of a watch that counts [batches](Watch::batches).
pub fn counts_batches(watches: &[Watch], id: u16) -> bool {
    id.checked_sub(WATCH_FROM)
        .and_then(|k| watches.get(usize::from(k)))
        .is_some_and(|w| w.batches)
}

/// Whether an attacker passes `f` at each of its attacks of a turn or at none: `f` asks at most
/// whether it is a creature, as every attacker is (CR 508.1a), and a token, as an object is or is
/// not for good (CR 111.1). A creature that attacks again in the turn (CR 506.1) has then been
/// counted by its first attack; for any other filter the engine keeps an [`attack_flag`].
pub fn same_each_attack(f: &crate::filter::Filter) -> bool {
    use crate::filter::{patch, sig, status};
    let creature = crate::subtype_kinds::ty::CREATURE;
    let fixed = (creature as u128) << sig::TYPES | 1 << (sig::STATUS + status::TOKEN);
    f.atoms_n == 0
        && (f.clauses.iter().take(usize::from(f.n)))
            .all(|c| c.patch == patch::NONE && c.mask & !fixed == 0)
}

/// Most [`changing_attack`] watches one program holds: each has a flag in the 16-bit mark of an
/// attacker, beside its 4-bit number of attacks. One more is a build error, never a wrap.
pub const MAX_CHANGING_ATTACKS: usize = 12;

/// Whether `w` counts attackers by what may change between two attacks of a turn.
pub fn changing_attack(w: &Watch) -> bool {
    w.edge == edge::ATTACKED && !same_each_attack(&w.filter)
}

/// The flag that says watch `k` of the program's `watches` has counted an attacker this turn:
/// bit `i` for the `i`-th [`changing_attack`] watch, `None` for any other watch.
pub fn attack_flag(watches: &[Watch], k: usize) -> Option<u16> {
    watches.get(k).filter(|w| changing_attack(w))?;
    let i = watches
        .iter()
        .take(k)
        .filter(|w| changing_attack(w))
        .count();
    (i < MAX_CHANGING_ATTACKS).then(|| 1 << i)
}

/// The mark (`gx-core::marks::link::OWN_ENTRY`) on a permanent that a watch of edge
/// [`edge::ANOTHER_ENTERED`] counted as it entered: the seat it counted for in bits 0 to 2 and the
/// watches' flags ([`another_flag`]) above them. What the permanent is, and who controls it, may
/// change later in the turn; the mark says how it was counted (CR 603.6a, 400.7). It is gone as
/// the next turn begins.
pub const OWN_ENTRY: u16 = 0x7E92;
/// Bits of the mark's value that hold the seat.
const OWN_SEAT_BITS: u32 = 3;
/// Most [`edge::ANOTHER_ENTERED`] watches one program holds, a flag each in the 16-bit mark. One
/// more is a build error, never a wrap.
pub const MAX_ANOTHER: usize = (u16::BITS - OWN_SEAT_BITS) as usize;

/// The bit watch `k` of the program's `watches` sets in the [`OWN_ENTRY`] mark of a permanent it
/// counts, `None` for a watch of any other edge.
pub fn another_flag(watches: &[Watch], k: usize) -> Option<u16> {
    let is = |w: &&Watch| w.edge == edge::ANOTHER_ENTERED;
    watches.get(k).filter(is)?;
    let i = watches.iter().take(k).filter(is).count();
    (i < MAX_ANOTHER).then(|| 1 << (i as u32 + OWN_SEAT_BITS))
}

/// Whether tally `id` holds an entry of a source whose [`OWN_ENTRY`] mark is `value`, read for
/// `seat`: it was counted there and by that watch.
pub fn own_entry(watches: &[Watch], id: u16, seat: u8, value: u16) -> bool {
    (id & 0xFF)
        .checked_sub(WATCH_FROM)
        .and_then(|k| another_flag(watches, usize::from(k)))
        .is_some_and(|f| value & f != 0 && value & ((1 << OWN_SEAT_BITS) - 1) == u16::from(seat))
}

/// Most sums ([`edge::is_sum`]) one program holds, a mark each (`gx-core::marks::link::DAMAGE_SUM`). One
/// more is a build error.
pub const MAX_SUMS: usize = 4;
/// The most points one `DAMAGE_SUM` row holds; more stays there.
pub const MAX_POINTS: u16 = u16::MAX >> OWN_SEAT_BITS;

/// Which `DAMAGE_SUM` mark tally `id` reads, flags ignored; `None` for any other tally.
pub fn sum_of(watches: &[Watch], id: u16) -> Option<usize> {
    let is = |w: &&Watch| edge::is_sum(w.edge);
    let k = usize::from((id & 0xFF).checked_sub(WATCH_FROM)?);
    watches.get(k).filter(is)?;
    let i = watches.iter().take(k).filter(is).count();
    (i < MAX_SUMS).then_some(i)
}

/// The value of a `DAMAGE_SUM` row: `points`, at most [`MAX_POINTS`], from the sources of `seat`.
pub fn damage_sum(seat: u8, points: u32) -> u16 {
    let n = points.min(u32::from(MAX_POINTS)) as u16;
    n << OWN_SEAT_BITS | u16::from(seat) & ((1 << OWN_SEAT_BITS) - 1)
}

/// The seat and the points of a `DAMAGE_SUM` row's `value`.
pub const fn damage_sum_parts(value: u16) -> (u8, u16) {
    (
        (value & ((1 << OWN_SEAT_BITS) - 1)) as u8,
        value >> OWN_SEAT_BITS,
    )
}

/// The mark (`gx-core::marks::link::COUNTERS_PUT`) on an object that counters were put on this
/// turn (CR 122.6, those it entered with included): the seats that put any in bits 0 to 7, those
/// that put a +1/+1 counter in bits 8 to 15. It is gone as the next turn begins, and it is kept
/// only for a program that asks ([`crate::rare::COUNTERS_PUT`]).
pub const COUNTERS_PUT: u16 = 0x7E96;

/// The [`crate::filter::atom::seat_history`] bits of a [`COUNTERS_PUT`] mark of value `mark`, said
/// of the controller `you`.
pub const fn counters_put_bits(mark: u16, you: u8) -> u8 {
    use crate::filter::atom::seat_history::{COUNTERS, PLUS_ONE, bits};
    let [any, plus] = mark.to_le_bytes();
    bits(COUNTERS, any, you) | bits(PLUS_ONE, plus, you)
}

/// A flag on an id `GET_TALLY`, a [`super::cond::TURN_HISTORY`] and a [`super::cond::TALLY_NTH`] row
/// read: the tally summed over every seat of the game, a seat that left included,
/// in place of the named seat's ("a creature died this turn", CR 700.4).
pub const EVERY_SEAT: u16 = 0x100;
/// A flag on an id `GET_TALLY` reads: the number of bits set in the stored
/// mask, not the number (`OPPONENTS_ATTACKED`, CR 508.6). The id must carry it
/// when it is in [`MASKS`]. On a sum kept on the sources ([`edge::DEALT_BY`]): the number of a
/// player's sources, not the most points one of them dealt.
pub const BIT_COUNT: u16 = 0x1000;
/// A flag on [`OPPONENTS_ATTACKED`] as `GET_TALLY` reads it: only the opponents
/// attacked in the declare attackers step it is now (CR 702.121a, 508.1), not in
/// the turn's other combats.
pub const THIS_COMBAT: u16 = 0x8000;
/// A flag on a [`super::cond::TURN_HISTORY`] row's id, of a trigger or a static: the row holds when
/// some opponent of the controller has a tally that compares as the row says
/// ("if an opponent lost life this turn", CR 102.2). One who left the game
/// counts for their own history ([`found_after_leaving`], CR 800.4a, 800.4i).
pub const ANY_OPPONENT: u16 = 0x400;
/// A flag on a [`super::cond::TALLY_NTH`] row's id: the count holds only
/// while the controller is the active player ("the first time during each of
/// your turns", CR 102.1, 603.2).
pub const YOUR_TURN: u16 = 0x200;
/// A flag on a [`super::cond::TALLY_NTH`] row's id: the count holds only
/// while the event's player is the active player ("the first time during each
/// of their turns", CR 102.1, 603.2).
pub const EVENT_TURN: u16 = 0x2000;
/// A flag on a [`super::cond::TURN_HISTORY`] row's id: read the tally of the
/// event's or affected player (`EventSubject`) rather than the controller
/// (CR 500.4, 601.3).
pub const EVENT_SEAT: u16 = 0x4000;

/// Set in the `n` of a [`super::leg::REQUIRES_CONTROL`] leg that compares a
/// this-turn tally with a constant instead of counting permanents (CR 602.5b,
/// 500.4): `n & 0xFF` is the constant; the leg's filter slot carries the tally
/// id and comparison ([`history_filter`]).
pub const ACT_HISTORY: u16 = 0x0200;

/// The filter slot of an [`ACT_HISTORY`] leg: tally `id` (with
/// [`EVERY_SEAT`] for every seat's sum) in the low twelve bits of the first
/// clause's `want`, and the `crate::filter::cmp` code above them. Nothing
/// tests that filter.
pub const fn history_filter(id: u16, cmp: u8) -> crate::filter::Filter {
    let none = crate::filter::Clause {
        mask: 0,
        want: 0,
        patch: crate::filter::patch::NONE,
    };
    crate::filter::Filter {
        clauses: [
            crate::filter::Clause {
                want: id as u128 | (cmp as u128) << 12,
                ..none
            },
            none,
            none,
            none,
        ],
        n: 1,
        ..crate::filter::Filter::ANY
    }
}

/// The tally id and comparison code a [`history_filter`] carries.
pub const fn history_of(f: &crate::filter::Filter) -> Option<(u16, u8)> {
    let c = &f.clauses[0];
    if (f.n == 1 || f.n == 2) && c.mask == 0 && c.want <= u16::MAX as u128 {
        Some(((c.want & 0xFFF) as u16, (c.want >> 12) as u8))
    } else {
        None
    }
}

/// `f`, a [`history_filter`], with a second tally that may pass in the place of the first (CR 602.5):
/// its id, comparison and constant, in the second clause.
pub const fn or_history(
    mut f: crate::filter::Filter,
    (id, cmp, n): Asked,
) -> crate::filter::Filter {
    f.clauses[1].want = id as u128 | (cmp as u128) << 12 | (n as u128) << 16;
    f.n = 2;
    f
}

/// What a leg asks of a tally: its id, the `crate::filter::cmp` code and the constant.
pub type Asked = (u16, u8, u8);

/// What an [`ACT_HISTORY`] leg asks: one tally, or two of which one is enough ([`or_history`]). None for
/// any other leg.
pub fn asked(l: &super::Leg) -> impl Iterator<Item = Asked> {
    // The bit says something else in a leg of another kind, and beside a count of cards.
    let kind = matches!(
        l.kind,
        super::leg::REQUIRES_CONTROL | crate::spell_legs::REQUIRES_OPPONENT
    );
    let of_tallies = kind && l.n & (ACT_HISTORY | super::leg::CARDS_IN) == ACT_HISTORY;
    let first = of_tallies.then(|| history_of(&l.filter)).flatten();
    let w = l.filter.clauses[1].want;
    let second = first
        .filter(|_| l.filter.n == 2)
        .map(|_| ((w & 0xFFF) as u16, (w >> 12 & 0xF) as u8, (w >> 16) as u8));
    let first = first.map(|(id, cmp)| (id, cmp, l.n as u8));
    first.into_iter().chain(second)
}

/// Writes the ids of the tallies `l` asks for anew, in the order of [`asked`]; `to` answers `None` for one
/// that stays.
pub fn rename<E>(
    l: &mut super::Leg,
    mut to: impl FnMut(u16) -> Result<Option<u16>, E>,
) -> Result<(), E> {
    let mut all = asked(l);
    let (first, second) = (all.next(), all.next());
    drop(all);
    let Some((id, cmp, _)) = first else {
        return Ok(());
    };
    let mut f = history_filter(to(id)?.unwrap_or(id), cmp);
    if let Some((id, cmp, n)) = second {
        f = or_history(f, (to(id)?.unwrap_or(id), cmp, n));
    }
    l.filter = f;
    Ok(())
}

/// Tallies a seat's `history` row holds (`gx_state::event::tally::COUNT`).
pub const IDS: usize = 64;

/// What the loop fingerprint keeps of each this-turn tally: the value capped
/// at the program's largest constant any condition compares that tally with,
/// plus one (CR 104.4b, 733.4). A threshold read ("three or more this turn")
/// then tells the states apart on both sides of the threshold, and a tally
/// that only grows past every threshold repeats, so the loop is still found.
/// A tally no condition compares holds 0: it is masked.
///
/// Built when the program is, from the rows and routines that compare a
/// tally ([`Clamp::compares`]); never in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clamp([u16; IDS], u64);

impl Clamp {
    /// Every tally masked: no condition compares one.
    pub const MASKED: Clamp = Clamp([0; IDS], 0);

    /// The cap of tally `id` (flags ignored); 0 for an id past the row.
    pub fn of(&self, id: usize) -> u16 {
        self.0.get(id).copied().unwrap_or(0)
    }

    /// A condition compares tally `id` (flags ignored) with the constant `n`:
    /// the cap is at least `n + 1` (a negative `n` caps like 0).
    pub fn compares(&mut self, id: u16, n: i32) {
        let n = n.clamp(0, i32::from(u16::MAX) - 1) as u16;
        self.raise(id, n + 1);
    }

    /// A condition reads tally `id` (flags ignored) against a value this
    /// table cannot know: the tally is kept whole.
    pub fn unbounded(&mut self, id: u16) {
        self.raise(id, u16::MAX);
    }

    /// The tallies any condition reads, a mask by id (bit `id`): the ids whose
    /// cap is not 0 (`Program::tally_reads`).
    pub fn reads(&self) -> u64 {
        self.1
    }

    /// Every tally is kept whole.
    pub fn unbounded_all(&mut self) {
        self.0 = [u16::MAX; IDS];
        self.1 = u64::MAX;
    }

    fn raise(&mut self, id: u16, cap: u16) {
        let i = usize::from(id & 0xFF);
        if let Some(c) = self.0.get_mut(i) {
            *c = (*c).max(cap);
            self.1 |= u64::from(*c != 0) << i;
        }
    }

    /// Moves the cap of each routine-local watch `k` (id `WATCH_FROM + k`) to
    /// its program id `WATCH_FROM + map[k]`; a local watch past `map` is kept
    /// whole. The link calls it once per routine.
    pub fn remap_watches(&mut self, map: &[u8]) {
        let mut old = [0u16; MAX_WATCHES];
        let ours = self.0.iter_mut().skip(usize::from(WATCH_FROM));
        for (o, c) in old.iter_mut().zip(ours) {
            *o = core::mem::take(c);
        }
        for (k, &cap) in old.iter().enumerate() {
            let to = map.get(k).map_or(k, |&g| usize::from(g));
            if let Some(c) = self.0.get_mut(usize::from(WATCH_FROM) + to) {
                *c = (*c).max(cap);
            }
        }
        // The watches' ids and those of the kept rows after them.
        let from = usize::from(WATCH_FROM);
        let now = (self.0.iter().enumerate().skip(from))
            .fold(0, |m, (id, &c)| m | u64::from(c != 0) << id);
        self.1 = self.1 & ((1u64 << from) - 1) | now;
    }

    /// The caps of both.
    pub fn merge(&mut self, other: &Clamp) {
        for (c, &o) in self.0.iter_mut().zip(&other.0) {
            *c = (*c).max(o);
        }
        self.1 |= other.1;
    }

    /// Notes the tally a row compares ([`super::Cond::tally_id`]) with its
    /// constant; any other row notes nothing.
    pub fn row(&mut self, c: &super::Cond) {
        let tallied = c.kind == super::cond::TALLY_NTH || c.kind == super::cond::TURN_HISTORY;
        if let (true, Some(id)) = (tallied, c.tally_id()) {
            self.compares(id, i32::from(c.value));
        }
    }
}

impl Default for Clamp {
    fn default() -> Self {
        Self::MASKED
    }
}
