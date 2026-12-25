//! `gx-core`: the op interpreter, the control stack's frames and act.
//!
//! Design: [04-control-stack.md](../../../docs/hld/04-control-stack.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Core crate: `no_std` and never links `alloc` (14-speed-alloc, invariants).

#![no_std]
#![forbid(unsafe_code)]

pub mod act;
pub mod chosen;
pub mod control;
pub mod cost;
pub mod exec;
pub mod facts;
pub(crate) mod filter_cx;
pub mod judge;
pub mod legal;
pub mod mana;
pub mod marks;
pub mod payment;
pub mod replace;
pub(crate) mod rollback;
pub mod stun;
pub mod target;
pub mod trigger;
pub mod verify;
