//! `gx-ir::effect::target`: [`Target`], moved out of [`super`] (the file-length cap).

use super::{Filter, Players, TargetKind};

/// One target specification: its kind and the filter an object target
/// must pass (CR 115.1, 115.2).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Target {
    /// What it may be.
    pub kind: TargetKind,
    /// What an object target must also be.
    pub filter: Filter,
    /// Which players it may name, when it may name one.
    pub players: Players,
}
