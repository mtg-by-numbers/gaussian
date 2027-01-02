//! `gx-compile::filter::sites`: the one table of filter sites and the facts
//! each fills (issue 4382). A filter reads facts of the object it tests (a
//! counter count, the announced X, an earlier target, ...). The place that
//! tests it must fill each fact it reads; a fact it does not fill reads a
//! default, and the answer is silently wrong. So each site declares the facts
//! it fills, and [`compile_with`](super::compile_with) refuses, by the fact's
//! refusal name, a filter that reads any other.
//!
//! [`SITES`] is the declaration and [`Fact`] the guarded facts. The `fills`
//! constants of [`super::fills`] are the words the compiler enforces; each
//! row's `fills` must equal the bits of its declared facts, and the walk test
//! (`tests/filter_sites.rs`) compiles one filter per fact at every row and
//! needs a refusal exactly when the row does not declare the fact: filled or
//! refused, no third outcome.
//!
//! [`UNGUARDED`] lists the [`needs`] bits that carry no site check yet (the
//! compiler does not compare them with a site's fills); each moves into
//! [`Fact`] as the sites that read it declare it. A new `needs` bit must be
//! classed in one of the two, or the walk test fails.

use gx_prog::filter::needs;

use super::{Site, fills};

/// A fact the compiler checks against a site's fills: the filter reads it
/// only where the engine fills it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fact {
    /// The announced X (CR 107.3a).
    X,
    /// A value the game computes before the test (CR 608.2h).
    Operands,
    /// An earlier target of the same spell (CR 115.3).
    Targets,
    /// The seat the source's attack names (CR 506.2).
    Defending,
    /// The seat the triggering event names (CR 603.2).
    EventPlayer,
    /// A count of counters on the object, and the attachment state that shares
    /// its bit (CR 122.1, 700.9).
    Counters,
    /// The printed ability kinds and keyword families of the object's face
    /// (CR 702.29b, 702.51a).
    Printed,
    /// The object the source is attached to (CR 301.5, 303.4).
    Attached,
    /// The new object the source became in its public zone (CR 400.7e).
    SourceCard,
    /// The seats the source dealt combat damage this turn (CR 510.2).
    Mark,
    /// Whom the object attacks, by `defender_code` (CR 508.1b, 509.1h); only a
    /// combat read counts: the bit is shared with the this-turn history atoms.
    Defender,
    /// The source's entry choice, by `chosen::fill_cx` (CR 607.2).
    Chosen,
    /// The subtype cells, by `chars::candidate` at every site (CR 205.3).
    Subtypes,
    /// The commander mark, by `chars::candidate` at every site (CR 903.3).
    Commander,
}

impl Fact {
    /// Every guarded fact, in the order of the walk.
    pub const ALL: [Fact; 14] = [
        Fact::X,
        Fact::Operands,
        Fact::Targets,
        Fact::Defending,
        Fact::EventPlayer,
        Fact::Counters,
        Fact::Printed,
        Fact::Attached,
        Fact::SourceCard,
        Fact::Mark,
        Fact::Defender,
        Fact::Chosen,
        Fact::Subtypes,
        Fact::Commander,
    ];

    /// The [`needs`] bit a filter that reads this fact carries.
    pub const fn bit(self) -> u16 {
        match self {
            Fact::X => needs::X,
            Fact::Operands => needs::OPERANDS,
            Fact::Targets => needs::TARGETS,
            Fact::Defending => needs::DEFENDING,
            Fact::EventPlayer => needs::EVENT_PLAYER,
            Fact::Counters => needs::COUNTERS,
            Fact::Printed => needs::PRINTED,
            Fact::Attached => needs::ATTACHED,
            Fact::SourceCard => needs::SOURCE_CARD,
            Fact::Mark => needs::MARK,
            Fact::Defender => needs::DEFENDER,
            Fact::Chosen => needs::CHOSEN,
            Fact::Subtypes => needs::SUBTYPES,
            Fact::Commander => needs::COMMANDER,
        }
    }
}

