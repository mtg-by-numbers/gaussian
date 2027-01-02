//! `gx-prog::enter`: how a face's permanent enters the battlefield (CR
//! 614.1c, 614.1d, 614.12), as the entering path reads it
//! (`gx_view::ce::part::Program::entry`).
//!
//! An [`Entry`] is the face's own entry modifiers: it enters tapped
//! ([`flags::TAPPED`]) and with up to two kinds of counters, each a fixed
//! amount or the X its spell was cast with ([`flags::X0`], [`flags::X1`];
//! CR 107.3m). A counter pair with amount 0 and no X flag is none. With
//! [`flags::TAPPED_IF`] it enters tapped when both [`Entry::conds`] hold
//! ("enters tapped unless you control ...", CR 614.1c, 614.12). Its
//! controller chooses a value of each kind of [`Entry::choose`] as it enters
//! (CR 614.1c, 614.12; [`crate::chosen`]), written as a mark on the object the
//! move makes (`gx_core::chosen`).
//!
//! A counted entry ([`Entry::counted`]; "enters with a +1/+1 counter for each
//! Zombie card in your graveyard", CR 122.6, 614.1c) has counter pair 0's
//! amount counted as it enters: the number of objects passing
//! `conds[1].filter` (a [`cond::COUNT`] test whose filter names its zone),
//! read before the batch is written (CR 614.12); with `conds[1].cmp` of
//! [`counted::MAX_POWER`] the amount is the greatest power among them. The mark is `conds[1]` itself: it is a count test only while
//! [`flags::TAPPED_IF`] is clear (when that flag is set `conds` are its two
//! tests), and an entry that is both refuses at compile time.
//!
//! A conditional pair ([`Entry::pair1_if`]; "if it was kicked, it enters with
//! two +1/+1 counters", CR 702.33d, 608.2c) is always pair 1: the entering
//! path adds it only when its test holds as the permanent would enter.
//!
//! Pair 1 is counted in the same way by `conds[0]` ([`Entry::counted_too`]), with or without that test: "a counter for
//! each red creature and a counter for each green one" counts a creature of both colours twice (CR 122.6), and
//! "if it was kicked, a counter for each ..." counts only when it was.

use crate::spell::{Cond, Leg, cond};

/// How a counted entry's amount reads the objects passing its filter: the
/// [`Cond::cmp`] of the counted test (unused by a count test otherwise).
pub mod counted {
    /// The number of objects (CR 122.6: "a counter for each ...").
    pub const COUNT: u8 = 0;
    /// The greatest power among them, 0 for none (CR 208.1: "counters equal
    /// to the greatest power among other creatures you control").
    pub const MAX_POWER: u8 = 1;
    /// Mana spent to cast the entering permanent's spell (CR 601.2h, 614.1c,
    /// 702.44a): `conds[1].value` holds the `gx_prog::filter::mana_spent` query
    /// byte. A permanent not cast reads 0.
    pub const MANA_SPENT: u8 = 2;
    /// Times the entering permanent's spell was kicked (CR 702.33d, 614.1c,
    /// 122.6): "for each time it was kicked". A permanent not cast reads 0.
    pub const KICKS: u8 = 3;
    /// The total toughness of the objects (CR 208.1), 0 when that is less than 0 (CR 107.1b).
    pub const SUM_TOUGHNESS: u8 = 4;
    /// The creatures that convoked the entering permanent's spell (CR 702.51c, 614.1c). A
    /// permanent not cast reads 0.
    pub const CONVOKED: u8 = 5;
    /// A this-turn tally of the entering permanent's controller
    /// (`gx_prog::spell::tally` id in `conds[1].value`, CR 614.1c, 614.12): with `EVERY_SEAT`
    /// that of all players added up, with `ANY_OPPONENT` that of the controller's opponents
    /// added up (CR 702.54b: bloodthirst X).
    pub const TALLY: u8 = 6;
    /// The total mana value of the objects (CR 202.3).
    pub const SUM_MANA_VALUE: u8 = 7;
    /// The times the controller cast a commander of theirs from the command zone (CR 903.8).
    pub const CMDR_CASTS: u8 = 8;
    /// The counters of the kind `conds[1].value` on the objects, together (CR 122.1).
    pub const COUNTERS: u8 = 9;
    /// The life total of the controller, 0 for less (CR 119.1, 107.1b).
    pub const LIFE: u8 = 10;
    /// The opponents whose own this-turn tally `conds[1].value` is one or more (CR 102.2, 119.3).
    pub const OPPONENTS_WITH: u8 = 11;
    /// The different values among the objects of the property `conds[1].value`
    /// ([`crate::filter::values`]; CR 205.3m).
    pub const DISTINCT: u8 = 12;
    /// The bits of `conds[1].cmp` that hold the kind; the others hold one less than the number
    /// each is times ("two counters for each ...", CR 122.6).
    pub const KIND: u8 = 0x0F;

    /// The kind and the number each is times that `cmp` holds.
    pub const fn parts(cmp: u8) -> (u8, u8) {
        (cmp & KIND, (cmp >> 4) + 1)
    }

    /// The `cmp` of `kind` counted `times` over; `None` for a number from outside 1..=16.
    pub const fn times(kind: u8, times: u8) -> Option<u8> {
        match times {
            1..=16 => Some(kind | (times - 1) << 4),
            _ => None,
        }
    }
    /// Every counted-amount kind, with its name: the registry `tests/id_registry.rs` checks.
    pub const ALL: &[(u8, &str)] = &[
        (COUNT, "COUNT"),
        (MAX_POWER, "MAX_POWER"),
        (MANA_SPENT, "MANA_SPENT"),
        (KICKS, "KICKS"),
        (SUM_TOUGHNESS, "SUM_TOUGHNESS"),
        (CONVOKED, "CONVOKED"),
        (TALLY, "TALLY"),
        (SUM_MANA_VALUE, "SUM_MANA_VALUE"),
        (CMDR_CASTS, "CMDR_CASTS"),
        (COUNTERS, "COUNTERS"),
        (LIFE, "LIFE"),
        (OPPONENTS_WITH, "OPPONENTS_WITH"),
        (DISTINCT, "DISTINCT"),
    ];
}

