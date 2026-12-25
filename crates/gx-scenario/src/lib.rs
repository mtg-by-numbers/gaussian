//! `gx-scenario`: scenarios and the CR ledger.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! `dsl` parses a scenario file into a typed AST, `run` drives it through an
//! [`run::Engine`] (only [`run::DryEngine`] exists today), and `ledger` turns the
//! results and the rule maps into one status per CR id, a TSV report and tickets.

#![forbid(unsafe_code)]

pub mod dsl;
pub mod known;
pub mod ledger;
pub mod proof;
pub mod run;
pub mod template;
pub mod vizier;
