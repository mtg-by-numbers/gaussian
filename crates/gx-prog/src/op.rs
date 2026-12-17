//! `gx-prog::op`: the op set and its 8-byte encoding.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../docs/hld/02-ir-program-filters.md#op-catalogue); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! - [`Opcode`] and the op table [`TABLE`] (name, operand slots, read facets as
//!   a `u64` facet set, chars fields, emitted kinds as a `u128` kind mask);
//! - [`Instr`] and [`Arg`]: typed operands, [`Instr::encode`] and
//!   [`Instr::decode`] over the generated 8-byte [`Op`](d02_ir_program_filters::Op);
//! - [`disassemble`], [`parse_line`] and [`assemble`]: one line of text per op.
//!
//! Nothing here allocates (`tests/op_alloc.rs`).

mod amount;
mod choose;
mod code;
mod enc;
mod text;

pub use amount::{AMOUNTS, NOT_AMOUNTS, amount_operand};
pub use choose::{choose_hand, choose_objs, choose_option};
pub use code::{
    COUNT, DEFERRED, FREE, Mode, OpGroup, OpInfo, Opcode, ROWS, Slot, TABLE, is_deferred,
};
pub use enc::{
    Arg, CTX_SLOTS, Ctx, DecodeError, EncodeError, FOLLOW_SUBJECT, Instr, REGS, key_operand,
    zone_operand,
};
pub use text::{AsmError, AsmErrorKind, DisError, assemble, disassemble, parse_line};

/// The spec tables from `docs/hld/spec/` (tools/gen/events.py): store facets,
/// chars fields and 03's event kinds, with the numbers `gx-state::event` uses.
/// The crate graph (00-overview) gives `gx-prog` no `gx-state` edge, so the op
/// table reads the same generated tables rather than the crate.
pub mod spec {
    include!(env!("GX_GEN_EVENTS"));
}

// Program records from docs/hld/layouts/02-*.toml (tools/gen/layouts.py);
// generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));

/// The choice-slot immediate of `CHOOSE_VALUE` that offers `n` options is
/// `OPTION_BASE + n` (CR 608.2d, 700.2; `gx-core::control::choose::option`);
/// immediate 0 chooses a card name.
pub const OPTION_BASE: u16 = 0x100;
/// The choice-slot immediate of `CHOOSE_VALUE` that chooses a creature type
/// (CR 608.2d, 205.3m): the answer is the subtype id, kept on the resolving
/// spell or ability as its chosen type (CR 607.2;
/// `gx-core::control::choose::chosen`).
pub const CHOICE_TYPE: u16 = 1;
/// The most options a `CHOOSE_VALUE` option choice offers.
pub const OPTION_MAX: u16 = 8;
/// A flag of the option immediate: a seat that has left is not asked and the
/// answer stays 0, where otherwise its choice passes to a live seat (CR 800.4g).
pub const OPTION_LIVE: u16 = 0x200;
/// `SHIELD`'s `form` operand (02 "Op catalogue"; CR 615.7): `0x00..=0x7F` stages
/// a body row (definition index on the creating routine); `SHIELD_PLAIN` (`0x80`)
/// stages a plain prevention shield row (`flags = 0`, `rider = 0`);
/// `SHIELD_ONCE_SOURCE` (`0x81`) and `SHIELD_ONCE_SOURCE_ANY` (`0x82`) stage a
/// `ONCE` all-damage shield row keyed to chosen source `b` (`0x81`: fixed
/// recipient `a`; `0x82`: any recipient).
pub const SHIELD_PLAIN: u16 = 0x80;
/// `SHIELD` form: single-event (`ONCE`) chosen-source shield for fixed recipient `a` (CR 615.6, 615.8).
pub const SHIELD_ONCE_SOURCE: u16 = 0x81;
/// `SHIELD` form: single-event (`ONCE`) chosen-source shield for any recipient (CR 615.6, 615.8).
pub const SHIELD_ONCE_SOURCE_ANY: u16 = 0x82;
/// `SHIELD` form: a plain shield row whose damage is dealt to the creating
/// permanent instead of the recipient (CR 614.9; its `rider` holds the redirect routine).
pub const SHIELD_REDIRECT_THIS: u16 = 0x90;
/// `SHIELD` form: a plain shield row whose damage is dealt to the creating
/// effect's controller instead (CR 614.9).
pub const SHIELD_REDIRECT_YOU: u16 = 0x91;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE` that redirects to the controller (CR 614.9).
pub const SHIELD_ONCE_SOURCE_YOU: u16 = 0x92;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE_ANY` that redirects to the controller (CR 614.9).
pub const SHIELD_ONCE_SOURCE_ANY_YOU: u16 = 0x93;