/// The bits of a "may enter as a copy" row's `value` (CR 614.1d, 707.9a, 611.2a).
pub mod copy {
    /// It enters tapped when it is a copy.
    pub const TAPPED: i16 = 1;
    /// The entry's counters are on it only when it is a copy ([`super::Entry::copy_counter`]).
    pub const WITH: i16 = 2;
    /// The kind of a counter pair of the copy that stands for every counter on the copied object (CR 122.1).
    pub const COUNTERS_OF: u8 = 0;
    /// It is a copy only until end of turn.
    pub const UNTIL_END_OF_TURN: i16 = 4;
    /// From this bit up: the template of its exceptions (`Program::copy_except`), `0` for none.
    pub const TEMPLATE: u32 = 3;
    /// The copy has the keywords of its exceptions only when the test of its first counters holds (CR 707.9f): one
    /// "if it's a creature" for both. The template after its own has the other exceptions alone.
    pub const TESTED: i16 = i16::MIN;
    const _: () = assert!(crate::copy::MAX_TEMPLATES <= i16::MAX as u16 >> TEMPLATE);
}

/// The values of [`Entry::bound`]: which of the day and night keywords the face
/// carries (CR 702.145a).
pub mod bound {
    /// Neither keyword.
    pub const NONE: u8 = 0;
    /// Daybound: the face is the one that shows by day.
    pub const DAY: u8 = 1;
    /// Nightbound: the face is the one that shows by night.
    pub const NIGHT: u8 = 2;
    /// The two keyword bits: what the face's abilities have.
    pub const KEYWORDS: u8 = 3;
    /// Its own entry says it becomes day as it enters when it is neither day
    /// nor night (CR 732.1, 614.1c). Not a keyword.
    pub const NEITHER_DAY: u8 = 4;
    /// The same for night.
    pub const NEITHER_NIGHT: u8 = 8;
}

/// `DESIGNATE seat, DESIGNATE_DAY_NIGHT, v`: the game becomes day (`v` 1) or
/// night (`v` 2), as `SetFace{day-night}` writes it (CR 732.1). The seat only
/// names whose effect it is.
pub const DESIGNATE_DAY_NIGHT: u8 = 19;

/// `DESIGNATE obj, DESIGNATE_EXPLORED, seat`: the permanent `obj` explored,
/// `seat` its controller (CR 701.44b); the engine stages `Act(EXPLORED)`. The byte above the seat says
/// which card was revealed ([`EXPLORED_LAND`], [`EXPLORED_NONLAND`], 0 for none).
pub const DESIGNATE_EXPLORED: u8 = 22;
/// The explore revealed a land card (CR 701.44a): the event's amount.
pub const EXPLORED_LAND: u32 = 1;
/// The explore revealed a card that is no land card.
pub const EXPLORED_NONLAND: u32 = 2;

/// `DESIGNATE seat, DESIGNATE_AMASSED, #0`: the seat amassed (CR 701.47b); the
/// engine stages `Act(AMASSED)`.
pub const DESIGNATE_AMASSED: u8 = 23;

/// `DESIGNATE obj, DESIGNATE_EXPLOITED, seat`: the resolving ability's source
/// exploited `obj`, the creature `seat` sacrifices in the same batch (CR
/// 702.110b); the engine stages `Act(EXPLOITED)`.
pub const DESIGNATE_EXPLOITED: u8 = 25;
/// `DESIGNATE obj, id`: `obj` is exiled instead of being put anywhere else from the battlefield,
/// by the fact unearth writes, with no end step of its own (CR 614.1a).
pub const DESIGNATE_LEAVES_EXILED: u8 = 26;
/// `DESIGNATE seat, DESIGNATE_PROLIFERATED, #0`: the seat proliferated (CR 701.34a); the engine stages
/// `Act(PROLIFERATED)`.
pub const DESIGNATE_PROLIFERATED: u8 = 33;
/// `DESIGNATE seat, DESIGNATE_ACT, v`: the seat did the act whose `act_kind` is the low 8 bits of `v`, with
/// the signed amount in the bits above (one below 0 is 0); the engine stages one `Act` with the amount in
/// `b`. Of an object in place of the seat it is that object's act, for the ability's controller. Nothing for a `v`
/// that is dead. Any act from kind 23 on is recorded with this id (CR 603.2).
pub const DESIGNATE_ACT: u8 = 35;
/// The acts of [`DESIGNATE_ACT`], each with the number of its `act_kind` (`gx-state`).
pub mod acts {
    /// The player rolled one or more dice (CR 706.1); the amount is the highest result.
    pub const ROLLED: u8 = 31;
    /// The player searched their library (CR 701.23a): the engine's own row, no program records it.
    pub const SEARCHED: u8 = 23;
    /// The player discovered (CR 701.57b); the amount is the number.
    pub const DISCOVERED: u8 = 24;
    /// The permanent evolved (CR 702.100b).
    pub const EVOLVED: u8 = 25;
    /// The player foraged (CR 701.61a): the engine's own row, as [`SEARCHED`].
    pub const FORAGED: u8 = 26;
    /// The player investigated (CR 701.16a).
    pub const INVESTIGATED: u8 = 27;
    /// The player won a clash (CR 701.30d).
    pub const WON_CLASH: u8 = 28;
    /// The player gave a gift (CR 702.174c).
    pub const GAVE_GIFT: u8 = 29;
    /// The player chose their Ring-bearer (CR 701.54a).
    pub const CHOSE_BEARER: u8 = 30;
    /// The player collected evidence (CR 701.59a): the engine's own row, as [`SEARCHED`].
    pub const COLLECTED_EVIDENCE: u8 = 37;
    /// The player rolled to visit their Attractions (CR 701.52a); the amount is the result. The engine visits the
    /// Attractions as it records it.
    pub const ROLLED_TO_VISIT: u8 = 39;
    /// The permanent is an Attraction the instruction opened (CR 701.51c): the player is its controller, and
    /// nothing is recorded for a card that is not on the battlefield.
    pub const OPENED: u8 = 41;
    /// The player claimed the prize of an Attraction (CR 702.159b).
    pub const CLAIMED: u8 = 42;
}
/// `DESIGNATE seat, DESIGNATE_UNTAP_SKIP, v`: permanents don't untap during `seat`'s next untap step
/// (CR 502.3, 611.2a): `v` is the mask of their card types, with bit 15 for those of every player.
pub const DESIGNATE_UNTAP_SKIP: u8 = 30;

