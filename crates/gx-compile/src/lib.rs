//! `gx-compile`: card IR to the program.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod anchor;
pub mod bestow;
pub mod case;
pub mod casting;
pub mod cda;
pub mod class;
pub mod cmdr;
pub mod combat;
pub mod costred;
pub mod count;
pub mod cycling;
pub mod discard;
pub mod dmgtrig;
pub mod dungeon;
pub mod effects;
pub mod enter;
pub mod family;
pub mod filter;
pub mod granted_protection;
pub mod keyword;
pub mod layout;
pub mod link;
pub mod mech;
pub mod pay;
pub mod player_rule;
pub mod proto;
pub mod replace;
pub mod routine;
pub mod rule;
pub mod statics;
pub mod toggle;
pub mod tokens;
pub mod walk;

/// Every compiler source file under `src/` (except this module list), hashed
/// into derived caches that depend on `gx-compile`'s acceptance and census
/// family classification (e.g. `gx-bench::real_cmdr::lists_cache_path`).
/// Generated from a scan of `src/` by `build.rs` (tools/gen/sources.py), so a new
/// file is listed without editing this file; `tests/compile_sources.rs` checks it.
pub const COMPILE_SOURCES: &[(&str, &str)] = include!(env!("GX_GEN_SOURCES"));
