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
}

impl Fact {
    /// Every guarded fact, in the order of the walk.
    pub const ALL: [Fact; 7] = [
        Fact::X,
        Fact::Operands,
        Fact::Targets,
        Fact::Defending,
        Fact::EventPlayer,
        Fact::Counters,
        Fact::Printed,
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
        }
    }
}

/// The [`needs`] bits no site check guards yet: a filter that reads one
/// compiles at every site. Listed so a new bit must be classed.
pub const UNGUARDED: u16 = needs::EVENT_GROUP
    | needs::COMMANDER
    | needs::DEFENDER
    | needs::SUBTYPES
    | needs::CHOSEN
    | needs::ATTACHED
    | needs::SOURCE_CARD
    | needs::PROTECTOR
    | needs::MARK;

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
    /// The facts the engine fills there.
    pub facts: &'static [Fact],
}

use Fact::{Counters, Defending, EventPlayer, Operands, Printed, Targets, X};

/// Every filter site and the facts it fills. A site that fills nothing beyond
/// the object ([`Site::Other`] through [`compile`](super::compile): a
/// spell's own target-match reduction, an effect's scope) is the row `plain`.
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
        ],
    },
    Row {
        name: "cost",
        site: Site::Cost,
        fills: fills::COST,
        facts: &[],
    },
    Row {
        name: "combat",
        site: Site::Combat,
        fills: fills::COMBAT,
        facts: &[Operands],
    },
    Row {
        name: "routine",
        site: Site::Routine,
        fills: fills::ROUTINE,
        facts: &[X, Operands, Targets, Counters, Printed],
    },
    Row {
        name: "trigger",
        site: Site::TriggerSubject,
        fills: fills::TRIGGER,
        facts: &[Operands, Counters, Printed],
    },
    Row {
        name: "scope",
        site: Site::Static,
        fills: fills::SCOPE,
        facts: &[Counters],
    },
    Row {
        name: "activation",
        site: Site::Other,
        fills: fills::ACTIVATION,
        facts: &[Counters],
    },
    Row {
        name: "state",
        site: Site::Other,
        fills: fills::STATE,
        facts: &[Counters],
    },
];
