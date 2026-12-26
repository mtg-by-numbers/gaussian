//! `gx-prog::enter`: how a face's permanent enters the battlefield (CR
//! 614.1c, 614.1d, 614.12), as the entering path reads it
//! (`gx_view::ce::part::Program::entry`).
//!
//! An [`Entry`] is the face's own entry modifiers: it enters tapped
//! ([`flags::TAPPED`]) and with up to two kinds of counters, each a fixed
//! amount or the X its spell was cast with ([`flags::X0`], [`flags::X1`];
//! CR 107.3m). A counter pair with amount 0 and no X flag is none. With
//! [`flags::TAPPED_IF`] it enters tapped when both [`Entry::conds`] hold
//! ("enters tapped unless you control ...", CR 614.1c, 614.12). With
//! [`flags::CHOOSE_TYPE`] or [`flags::CHOOSE_COLOUR`] its controller chooses
//! a creature type (CR 205.3m) or a colour (CR 105.1) as it enters
//! (CR 614.1c, 614.12), written as a mark on the object the move makes
//! (`gx_core::chosen`); [`flags::CHOOSE_WORD`] chooses between two words with
//! no rules meaning (CR 614.12b, 607.2f) and marks the index it chose.
//!
//! A counted entry ([`Entry::counted`]; "enters with a +1/+1 counter for each
//! Zombie card in your graveyard", CR 122.6, 614.1c) has counter pair 0's
//! amount counted as it enters: the number of objects passing
//! `conds[1].filter` (a [`cond::COUNT`] test whose filter names its zone),
//! read before the batch is written (CR 614.12); with `conds[1].cmp` of
//! [`counted::MAX_POWER`] the amount is the greatest power among them. Every flag bit is taken, so
//! the mark is `conds[1]` itself: it is a count test only while
//! [`flags::TAPPED_IF`] is clear (when that flag is set `conds` are its two
//! tests), and an entry that is both refuses at compile time.
//!
//! A conditional pair ([`Entry::pair1_if`]; "if it was kicked, it enters with
//! two +1/+1 counters", CR 702.33d, 608.2c) is always pair 1: the entering
//! path adds it only when its test holds as the permanent would enter.

use crate::spell::{Cond, cond};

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
    /// The damage dealt this turn to the living opponents of the entering
    /// permanent's controller, added up, 0 for none (CR 702.54b, 614.1c).
    pub const OPP_DAMAGE: u8 = 4;
    /// The creatures that convoked the entering permanent's spell, times the
    /// factor in `conds[1].value` (CR 702.51c, 614.1c). A permanent not cast reads 0.
    pub const CONVOKED: u8 = 5;
    /// A this-turn tally of the entering permanent's controller
    /// (`gx_prog::spell::tally` id in `conds[1].value`, CR 614.1c, 614.12).
    pub const TALLY: u8 = 6;
    /// Every counted-amount kind, with its name: the registry `tests/id_registry.rs` checks.
    pub const ALL: &[(u8, &str)] = &[
        (COUNT, "COUNT"),
        (MAX_POWER, "MAX_POWER"),
        (MANA_SPENT, "MANA_SPENT"),
        (KICKS, "KICKS"),
        (OPP_DAMAGE, "OPP_DAMAGE"),
        (CONVOKED, "CONVOKED"),
        (TALLY, "TALLY"),
    ];
}

