//! `gx-run`: runners and bot support as a library (edge crate, `std`).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-run`) and
//! `docs/hld/26-policies.md`.
//!
//! [`pair`] is the paired four-seat harness: it takes a [`gx_policy::Policies`],
//! so a crate outside the tree seats its own bot with a short `main`.
//!
//! [`judge`] scores a decision's candidates by playouts from common worlds
//! (regret R1a): the offline screens' truth, never a seat's input.
//!
//! [`botkit`] is what a bot must pass to register: one call, run by the
//! bot's own crate on its own `Policy`.

#![forbid(unsafe_code)]

pub mod botkit;
pub mod consequence;
pub mod faults;
pub mod inspect;
pub mod judge;
pub mod live_http;
pub mod live_query;
pub mod mistakes;
pub mod pair;
pub mod watched;
