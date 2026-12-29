//! `gx-ir::dmgtrig`: the typed IR: damage as a trigger event (CR 603.2, 120.1, 510.2).
//!
//! "Whenever this creature deals combat damage to a player": which sources, which
//! recipients, combat damage only or any, which side the ability is about and how
//! one batch of damage groups into occurrences. Lowered by `gx-front::lower::dmgtrig`
//! and compiled by `gx-compile::dmgtrig` to one trigger row.
//!
//! Design: [08-triggers.md](../../../docs/hld/08-triggers.md#algorithms); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Filter, PlayerSet};

/// What the damage is dealt to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Recipients {
    /// A player of the set (CR 102.1).
    Players(PlayerSet),
    /// An object the filter accepts (a creature, a planeswalker, a battle; CR 120.3).
    Objects(Filter),
    /// Any player or any object.
    Either,
}

/// Which side of the damage the ability is about (its "this" or "that").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// The source of the damage ("whenever this deals damage").
    Source,
    /// The recipient ("whenever this is dealt damage").
    Recipient,
}

/// Which damage counts (CR 120.2, 510.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageKind {
    /// Damage of any kind.
    Any,
    /// Combat damage only (CR 510.2).
    Combat,
    /// Only damage that is not combat damage.
    Noncombat,
    /// The excess damage of all the damage dealt at once (CR 120.10): more than was lethal.
    Excess,
    /// The same of damage that is not combat damage.
    ExcessNoncombat,
}

/// How one batch of damage divides into occurrences that trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Per {
    /// One occurrence per source and recipient (CR 510.2: combat damage is
    /// dealt at once, one occurrence for each pair).
    SourceRecipient,
    /// One occurrence per recipient, for several sources at once.
    Recipient,
    /// One occurrence per source, for several recipients at once (CR 603.2c,
    /// 120.3, 510.2).
    Source,
}

/// A damage trigger event (CR 603.2, 120.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DamageEvent {
    /// What the source of the damage must be.
    pub sources: Filter,
    /// What the damage must be dealt to.
    pub recipients: Recipients,
    /// The kind of damage.
    pub kind: DamageKind,
    /// The side the ability is about.
    pub subject: Subject,
    /// How a batch groups into occurrences.
    pub per: Per,
}