/// One kind of counter an effect has a spell on the stack enter with (CR 614.1c, 614.12): the
/// row of [`ENTERS_WITH`] that its writer (`DESIGNATE obj, code, n`) and its reader (the staging
/// of the move that puts the permanent onto the battlefield) both go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntersWith {
    /// The `DESIGNATE` id: `n` more such counters.
    pub code: u8,
    /// The link id on the spell, whose value is the sum over every such effect.
    pub link: u16,
    /// The counter kind (`gx_view::sba_cand::counter`).
    pub counter: u8,
    /// The kind in its place on what enters as a creature (CR 702.44a).
    pub creature: u8,
}

/// `DESIGNATE obj, DESIGNATE_ENTERS_WHEN, f`: the counters staged next for `obj`, the object a move of
/// the open batch puts onto the battlefield, are on it only if it passes the routine's filter constant
/// `f` as it enters (CR 614.1c, 614.12); with [`ENTERS_WHEN_TAPPED`] it also enters tapped then.
pub const DESIGNATE_ENTERS_WHEN: u8 = 31;

/// The bit of the `DESIGNATE` id beside [`DESIGNATE_ENTERS_WHEN`]: "it enters tapped" (CR 614.1d).
pub const ENTERS_WHEN_TAPPED: u16 = 0x100;

/// `DESIGNATE obj, DESIGNATE_ABOUT_TO, rK`: the permanent `obj` is about to do the keyword action whose replacement
/// qualifier `rK` holds, with a number of cards above its low byte. `rK` becomes 0 where an effect has something
/// else done in its place, which is then done (CR 614.1a, 614.6).
pub const DESIGNATE_ABOUT_TO: u8 = 37;
/// `DESIGNATE obj, DESIGNATE_KEEP_CHOICE | kind << 8, value`: the permanent `obj` keeps `value` as
/// what it chose of [`kind`](crate::chosen::kind), in place of what it kept before (CR 607.2d); one
/// that has left the battlefield keeps nothing (CR 400.7).
pub const DESIGNATE_KEEP_CHOICE: u8 = 38;
/// `DESIGNATE obj, DESIGNATE_PAIR, partner`: the creature `obj` is paired with the creature `partner`,
/// if each is still an unpaired creature that the ability's controller controls on the battlefield; else
/// nothing happens (CR 702.95b to 702.95d). The value is an object.
pub const DESIGNATE_PAIR: u8 = 32;

/// `DESIGNATE obj, DESIGNATE_ATTACH_TO_PLAYER, seat`: the permanent `obj` is attached to the player
/// `seat`, if it can enchant them and does not already; else nothing happens (CR 701.3a, 701.3b, 303.4j).
pub const DESIGNATE_ATTACH_TO_PLAYER: u8 = 36;

/// The link id of a pair (`gx-core::marks::link::PAIRED`): one row, whose owner is one of the two
/// creatures and whose value is the tag of the other (CR 702.95b).
pub const PAIR_LINK: u16 = 0x7FA8;

/// The link id of the mark on a creature that attacked in a player's last finished turn
/// (`gx-core::marks::link::LAST_ATTACKS`; CR 508.1): the seats of those players, one bit each.
pub const LAST_ATTACKS_LINK: u16 = 0x7FC0;

/// The link id of the mark on a permanent that has dealt damage since it became the object it is
/// (`gx-core::marks::link::HAS_DEALT`; CR 120.2a, 400.7): the [`has_dealt`] bits.
pub const HAS_DEALT_LINK: u16 = 0x7FC3;

/// The link id of the mark on a token that says which object's ability created it
/// (`gx-core::marks::link::CREATED_WITH`; CR 607.2c): that object's tag.
pub const CREATED_WITH_LINK: u16 = 0x7FC4;

/// The link id of a card exiled to craft a permanent (CR 702.167c): what the permanent was crafted with, whichever
/// ability asks and wherever it has it from. The highest card link, which no text is given.
pub const CRAFTED_WITH_LINK: u8 = 0xFF;

/// The bits of a [`HAS_DEALT_LINK`] row.
pub mod has_dealt {
    /// It has dealt damage.
    pub const ANY: u16 = 1;
    /// It has dealt combat damage (CR 510.2).
    pub const COMBAT: u16 = 2;
}

