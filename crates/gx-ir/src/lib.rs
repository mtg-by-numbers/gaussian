//! `gx-ir`: the typed IR.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

/// Every `src/**/*.rs` file of this crate as `(path relative to src, text)`,
/// sorted by path. Generated from a scan of `src/` by `build.rs`
/// (tools/gen/sources.py; Bazel: `gx_sources` in BUILD.bazel), so a new file is
/// listed without editing a shared line.
pub const IR_SOURCES: &[(&str, &str)] = include!(env!("GX_GEN_SOURCES"));

/// Version of the `gx-ir` schema: [`schema_hash`] of [`IR_SOURCES`], computed
/// at compile time (D-IR-HASH). Nobody bumps it: any edit under `src/` (a type,
/// a variant, a comment) gives a new value, the same under Cargo and Bazel and
/// on every machine. `gx-front` hashes it into its lowering cache key so a
/// changed IR never reads a stale cache. It is an identity, not an order: two
/// versions compare equal or not, never older or newer.
pub const IR_VERSION: u32 = schema_hash(IR_SOURCES);

mod version;
pub use version::schema_hash;

pub mod ability;
pub mod again;
pub mod arith;
pub mod card;
pub mod casting;
pub mod cda;
pub mod change;
pub mod continuous;
pub mod cost;
pub mod costred;
pub mod discard;
pub mod dmgtrig;
pub mod each;
pub mod effect;
pub mod enter;
pub mod filter;
pub mod flow;
pub mod keyword;
pub mod library;
pub mod mana;
pub mod modal;
pub mod pay;
pub mod play;
pub mod players;
pub mod put_counters;
pub mod rule;
pub mod scoped;
pub mod secret;
pub mod shield;
pub mod statics;
pub mod tokens;
pub mod value;