/// The bits of a "may enter as a copy" row's `value` (CR 614.1d, 707.9a, 611.2a).
pub mod copy {
    /// It enters tapped when it is a copy.
    pub const TAPPED: i16 = 1;
    /// The copy has haste.
    pub const HASTE: i16 = 2;
    /// It is a copy only until end of turn.
    pub const UNTIL_END_OF_TURN: i16 = 4;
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
/// `seat` its controller (CR 701.44b); the engine stages `Act(EXPLORED)`.
pub const DESIGNATE_EXPLORED: u8 = 22;

/// `DESIGNATE seat, DESIGNATE_AMASSED, #0`: the seat amassed (CR 701.47b); the
/// engine stages `Act(AMASSED)`.
pub const DESIGNATE_AMASSED: u8 = 23;

/// `DESIGNATE obj, DESIGNATE_EXPLOITED, seat`: the resolving ability's source
/// exploited `obj`, the creature `seat` sacrifices in the same batch (CR
/// 702.110b); the engine stages `Act(EXPLOITED)`.
pub const DESIGNATE_EXPLOITED: u8 = 25;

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
    /// As it enters, its controller chooses a creature type (CR 614.1c,
    /// 614.12, 205.3m): the choice is a mark on the object the move makes
    /// (`gx_core::chosen::chosen_type`), which every ability that reads "the
    /// chosen type" reads (CR 607.2).
    pub const CHOOSE_TYPE: u8 = 16;
    /// As it enters, its controller chooses a colour (CR 614.1c, 614.12,
    /// 105.1), written as `gx_core::chosen::chosen_colour`.
    pub const CHOOSE_COLOUR: u8 = 32;
    /// Its echo is due whenever it comes under a player's control (CR
    /// 702.30a): entering and a control change write the "echo due" mark
    /// (`gx_core::act::echo`) that `cond::ECHO` reads.
    pub const ECHO: u8 = 64;
    /// As it enters, its controller chooses between two words with no rules
    /// meaning (CR 614.1c, 614.12b, 607.2f), written as
    /// `gx_core::chosen::chosen_word`: the index of the word it chose. The
    /// abilities anchored to a word (CR 607.2m) read it through
    /// [`cond::CHOSEN_WORD`](crate::spell::cond::CHOSEN_WORD).
    pub const CHOOSE_WORD: u8 = 128;
}

/// One face's entry: what its own replacement effects change as it enters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// [`flags`] bits; 0 for none.
    pub flags: u8,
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
    /// [`Cond::NONE`] for an unconditional pair 1.
    pub pair1_if: Cond,
    /// A reveal land (CR 614.1c, 614.12, 701.20a, 118.12): the test that its
    /// controller holds a card to reveal, read as it would enter.
    /// [`Cond::NONE`] for no reveal. With a card to reveal, its controller
    /// chooses whether to reveal one (every player sees it) or have it enter
    /// tapped; with none, it enters tapped and nothing is asked. A
    /// [`cond::LIFE`] test is no reveal but a price in life ([`Entry::price`]).
    pub reveal: Cond,
    /// With [`flags::CHOOSE_COLOUR`]: the colour it may not choose ("choose a
    /// colour other than black", CR 105.1, 614.1c), as a colour index 0 to 4
    /// in W U B R G order plus 1; 0 for a choice of any colour. Every flag bit
    /// is taken, so it is a field of its own. The other colours keep their
    /// option numbers, so a recorded choice means the same colour either way.
    pub except: u8,
    /// It enters prepared (CR 723.3a, 614.1c): the move that puts it onto the
    /// battlefield also designates it prepared and makes the copy of its
    /// prepare spell (`gx_core::exec::prepare`'s rows), so there is no moment
    /// in which it is not. Every flag bit is taken, so it is a field of its own.
    pub prepared: bool,
    /// A token face whose making effect says "tapped" (CR 111.3, 614.1d):
    /// `CREATE_TOKEN` puts it onto the battlefield tapped. Not one of the
    /// face's own entry modifiers, so a copy of the token does not have it:
    /// tapped is a status, not a copiable value (CR 707.2, 110.5).
    pub made_tapped: bool,
    /// It may enter as a copy (CR 614.1c, 707.2): a [`cond::COUNT`] row whose filter names the
    /// permanents it may copy and whose `value` is 1 when it enters tapped (CR 614.1d); else
    /// [`cond::NONE`]. Every flag bit is taken, so it is a field of its own.
    pub copy: Cond,
    /// The day and night keyword this face carries ([`bound`]; CR 702.145a).
    /// A daybound card enters transformed at night (CR 702.145b, 614.1c), and
    /// a bound face is turned over only by the day and night rules
    /// (`gx_core::control::daynight`). Every flag bit is taken, so it is a
    /// field of its own.
    pub bound: u8,
}