/// The kinds an effect may add to a spell: +1/+1, loyalty, and the counters of a given sunburst
/// (charge, or +1/+1 on a creature; CR 702.44a). A further kind is a row.
pub const ENTERS_WITH: [EntersWith; 5] = [
    EntersWith {
        code: 27,
        link: 0x7FB2,
        counter: 1,
        creature: 1,
    },
    EntersWith {
        code: 28,
        link: 0x7FB3,
        counter: 3,
        creature: 3,
    },
    EntersWith {
        code: 29,
        link: 0x7FB4,
        counter: 12,
        creature: 1,
    },
    // A finality counter (CR 122.1h), given by the permission the spell was cast by.
    EntersWith {
        code: 34,
        link: 0x7FBB,
        counter: 8,
        creature: 8,
    },
    // +1/+1 counters under a condition that is asked as it enters ([`under`]; CR 702.54a).
    EntersWith {
        code: 39,
        link: under::LINK,
        counter: 1,
        creature: 1,
    },
];

/// The number of the [`ENTERS_WITH`] row whose counters stand under a condition: how many in its low
/// byte, the condition above ([`tally::ANY_OPPONENT`](crate::spell::tally::ANY_OPPONENT) as bit 15, the fixed
/// tally below it): "if some opponent has one or more of that tally this turn" (CR 614.1c, 614.12).
pub mod under {
    use crate::spell::tally::ANY_OPPONENT;

    /// The link id on the spell.
    pub const LINK: u16 = 0x7FC7;
    /// Bit 15: the opponents' tally. Without it, the controller's own.
    const OPPONENT: u16 = 1 << 15;

    /// The number for `n` counters under one or more of the tally `id`; `None` for what it can't hold.
    pub const fn pack(n: u8, id: u16) -> Option<u16> {
        let (tally, whose) = (id & !ANY_OPPONENT, id & ANY_OPPONENT);
        if n == 0 || tally > 0x7F {
            return None;
        }
        let bit = if whose != 0 { OPPONENT } else { 0 };
        Some(n as u16 | tally << 8 | bit)
    }

    /// How many counters, and the tally with its flag.
    pub const fn parts(v: u16) -> (u16, u16) {
        let whose = if v & OPPONENT != 0 { ANY_OPPONENT } else { 0 };
        (v & 0xFF, v >> 8 & 0x7F | whose)
    }

    /// `more` counters added to those of `had`; `None` past 255, or under another condition.
    pub const fn add(had: u16, more: u16) -> Option<u16> {
        let sum = (had & 0xFF) + (more & 0xFF);
        if had != 0 && had >> 8 != more >> 8 || sum > 0xFF {
            return None;
        }
        Some(more & 0xFF00 | sum)
    }
}

/// The link id on a spell whose permanent enters tapped because of how it was cast (CR 614.1d); the
/// value is 1.
pub const ENTERS_TAPPED_LINK: u16 = 0x7FBC;

/// The link id of the [`ENTERS_WITH`] row that the `DESIGNATE` id `id` writes.
pub fn given_link(id: u16) -> Option<u16> {
    let k = ENTERS_WITH.iter().find(|k| u16::from(k.code) == id)?;
    Some(k.link)
}

/// The bits of [`Entry::flags`].
pub mod flags {
    /// It enters tapped (CR 614.1d).
    pub const TAPPED: u8 = 1;
    /// Counter pair 0's amount is the entering spell's X (CR 107.3m).
    pub const X0: u8 = 2;
    /// Counter pair 1's amount is the entering spell's X.
    pub const X1: u8 = 4;
    /// It enters tapped when both of the entry's conditions hold (CR
    /// 614.1c, 614.12), read as the permanent would enter.
    pub const TAPPED_IF: u8 = 8;
    /// It enters under the control of an opponent of its controller's choice (CR 614.1c, 616.1b).
    pub const UNDER: u8 = 16;
    /// Counter pair 0 stands under the test of pair 1 too ("if you control five lands, it enters with two
    /// +1/+1 counters and a lifelink counter"), or under `conds[0]` when that is one ("if it was kicked with its B
    /// kicker, ...": [`Entry::pair_if`](super::Entry::pair_if)).
    pub const PAIR0_IF: u8 = 32;
    /// Its echo is due whenever it comes under a player's control (CR
    /// 702.30a): entering and a control change write the "echo due" mark
    /// (`gx_core::act::echo`) that `cond::ECHO` reads.
    pub const ECHO: u8 = 64;
    /// As it enters, after choosing an opponent, its controller looks at that
    /// opponent's hand before its other entry choice (CR 701.20e, 402.3, 614.1c).
    pub const LOOK_AT_HAND: u8 = 128;
}

/// What a permanent has besides as it enters: an effect on it, for as long as it is there (CR 614.1c, 611.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct With {
    /// The routine that the effect's parts stand in.
    pub routine: u16,
    /// The part it starts at.
    pub part: u8,
    /// It ends as the turn does.
    pub until_end_of_turn: bool,
}