/// The [`needs`] bits no filter of the IR can produce: the event group is a
/// routine's own loop set and the protector has no IR spelling (the walk test
/// compiles every shape). Listed so a new bit must be classed.
pub const UNGUARDED: u16 = needs::EVENT_GROUP | needs::PROTECTOR;

/// The first fact `f` reads that an object walk does not fill, by its name.
/// The walks are the counted reduction (`gx-core::control::cast::affinity`,
/// CR 601.2f) and a spell's target reduction (`target_match::passes`, CR
/// 601.2c): each tests the object's signature (types,
/// colours, keywords, controller, owner, tapped, attacking, blocking, token),
/// power, toughness, mana value, subtypes, commander mark and this-turn
/// history, with the caster as "you" and no source. "Another" holds for every
/// permanent, as the spell is not one (CR 601.2a). The list names what is
/// filled, so an atom added later refuses until the count fills it. `counters`: the walk counts those on the object
/// too, as that of another object's reduction does (`gx-core::control::cast::costmods::typed`, CR 122.1).
pub fn unfilled(f: &gx_prog::filter::Filter, counters: bool) -> Option<&'static str> {
    use gx_prog::filter::{atom, cmp};
    f.atoms.iter().take(f.atoms_n.into()).find_map(|a| {
        if a.cmp & cmp::OPND_MASK != 0 {
            return Some("a computed number");
        }
        Some(match a.kind {
            atom::POWER
            | atom::TOUGHNESS
            | atom::MANA_VALUE
            | atom::SUBTYPE
            | atom::SUBTYPE_IN
            | atom::SOURCE
            | atom::TYPE_ANY
            | atom::COMMANDER
            | atom::WAS_DEALT_DAMAGE_THIS_TURN
            | atom::ATTACKED_THIS_TURN
            | atom::DEALT_DAMAGE_THIS_TURN
            | atom::ACTIVATED_THIS_TURN => return None,
            atom::FACT if a.value == atom::fact::ENTERED => return None,
            atom::COUNTERS if counters => return None,
            atom::COUNTERS => "counters",
            atom::WORN => "attachment state",
            atom::ATTACHED | atom::ATTACHED_TO_SOURCE | atom::ATTACHED_TO_TARGET => "an attachment",
            atom::ATTACKING_SEAT
            | atom::ATTACKING_SEAT_OR_WALKER
            | atom::ATTACKING_EVENT_PLAYER
            | atom::ATTACKING_CHOSEN_PLAYER
            | atom::ATTACKED_CONTROLLER_THIS_COMBAT => "the attacked player",
            atom::UNBLOCKED => "unblocked attackers",
            atom::HAD_TO_ATTACK => "attackers that had to attack",
            atom::GOADED => "goaded creatures",
            atom::BLOCKED_BY_SOURCE | atom::BLOCKED_BY_TARGET => "blocking creatures",
            atom::BLOCKING_SOURCE | atom::BLOCKING_TARGET | atom::BLOCKING_EVENT_OBJECT => {
                "creatures blocking an object"
            }
            atom::CONVOKED_SOURCE => "convoking creatures",
            atom::CHOSEN_TYPE
            | atom::CHOSEN_COLOUR
            | atom::CHOSEN_PLAYER
            | atom::CHOSEN_QUALITY => "a chosen value",
            atom::DEALT_TO_CONTROLLER
            | atom::WAS_DEALT_DAMAGE_BY_SOURCE
            | atom::DEALT_DAMAGE_TO_EVENT_OBJECT
            | atom::DEALT_DAMAGE_TO_PLAYER => "damage by the source",
            atom::CREWED => "what crewed a permanent",
            atom::COUNTERS_PUT => "counters put this turn",
            atom::PAIRED => "paired creatures",
            atom::ATTACKED_LAST_TURN => "attackers of a last turn",
            atom::HAS_DEALT => "what has dealt damage",
            atom::DONE_THIS_TURN | atom::COMBAT_HISTORY => "what a creature did in combat",
            atom::STICKERED => "what has a sticker",
            atom::EXILED_WITH => "cards exiled with the source",
            atom::EVENT_OBJECT => "the event's object",
            atom::SEAT_OFFSET | atom::DEFENDING_PLAYER | atom::EVENT_PLAYER | atom::PROTECTOR => {
                "a named player"
            }
            atom::ALIKE
            | atom::TARGET_REF
            | atom::OWNER_TARGET_PLAYER
            | atom::CONTROLLER_TARGET_PLAYER => "a target",
            _ => "another fact",
        })
    })
}

