//! `gx-server::shadow`: stateless per-`choose` SpellBench v2 observation stager,
//! hidden-zone redeal and `ShadowProgram` wrapper over `n4::Store`.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

pub mod prog;
pub mod stage;

pub use prog::{
    CombatPlan, DynProg, ShadowCatalog, ShadowConfig, ShadowProgram, ShadowSession, ShadowStats,
    build_facts, splitmix64,
};
pub use stage::StagedState;