/// One face's entry: what its own replacement effects change as it enters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// [`flags`] bits; 0 for none.
    pub flags: u8,
    /// The kinds of value its controller chooses as it enters
    /// ([`crate::chosen::kind`]; CR 614.1c, 614.12), in the order they are
    /// asked; 0 for none. Every ability that reads "the chosen" value reads
    /// the mark of its kind (CR 607.2).
    pub choose: [u8; 2],
    /// Up to two (counter id, amount) pairs it enters with (CR 122.6);
    /// the amount is ignored when the pair's X flag is set.
    pub counters: [(u8, u8); 2],
    /// The two tests [`flags::TAPPED_IF`] reads, both of which must hold
    /// ([`Cond::NONE`] holds): "unless you control A or B" is "no A and no
    /// B". Both [`Cond::NONE`] when the flag is clear.
    pub conds: [Cond; 2],
    /// The two sizes it may enter as (CR 208.2b, 614.12a): its controller
    /// chooses one as it enters, and the size it chose is its base power and
    /// toughness. Both [`None`] for an entry with no size choice.
    pub sizes: [Option<(i16, i16)>; 2],
    /// Riot (CR 702.136a): as it enters, its controller chooses an additional
    /// +1/+1 counter or haste. The choice is asked before the replacements
    /// that modify its counters apply (CR 614.12, 616.1), written as
    /// `gx_core::chosen`'s riot mark; the haste is a built-in layer-6 effect
    /// that the mark carries (`gx_view::ce::riot`), not an ability.
    pub riot: bool,
    /// Unleash (CR 702.98a): as it enters, its controller chooses whether it
    /// enters with an additional +1/+1 counter (the answer 0 takes it), written
    /// as `gx_core::chosen`'s unleash mark; the mark stays on the permanent and
    /// its block check reads it (`gx_core::control::combat::block`).
    pub unleash: bool,
    /// Devour N (CR 702.82a): as it enters, its controller picks any number of
    /// the creatures they control to sacrifice, and it enters with N +1/+1
    /// counters for each; 0 for no devour. The pick is one list, asked before
    /// phase 1 like riot's (CR 614.12a); the count is kept as
    /// `gx_core::chosen`'s devour mark (CR 702.82b). Every flag bit is taken,
    /// so it is a field of its own.
    pub devour: u8,
    /// Amplify N (CR 702.38a): as it enters, its controller picks any number of
    /// the cards in their hand that share a creature type with it and reveals
    /// them, and it enters with N +1/+1 counters for each; 0 for no amplify.
    pub amplify: u8,
    /// Tribute N (CR 702.104a): as it enters, its controller chooses an
    /// opponent, who may put N additional +1/+1 counters on it; 0 for no
    /// tribute. Asked before phase 1 like unleash's (CR 614.12a); the answer
    /// is kept as `gx_core::chosen`'s tribute mark (CR 702.104b).
    pub tribute: u8,
    /// Counter pair 1 is added only when this test holds, read as the
    /// permanent would enter, before it is on the battlefield ("if it was
    /// kicked, it enters with two +1/+1 counters", CR 702.33d; "if you
    /// attacked this turn", CR 508.1; CR 614.1c, 614.12, 608.2c).
    /// [`Cond::NONE`] for an unconditional pair 1. [`Entry::gives`] and a gated [`Entry::either`] stand
    /// under the same test.
    pub pair1_if: Cond,
    /// The keyword it enters with when that test holds ("and with flying", CR 614.1c, 702.33d): its
    /// bit number in the keyword word plus 1, 0 for none.
    pub gives: u8,
    /// The ability it enters with (CR 614.1c, 702.33d, 702.138c), under the test of pair 0 if that has one, else under
    /// that of pair 1; of an entry that may copy, what it has if it does.
    pub with: Option<With>,
    /// It enters with counters of kinds its controller chooses (CR 614.1c, 614.12a).
    pub either: Either,
    /// What its controller may pay as it enters, and what hangs on it.
    pub price: Price,
    /// With a choice of a colour: the colour it may not choose ("choose a
    /// colour other than black", CR 105.1, 614.1c), as a colour index 0 to 4
    /// in W U B R G order plus 1; 0 for a choice of any colour. The other colours keep their
    /// option numbers, so a recorded choice means the same colour either way.
    pub except: u8,
    /// Choice restriction or option count for `choose[1]` (`0` for none).
    pub except_also: u8,
    /// It enters prepared (CR 723.3a, 614.1c): the move that puts it onto the
    /// battlefield also designates it prepared and makes the copy of its
    /// prepare spell (`gx_core::exec::prepare`'s rows), so there is no moment
    /// in which it is not.
    pub prepared: bool,
    /// A token face whose making effect says "tapped" (CR 111.3, 614.1d):
    /// `CREATE_TOKEN` puts it onto the battlefield tapped. Not one of the
    /// face's own entry modifiers, so a copy of the token does not have it:
    /// tapped is a status, not a copiable value (CR 707.2, 110.5).
    pub made_tapped: bool,
    /// It may enter as a copy (CR 614.1c, 707.2): a [`cond::COUNT`] row whose filter names the
    /// permanents it may copy and whose `value` is 1 when it enters tapped (CR 614.1d); else
    /// [`cond::NONE`].
    pub copy: Cond,
    /// The day and night keyword this face carries ([`bound`]; CR 702.145a).
    /// A daybound card enters transformed at night (CR 702.145b, 614.1c), and
    /// a bound face is turned over only by the day and night rules
    /// (`gx_core::control::daynight`).
    pub bound: u8,
    /// It says what happens as the permanent is turned face up (CR 708.11), and not as it transforms: the
    /// two kinds of entry that `Program::turn_entry` gives.
    pub up: bool,
    /// Copiable entry choices (CR 614.1c, 613.2a, 707.2, 708.11): up to three
    /// `CopyExcept` template ids (`Program::copy_except`), 0 for none.
    pub becomes: [u16; 3],
    /// Whether [`Self::becomes`] is picked by an uncalled coin flip (index 0
    /// heads, index 1 tails; CR 705.2) instead of its controller's choice.
    pub becomes_coin: bool,
}

impl Default for Entry {
    fn default() -> Self {
        Self::NONE
    }
}