/// The first fact `f` reads that the layer walk does not fill though it fills others of the same
/// bit, by its name. Of [`Fact::Defender`] the walk (`gx-view::chars::scope`) fills whom a member
/// attacks and what it blocks, and of [`Fact::Mark`] the counters put this turn (CR 122.6), so
/// each of these would read as false there (CR 509.1h, 506.7, 701.15b, 120.3a, 702.51c).
pub fn unwalked(f: &gx_prog::filter::Filter) -> Option<&'static str> {
    use gx_prog::filter::atom;
    [
        (atom::UNBLOCKED, "unblocked"),
        (atom::BLOCKED, "blocked"),
        (atom::HAD_TO_ATTACK, "had to attack"),
        (atom::GOADED, "goaded"),
        (atom::DEALT_TO_CONTROLLER, "damage history"),
        (atom::WAS_DEALT_DAMAGE_BY_SOURCE, "damage history"),
        (atom::DEALT_DAMAGE_TO_EVENT_OBJECT, "damage history"),
        (atom::DEALT_DAMAGE_TO_PLAYER, "damage history"),
        (atom::CREWED, "crewed or saddled"),
        (atom::COMBAT_HISTORY, "combat history"),
        (atom::CONVOKED_SOURCE, "convoked"),
        (atom::EXILED_WITH, "exiled with"),
    ]
    .into_iter()
    .find_map(|(kind, name)| f.holds(kind).then_some(name))
}

/// The bits of `facts`.
pub const fn bits(facts: &[Fact]) -> u16 {
    let mut w = 0;
    let mut i = 0;
    while i < facts.len() {
        w |= facts[i].bit();
        i += 1;
    }
    w
}

/// One place that tests a compiled filter, and what its engine fills.
pub struct Row {
    /// The site's name, for a failing test.
    pub name: &'static str,
    /// The [`Site`] its filters compile at.
    pub site: Site,
    /// The [`fills`] word the compiler enforces there.
    pub fills: u16,
    /// The facts the engine fills there, beyond [`fills::EVERYWHERE`].
    pub facts: &'static [Fact],
}

impl Row {
    /// Whether the engine fills `fact` at this site.
    pub fn fills_fact(&self, fact: Fact) -> bool {
        fills::EVERYWHERE & fact.bit() != 0 || self.facts.contains(&fact)
    }
}

use Fact::{
    Attached, Chosen, Counters, Defender, Defending, EventPlayer, Mark, Operands, Printed,
    SourceCard, Targets, X,
};

