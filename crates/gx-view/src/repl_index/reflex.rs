//! The `EXILE_RIDER` argument of a reflexive rider (CR 603.12, 603.7a): "If a
//! creature an opponent controls would die, exile it instead. When you do,
//! create a token." The entry's argument holds the rider index in its low bits
//! and [`REFLEX`] when the token is made by a reflexive trigger the entry pends
//! (`gx-core::trigger::repl_reflex`) rather than by the modified event.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

/// The argument bit: the token is a reflexive trigger's.
pub const REFLEX: u16 = 0x800;
/// The bits of the argument that are the rider index.
pub const INDEX: u16 = 0x7FF;