impl Entry {
    /// Whether its controller pays any amount of life as it enters ([`crate::chosen::LIFE`]; CR 119.4, 614.1c).
    pub fn any_life(&self) -> bool {
        use crate::chosen::{LIFE, kind::NUMBER};
        (self.choose.iter().zip([self.except, self.except_also]))
            .any(|(&k, of)| k == NUMBER && of.checked_sub(1) == Some(LIFE))
    }

    /// Nothing changes as it enters.
    pub const NONE: Entry = Entry {
        flags: 0,
        choose: [0; 2],
        counters: [(0, 0); 2],
        conds: [Cond::NONE; 2],
        sizes: [None; 2],
        riot: false,
        unleash: false,
        devour: 0,
        amplify: 0,
        tribute: 0,
        pair1_if: Cond::NONE,
        gives: 0,
        with: None,
        either: Either::NONE,
        price: Price::NONE,
        except: 0,
        except_also: 0,
        prepared: false,
        made_tapped: false,
        copy: Cond::NONE,
        bound: bound::NONE,
        up: false,
        becomes: [0; 3],
        becomes_coin: false,
    };

    /// Whether anything changes as it enters.
    pub const fn any(&self) -> bool {
        let [(_, a), (_, b)] = self.counters;
        self.flags != 0
            || self.choose[0] != 0
            || a != 0
            || b != 0
            || self.sizes[0].is_some()
            || self.counted().is_some()
            || self.counted_too().is_some()
            || self.riot
            || self.price.asked()
            || self.unleash
            || self.devour != 0
            || self.amplify != 0
            || self.tribute != 0
            || self.either.kinds[0] != 0
            || self.with.is_some()
            || self.prepared
            || self.made_tapped
            || self.bound != bound::NONE
            || self.copy.kind != cond::NONE
            || self.becomes[0] != 0
    }

    /// The test that counter pair `i` is under; [`Cond::NONE`] for none.
    pub const fn pair_if(&self, i: usize) -> &Cond {
        if i != 0 {
            &self.pair1_if
        } else if self.flags & flags::PAIR0_IF == 0 {
            &Cond::NONE
        } else if self.conds[0].kind != cond::NONE {
            &self.conds[0]
        } else {
            &self.pair1_if
        }
    }

    /// The test that the ability it enters with ([`Entry::with`]) is under.
    pub const fn with_if(&self) -> &Cond {
        self.pair_if(if self.flags & flags::PAIR0_IF == 0 {
            1
        } else {
            0
        })
    }

    /// The permanents it may copy as it enters, and whether it enters tapped; `None` if none.
    pub const fn copies(&self) -> Option<(&Cond, bool)> {
        if self.copy.kind == cond::NONE {
            None
        } else {
            Some((&self.copy, self.copy.value & copy::TAPPED != 0))
        }
    }

    /// The entry without its "may enter as a copy" and the counters that go with that.
    pub const fn uncopied(mut self) -> Self {
        if self.copied_with() {
            self.counters = [(0, 0); 2];
            self.flags &= !(flags::X0 | flags::X1 | flags::PAIR0_IF);
            self.conds = [Cond::NONE; 2];
            self.pair1_if = Cond::NONE;
        }
        if self.copy.kind != cond::NONE {
            self.with = None;
        }
        self.copy = Cond::NONE;
        self
    }

    /// Whether its counters are the copy's ([`copy::WITH`]).
    const fn copied_with(&self) -> bool {
        self.copy.kind != cond::NONE && self.copy.value & copy::WITH != 0
    }

    /// Counter pair `i` that it enters with only as a copy, `x` standing for the X flag's amount, and the
    /// test it is under (CR 614.1c, 614.12): of the object as it enters, or with a `value` other than 0 of
    /// the permanent it copies. A test of kind [`cond::NONE`] always holds.
    pub fn copy_counter(&self, i: usize, x: u8) -> Option<(u8, u8, &Cond)> {
        let (id, n) = *self.counters.get(i).filter(|_| self.copied_with())?;
        let (bit, test) = if i == 0 {
            (flags::X0, &self.conds[0])
        } else {
            (flags::X1, &self.pair1_if)
        };
        let n = of_x(self.flags & bit != 0, n, x);
        (n != 0).then_some((id, n, test))
    }

    /// The test that the keywords of its copy are under ([`copy::TESTED`]).
    pub const fn copy_tested(&self) -> Option<&Cond> {
        if self.copied_with() && self.copy.value & copy::TESTED != 0 {
            Some(&self.conds[0])
        } else {
            None
        }
    }

    /// The template of its copy's exceptions (`0`: none), and whether it is a copy only until end of
    /// turn (CR 707.9a, 707.9b, 611.2a).
    pub const fn copy_extras(&self) -> (u16, bool) {
        (
            self.copy.value as u16 >> copy::TEMPLATE & crate::copy::MAX_TEMPLATES,
            self.copy.value & copy::UNTIL_END_OF_TURN != 0,
        )
    }

    /// What its devour sacrifices, a [`cond::COUNT`] row for its filter; `None` for creatures (CR 702.82a, 702.82c).
    /// It is `conds[0]`, which an entry that is tapped if they hold has no room for beside a devour.
    pub const fn devours(&self) -> Option<&Cond> {
        let free = self.flags & flags::TAPPED_IF == 0;
        if self.devour != 0 && free && self.conds[0].kind == cond::COUNT {
            Some(&self.conds[0])
        } else {
            None
        }
    }

    /// The test counter pair 0's amount counts (CR 122.6, 614.1c): the
    /// objects passing its filter, counted as the permanent enters; `None`
    /// for a pair with a fixed or X amount. See the module doc for why this
    /// is `conds[1]` while [`flags::TAPPED_IF`] is clear.
    pub const fn counted(&self) -> Option<&Cond> {
        if self.flags & flags::TAPPED_IF == 0 && self.conds[1].kind == cond::COUNT {
            Some(&self.conds[1])
        } else {
            None
        }
    }

