//! `gx-front::lower::families`: the registry of lowering families.
//!
//! A lowering family is one file under `lower/` that owns a set of parser
//! kinds: its `KINDS`, its `VERSION` and its hooks, each called from one
//! fixed line of the shared lowering (`lower.rs`, `lower/ability.rs`,
//! `lower/filter.rs`) placed before today's refusal. A family that returns
//! `None` leaves that refusal unchanged, so families grow in parallel,
//! each editing only its own file. [`lowered`] joins their kinds to
//! `super::lowered`, and [`key`] joins their versions to the lowered-faces
//! cache key, so a family bumps only its own `VERSION`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

/// One lowering family: its name, the parser kinds it lowers and the
/// version of its lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    /// The family's name, its file's name under `lower/`.
    pub name: &'static str,
    /// The parser kinds it lowers (the file's `KINDS`).
    pub kinds: &'static [&'static str],
    /// The version of its lowering (the file's `VERSION`).
    pub version: &'static str,
}

/// Every family, one row each, from its file's `KINDS` and `VERSION`.
pub const ALL: [Family; 28] = [
    Family {
        name: "flow",
        kinds: super::flow::KINDS,
        version: super::flow::VERSION,
    },
    Family {
        name: "enter",
        kinds: super::enter::KINDS,
        version: super::enter::VERSION,
    },
    Family {
        name: "atkdef",
        kinds: super::atkdef::KINDS,
        version: super::atkdef::VERSION,
    },
    Family {
        name: "cmdr",
        kinds: super::cmdr::KINDS,
        version: super::cmdr::VERSION,
    },
    Family {
        name: "anyof",
        kinds: super::anyof::KINDS,
        version: super::anyof::VERSION,
    },
    Family {
        name: "gift",
        kinds: super::gift::KINDS,
        version: super::gift::VERSION,
    },
    Family {
        name: "kicker_branch",
        kinds: super::kicker_branch::KINDS,
        version: super::kicker_branch::VERSION,
    },
    Family {
        name: "costred",
        kinds: super::costred::KINDS,
        version: super::costred::VERSION,
    },
    Family {
        name: "library",
        kinds: super::library::KINDS,
        version: super::library::VERSION,
    },
    Family {
        name: "modal",
        kinds: super::modal::KINDS,
        version: super::modal::VERSION,
    },
    Family {
        name: "arith",
        kinds: super::arith::KINDS,
        version: super::arith::VERSION,
    },
    Family {
        name: "cycling",
        kinds: super::cycling::KINDS,
        version: super::cycling::VERSION,
    },
    Family {
        name: "player_rule",
        // On `kinds::LOWERED`, the one list.
        kinds: &[],
        version: super::player_rule::VERSION,
    },
    Family {
        name: "cda",
        kinds: super::cda::KINDS,
        version: super::cda::VERSION,
    },
    Family {
        name: "pay",
        kinds: super::pay::KINDS,
        version: super::pay::VERSION,
    },
    Family {
        name: "casting",
        kinds: super::casting::KINDS,
        version: super::casting::VERSION,
    },
    Family {
        name: "players",
        // On `kinds::LOWERED`, the one list.
        kinds: &[],
        version: super::players::VERSION,
    },
    Family {
        name: "mana",
        kinds: super::mana::KINDS,
        version: super::mana::VERSION,
    },
    Family {
        name: "dmgtrig",
        kinds: super::dmgtrig::KINDS,
        version: super::dmgtrig::VERSION,
    },
    Family {
        name: "discard",
        kinds: super::discard::KINDS,
        version: super::discard::VERSION,
    },
    Family {
        name: "rule",
        kinds: super::rule::KINDS,
        version: super::rule::VERSION,
    },
    Family {
        name: "counter",
        kinds: super::counter::KINDS,
        version: super::counter::VERSION,
    },
    Family {
        name: "sacrifice",
        kinds: super::sacrifice::KINDS,
        version: super::sacrifice::VERSION,
    },
    Family {
        name: "yard_cast",
        kinds: super::yard_cast::KINDS,
        version: super::yard_cast::VERSION,
    },
    Family {
        name: "replace",
        kinds: super::replace::KINDS,
        version: super::replace::VERSION,
    },
    Family {
        name: "each_object",
        kinds: super::each_object::KINDS,
        version: super::each_object::VERSION,
    },
    Family {
        name: "stages",
        kinds: super::stages::KINDS,
        version: super::stages::VERSION,
    },
    Family {
        name: "again",
        kinds: super::again::KINDS,
        version: super::again::VERSION,
    },
];

/// Whether some family, or some M1 lane (`super::lanes`), lowers `kind`.
pub fn lowered(kind: &str) -> bool {
    ALL.iter().any(|f| f.kinds.contains(&kind)) || super::lanes::lowered(kind)
}

/// Every family's name, version and kinds, in order: the part of the
/// lowered-faces cache key the families own (`super::cache_path`), then
/// the M1 lanes' part (`super::lanes::key`).
pub fn key() -> String {
    key_of(&ALL) + &super::lanes::key()
}

/// [`key`] of any list of families.
pub fn key_of(families: &[Family]) -> String {
    families
        .iter()
        .map(|f| format!("{}|{}|{:?};", f.name, f.version, f.kinds))
        .collect()
}