/// Every filter site and the facts it fills, read from the `FilterCx` builders
/// ([`Subtypes`] and [`Commander`] are filled everywhere). A site that fills
/// nothing beyond the object ([`Site::Other`] through [`compile`](super::compile))
/// is the row `plain`: its many callers build their own candidates, so it
/// declares only what all of them fill.
pub const SITES: &[Row] = &[
    Row {
        name: "plain",
        site: Site::Other,
        fills: 0,
        facts: &[],
    },
    Row {
        name: "target",
        site: Site::SpellTarget,
        fills: fills::TARGET,
        facts: &[
            X,
            Operands,
            Targets,
            Defending,
            EventPlayer,
            Counters,
            Printed,
            Attached,
            SourceCard,
            Mark,
            Defender,
            Chosen,
        ],
    },
    // A cost leg reads the card its source became (`yard::source_card`) and
    // no damage history of it. Its pick (`activate::costs::pick`) and its
    // check (`cast::costs`) both fill the choice, the attacked player and the
    // announced X (`Ctx::cost_x`).
    Row {
        name: "cost",
        site: Site::Cost,
        fills: fills::COST,
        facts: &[X, Counters, Attached, SourceCard, Defender, Chosen],
    },
    // A blocking check builds its candidate and context from the declaration
    // and its source: no attacked player.
    Row {
        name: "combat",
        site: Site::Combat,
        fills: fills::COMBAT,
        facts: &[Operands, Attached, Chosen],
    },
    // A restriction a resolving effect makes has no source permanent.
    Row {
        name: "combat effect",
        site: Site::Combat,
        fills: fills::COMBAT_EFFECT,
        facts: &[Operands],
    },
    Row {
        name: "routine",
        site: Site::Routine,
        fills: fills::ROUTINE,
        facts: &[
            X,
            Operands,
            Targets,
            EventPlayer,
            Counters,
            Printed,
            Attached,
            SourceCard,
            Mark,
            Defender,
            Chosen,
        ],
    },
    // The objects a number of a spell's cost counts, before the cast (`routine::m1p::castcond`).
    Row {
        name: "cost number",
        site: Site::Routine,
        fills: fills::NUMBER,
        facts: &[Counters, Printed, Defender],
    },
    // A trigger subject's candidate (`fill_subject`) holds the combat read
    // (`defender_code`: whom it attacks, had to attack).
    Row {
        name: "trigger",
        site: Site::TriggerSubject,
        fills: fills::TRIGGER,
        facts: &[
            Operands, Counters, Printed, Attached, Mark, Defender, Chosen,
        ],
    },
    Row {
        name: "scope",
        site: Site::Static,
        fills: fills::SCOPE,
        facts: &[Counters, Printed, Attached, Defender, Chosen],
    },
    // The replacement probe reads no combat state; the source's attachment, the entry's
    // choice and the damage pair are filled (`program_filter`).
    Row {
        name: "replacement",
        site: Site::Other,
        fills: fills::REPLACEMENT,
        facts: &[Counters, Attached, Chosen, Mark],
    },
    // The combat damage source of a row an effect makes (`ProgFilters::made_source`).
    Row {
        name: "combat damage source",
        site: Site::Other,
        fills: fills::COMBAT_SOURCE,
        facts: &[Counters, Defender],
    },
    // A replacement's departed damage source, a cost modifier's spell, a
    // play-from-the-top permission and a protection quality fill the entry
    // choice and nothing else (`fills::CHOICE`).
    Row {
        name: "choice",
        site: Site::Other,
        fills: fills::CHOICE,
        facts: &[Chosen],
    },
    // An intervening count reads the attacked player and the choice
    // (`trigger::cond`).
    Row {
        name: "trigger condition",
        site: Site::Other,
        fills: fills::COND,
        facts: &[
            Printed, Defender, Defending, Chosen, Operands, Counters, Mark,
        ],
    },
    // The same count for a permanent that enters (`act::entering`).
    Row {
        name: "entry condition",
        site: Site::Other,
        fills: fills::ENTRY_COND,
        facts: &[Counters],
    },
    // What a permanent may enter as a copy of (`control::replace::entry::copy`).
    Row {
        name: "entry copy",
        site: Site::Other,
        fills: fills::ENTRY_COPY,
        facts: &[Operands],
    },
    // What an "as long as you control" gate counts (`chars::scope::count_gate`).
    Row {
        name: "gate",
        site: Site::Static,
        fills: fills::GATE,
        facts: &[Counters, Chosen],
    },
    // The cards in exile that a permanent lets its player play (`cast::origin::exile_rule`).
    Row {
        name: "exiled",
        site: Site::Other,
        fills: fills::EXILED,
        facts: &[Counters],
    },
    // The potential scan skips an activation filter that reads a choice.
    Row {
        name: "activation",
        site: Site::Other,
        fills: fills::ACTIVATION,
        facts: &[Counters, Attached],
    },
    Row {
        name: "state",
        site: Site::Other,
        fills: fills::STATE,
        facts: &[Counters, Mark],
    },
    Row {
        name: "intervening",
        site: Site::Other,
        fills: fills::INTERVENING,
        facts: &[Counters, Mark, EventPlayer, Defending],
    },
];