    /// The test counter pair 1's amount counts, as [`Self::counted`] is pair 0's: `conds[0]`, while no
    /// devour ([`Self::devours`]) and no copy ([`Self::copy_counter`]) has it.
    pub const fn counted_too(&self) -> Option<&Cond> {
        let free = self.flags & flags::TAPPED_IF == 0 && self.devour == 0 && !self.copied_with();
        if free && self.counters[1].0 != 0 && self.conds[0].kind == cond::COUNT {
            Some(&self.conds[0])
        } else {
            None
        }
    }

    /// Whether it offers a choice of power and toughness (CR 208.2b,
    /// 614.12a): its controller picks one of the listed sizes as it enters.
    pub const fn chooses_size(&self) -> bool {
        self.sizes[0].is_some() && self.sizes[1].is_some()
    }

    /// Whether it becomes one of two or three copiable options as it enters or
    /// turns face up (CR 614.1c, 613.2a, 707.2, 708.11).
    pub const fn chooses_becomes(&self) -> bool {
        self.becomes[0] != 0 && self.becomes[1] != 0
    }

    /// Counter pair `i`'s id and amount, `x` standing for the X flag's
    /// amount, or the pair's own number less `x` when it has one (CR 107.1b); `None` for an empty pair, a counted pair 0 ([`Self::counted`])
    /// or `i` past 1.
    pub fn counter(&self, i: usize, x: u8) -> Option<(u8, u8)> {
        let (id, n) = *self.counters.get(i).filter(|_| !self.copied_with())?;
        // A counted pair 0 has no fixed amount: the engine counts it.
        if i == 0 && self.counted().is_some() {
            return None;
        }
        let bit = if i == 0 { flags::X0 } else { flags::X1 };
        let n = of_x(self.flags & bit != 0, n, x);
        (n != 0).then_some((id, n))
    }
}

/// The amount of a counter pair of number `n`: `x` for one that is of X (`of`), or `n` less `x` if it has a
/// number too (CR 107.1b), else `n`.
const fn of_x(of: bool, n: u8, x: u8) -> u8 {
    match (of, n) {
        (true, 0) => x,
        (true, n) => n.saturating_sub(x),
        (false, n) => n,
    }
}

/// "As it enters, you may pay this" (CR 614.1c, 614.12a, 118.12): one part of a cost, and what hangs on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    /// The part, a kind of [`crate::part`]; kind 0 for no price. The number 0 is any number of objects.
    pub part: Leg,
    /// What hangs on it, a [`price`] constant.
    pub then: u8,
    /// The +1/+1 counters of [`price::COUNTERS`] and [`price::EACH`].
    pub n: u8,
    /// A permanent its controller controls that passes the part's filter is as good as the payment.
    pub or_control: bool,
    /// It is no choice: who can pay it does (CR 118.12).
    pub must: bool,
}

/// What hangs on a [`Price`].
pub mod price {
    /// Unpaid, it enters tapped (CR 614.1d).
    pub const TAPPED: u8 = 0;
    /// Unpaid, it goes to its owner's graveyard instead (CR 614.1a).
    pub const BURIED: u8 = 1;
    /// Paid, it enters with `n` more +1/+1 counters (CR 122.6).
    pub const COUNTERS: u8 = 2;
    /// It enters with `n` more +1/+1 counters for each object paid.
    pub const EACH: u8 = 3;
}

impl Price {
    /// No price.
    pub const NONE: Self = Self {
        part: Leg {
            kind: 0,
            n: 0,
            filter: crate::filter::Filter::ANY,
        },
        then: price::TAPPED,
        n: 0,
        or_control: false,
        must: false,
    };

    /// Whether there is a price.
    pub const fn asked(&self) -> bool {
        self.part.kind != 0
    }

    /// The life it is, 0 for a price in objects (CR 119.4).
    pub const fn life(&self) -> u16 {
        if self.part.kind == crate::part::LIFE {
            self.part.n
        } else {
            0
        }
    }

    /// Whether it earns counters.
    pub const fn earns(&self) -> bool {
        self.asked() && matches!(self.then, price::COUNTERS | price::EACH)
    }
}

/// "It enters with your choice of a flying counter or a first strike counter" (CR 614.1c, 614.12a):
/// two or three kinds of counter, of which it gets one counter each of the one its controller names, or
/// of all but the one they name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Either {
    /// The counter ids in the order the card lists them, 0 for none.
    pub kinds: [u8; 3],
    /// The answer names the kind it goes without ("two different counters from among" three).
    pub all_but: bool,
    /// Only when [`Entry::pair1_if`] holds as it enters ("this escapes with", CR 702.138c): one card has
    /// one test for its counters, so the entry holds no second one (`tests/entry_size.rs`).
    pub gated: bool,
}

impl Either {
    /// No choice of counters.
    pub const NONE: Self = Self {
        kinds: [0; 3],
        all_but: false,
        gated: false,
    };
}