impl Default for Entry {
    fn default() -> Self {
        Self::NONE
    }
}

impl Entry {
    /// Nothing changes as it enters.
    pub const NONE: Entry = Entry {
        flags: 0,
        counters: [(0, 0); 2],
        conds: [Cond::NONE; 2],
        sizes: [None; 2],
        riot: false,
        unleash: false,
        devour: 0,
        amplify: 0,
        tribute: 0,
        pair1_if: Cond::NONE,
        reveal: Cond::NONE,
        except: 0,
        prepared: false,
        made_tapped: false,
        copy: Cond::NONE,
        bound: bound::NONE,
    };

    /// Whether anything changes as it enters.
    pub const fn any(&self) -> bool {
        let [(_, a), (_, b)] = self.counters;
        self.flags != 0
            || a != 0
            || b != 0
            || self.sizes[0].is_some()
            || self.counted().is_some()
            || self.riot
            || self.reveal.kind != cond::NONE
            || self.unleash
            || self.devour != 0
            || self.amplify != 0
            || self.tribute != 0
            || self.prepared
            || self.made_tapped
            || self.bound != bound::NONE
            || self.copy.kind != cond::NONE
    }

    /// The permanents it may copy as it enters, and whether it enters tapped; `None` if none.
    pub const fn copies(&self) -> Option<(&Cond, bool)> {
        if self.copy.kind == cond::NONE {
            None
        } else {
            Some((&self.copy, self.copy.value & copy::TAPPED != 0))
        }
    }

    /// Whether its copy has haste, and whether it is a copy only until end of turn (CR 707.9a).
    pub const fn copy_extras(&self) -> (bool, bool) {
        (
            self.copy.value & copy::HASTE != 0,
            self.copy.value & copy::UNTIL_END_OF_TURN != 0,
        )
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

    /// The life its controller may pay as it enters, or have it enter tapped
    /// (CR 614.1c, 614.12a, 119.4); 0 for none. Every flag bit is taken, so it
    /// is the [`cond::LIFE`] form of [`Entry::reveal`]: the player's life is
    /// at least `value`.
    pub const fn price(&self) -> u16 {
        if self.reveal.kind == cond::LIFE && self.reveal.value > 0 {
            self.reveal.value as u16
        } else {
            0
        }
    }

    /// Whether it offers a choice of power and toughness (CR 208.2b,
    /// 614.12a): its controller picks one of the listed sizes as it enters.
    pub const fn chooses_size(&self) -> bool {
        self.sizes[0].is_some() && self.sizes[1].is_some()
    }

    /// Counter pair `i`'s id and amount, `x` standing for the X flag's
    /// amount; `None` for an empty pair, a counted pair 0 ([`Self::counted`])
    /// or `i` past 1.
    pub fn counter(&self, i: usize, x: u8) -> Option<(u8, u8)> {
        let (id, n) = *self.counters.get(i)?;
        // A counted pair 0 has no fixed amount: the engine counts it.
        if i == 0 && self.counted().is_some() {
            return None;
        }
        let bit = if i == 0 { flags::X0 } else { flags::X1 };
        let n = if self.flags & bit != 0 { x } else { n };
        (n != 0).then_some((id, n))
    }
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
    /// ignored when [`grant_flags::CHOSEN_TYPE`] is set.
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
    };

    /// Whether the grant scales by a battlefield count (`per_types` or `per_subtype` non-zero).
    pub const fn per(&self) -> bool {
        self.flags & grant_flags::TALLY == 0 && (self.per_types != 0 || self.per_subtype != 0)
    }

    /// Whether its subtype is the granter's chosen creature type (CR 607.2),
    /// not [`Self::subtype`].
    pub const fn reads_chosen_type(&self) -> bool {
        self.flags & grant_flags::CHOSEN_TYPE != 0
    }
}
