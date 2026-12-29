//! `gx-ir::put_counters`: a replacement of the counters that would be put on
//! something (CR 122.6, 614.1a).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md) (module map row in [00-overview](../../../docs/hld/00-overview.md#module-map)).

use crate::effect::Counter;
use crate::filter::{Filter, PlayerSet};

/// Which counters, on what, put by whom, and how many are put instead (CR
/// 614.1a). Counters a permanent enters with are put on it (CR 122.6), and one
/// kind put on one thing is one event, which the replacement meets once (CR 614.5).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PutCounters {
    /// The kind of counter; `None` is every kind.
    pub kind: Option<Counter>,
    /// The permanents the counters are put on; `None` when only players get them.
    pub objects: Option<Filter>,
    /// The players who get them; `None` when only permanents do.
    pub players: Option<PlayerSet>,
    /// Only counters an effect puts, not a cost, a turn-based action or damage (CR 614.16).
    pub by_effect: bool,
    /// Who puts them (CR 122.6a).
    pub by: Putter,
    /// How many are put instead.
    pub change: CounterChange,
}

/// The player who would put the counters (CR 122.6a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Putter {
    /// Anyone, or no player.
    Any,
    /// The replacement's controller.
    You,
    /// An opponent of the replacement's controller.
    Opponent,
}

/// How many counters are put in place of the event's number (CR 614.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CounterChange {
    /// That many plus this.
    Plus(u8),
    /// That many minus this, never below none (CR 107.1b).
    Minus(u8),
    /// This many times that many.
    Times(u8),
    /// Half that many, rounded down (CR 107.1a).
    HalfDown,
}