/// The bits of [`Grant::flags`].
///
/// A chosen-type grant names no subtype of its own: it matches the creature
/// type the granter chose as it entered (`CHOSEN_TYPE`; CR 607.2, 205.3m),
/// which only a mark on the granter's object holds.
pub mod grant_flags {
    /// The grant's filter is "of the creature type this permanent chose"
    /// (CR 614.1c, 607.2, 205.3m), not a fixed subtype: the entering object's
    /// subtypes must hold the granter's chosen-type mark
    /// (`gx_core::chosen::chosen_type`), and a granter with no choice made
    /// grants nothing.
    pub const CHOSEN_TYPE: u8 = 1;
    /// The grant gives the entering object riot (CR 702.136a, 614.1c): the
    /// controller chooses a +1/+1 counter or haste as it enters. The grant's
    /// counter is the +1/+1 counter that choice may drop.
    pub const RIOT: u8 = 2;
    /// The grant gives the entering object unleash (CR 702.98a), as
    /// [`RIOT`] gives riot. Its second ability, the bar on blocking, is a combat
    /// check of the granter's face, not read from the entering object.
    pub const UNLEASH: u8 = 4;
    /// The grant gives an entering Saga read ahead (CR 702.155a): its
    /// controller chooses the chapter it enters at. It adds no counter of its
    /// own; the Saga's lore counter is raised to the answer.
    pub const READ_AHEAD: u8 = 8;
    /// Only a card entering matches, never a token (CR 111.1, 614.12).
    pub const NONTOKEN: u8 = 16;
    /// The grant adds as many counters as the granter's toughness (CR 614.1c,
    /// 208.1): "a number of additional +1/+1 counters equal to its toughness",
    /// read once before the batch is written (CR 614.12). `n` is 1.
    pub const GRANTER_TOUGHNESS: u8 = 32;
    /// The grant adds as many counters as the granter has of the kind it adds
    /// (CR 614.1c, 122.1), read once before the batch is written (CR 614.12).
    /// `n` is 1.
    pub const GRANTER_COUNTERS: u8 = 64;
    /// The grant adds `n` for each point of a this-turn tally of its granter's
    /// controller (CR 614.1c, 500.4), read once before the batch is written
    /// (CR 614.12). [`Grant::per_types`] holds the tally id
    /// (`gx_prog::spell::tally`): with `ANY_OPPONENT` the tally is 1 when some
    /// opponent still in the game has at least one point of it, else 0
    /// ("as long as an opponent lost life this turn", CR 102.2, 119.3). No
    /// permanent is counted, so the grant is not [`Grant::per`].
    pub const TALLY: u8 = 128;
    /// The bits that make a grant's amount a read of its granter or of a tally,
    /// taken once before the batch.
    pub const GRANTER_AMOUNT: u8 = GRANTER_TOUGHNESS | GRANTER_COUNTERS | TALLY;
    /// The bits that make a grant an "as it enters" choice, not counters.
    pub const CHOICE: u8 = RIOT | UNLEASH | READ_AHEAD;
}

/// A permanent's replacement on how *other* objects its controller will control
/// enter (CR 614.1c): one whose printed types meet `types_any` (0: any) and
/// that has subtype `subtype` (0: any) — or, with
/// [`grant_flags::CHOSEN_TYPE`], the creature type the granter chose (CR 607.2)
/// — enters with `n` counters of kind `counter`, or, when `per_types` or
/// `per_subtype` is non-zero, `n` for each phased-in permanent its controller
/// controls that meets them (counted before the batch, so neither the entering
/// objects nor anything entering with them counts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    /// Card-type mask the entering object's printed face must intersect (0: any).
    pub types_any: u16,
    /// Subtype id the entering object's printed face must have (0: any);
    /// ignored when [`grant_flags::CHOSEN_TYPE`] is set. With bit 15 it is no
    /// subtype but the face's filter row the entering object passes as it would
    /// exist on the battlefield ([`Self::row`]; `types_any` is 0 then).
    pub subtype: u16,
    /// Object counter kind id (`gx_view::sba_cand::counter`).
    pub counter: u8,
    /// Counters per entering object (fixed), or per counted permanent when [`Self::per`].
    pub n: u8,
    /// Card-type mask a counted permanent's layer types must intersect (0: any).
    pub per_types: u16,
    /// Subtype id a counted permanent must have (0: any).
    pub per_subtype: u16,
    /// [`grant_flags`] bits; 0 for a grant that names its subtype.
    pub flags: u8,
    /// An amount that an entry of its own counts too ([`counted`]), of which there are [`Self::n`]
    /// each: over the granter's controller and with the granter as the source, once before the
    /// batch is written (CR 614.12). [`Cond::NONE`] for none.
    pub by: Cond,
    /// What the object is besides as it enters ("as a Mutant in addition to its other types"; CR 614.1c,
    /// 614.12): the effect of this routine that starts at this part. Such a grant gives no counters.
    pub becomes: Option<(u16, u8)>,
}

impl Default for Grant {
    fn default() -> Self {
        Self::NONE
    }
}

impl Grant {
    /// No grant: no entering object, no counters.
    pub const NONE: Grant = Grant {
        types_any: 0,
        subtype: 0,
        counter: 0,
        n: 0,
        per_types: 0,
        per_subtype: 0,
        flags: 0,
        by: Cond::NONE,
        becomes: None,
    };

    /// Whether the grant scales by a battlefield count (`per_types` or `per_subtype` non-zero).
    pub const fn per(&self) -> bool {
        self.flags & grant_flags::TALLY == 0 && (self.per_types != 0 || self.per_subtype != 0)
    }

    /// The filter row (`Program::repl_filter`) that says which objects it reaches, for what a
    /// type and a subtype can't (CR 614.1c, 614.12).
    pub const fn row(&self) -> Option<u16> {
        crate::repl::program::row(self.subtype)
    }

    /// Its counted amount ([`Self::by`]).
    pub const fn counted(&self) -> Option<&Cond> {
        if self.by.kind == Cond::NONE.kind {
            None
        } else {
            Some(&self.by)
        }
    }

    /// Whether its subtype is the granter's chosen creature type (CR 607.2),
    /// not [`Self::subtype`].
    pub const fn reads_chosen_type(&self) -> bool {
        self.flags & grant_flags::CHOSEN_TYPE != 0
    }
}
