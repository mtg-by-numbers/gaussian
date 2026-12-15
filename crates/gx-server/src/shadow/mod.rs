//! `gx-server::shadow`: `ShadowProgram`, `ShadowCatalog`, `ShadowSession`,
//! config and stats for SpellBench v2 shadow staging.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

pub mod prog;

pub use prog::{
    CombatPlan, DynProg, ShadowCatalog, ShadowConfig, ShadowProgram, ShadowSession, ShadowStats,
    build_facts, splitmix64,
};
