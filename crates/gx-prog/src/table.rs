//! `gx-prog::table`: static tables: types, subtypes, counters, colours, names.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! - [`name`]: the name table (CR 201.4): interned card names, sorted and
//!   deduplicated, looked up by name in log time.

pub mod name;

pub use name::{NameError, NameId, NameTable, pack};
