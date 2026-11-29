//! `gx-core::control`: the frame byte stack: header, push, pop.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub mod game;

pub mod turn;

pub mod step;

pub mod priority;

pub mod cast;

pub mod activate;

pub mod resolve;

pub mod choose;

pub mod trigger;

pub mod sba;

pub mod replace;

pub mod combat;

pub mod subgame;

/// Placeholder so the smoke test has a type to touch; replaced by the design.
pub struct Placeholder;
