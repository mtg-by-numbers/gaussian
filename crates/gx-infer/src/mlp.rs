//! `gx-infer::mlp`: `mlp/1`, the exact integer pooled MLP over `rows/2`.
//!
//! Design: [blog 24](../../../docs/blog/24-one-interface-for-nets.md)
//! ("The contract", "The rules a model keeps inside a search"); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Activations are `u8` in `0..=127`, weights `i8`, sums `i32`, every kernel
//! `gx-simd`'s, so a [`gx_simd::Level`] changes speed and never a bit.
//!
//! 1. **Front end** ([`front`], version [`FRONT`] reads `rows/2` at its
//!    pinned hash): game, seat, object and option rows to `u7` features.
//! 2. **Object layer**: each listed object's 48 features to a 32-wide
//!    embedding (`OBJ`, `requant`), one `gemm` over every listed object.
//! 3. **Pools**: embeddings summed per (controller, place group), 27 pools of
//!    32 (`front::GROUPS`), then `narrow`ed by the net's pool shift; the
//!    sum over controllers gives three board pools. Order free.
//! 4. **Seat rows**: each seat row's input (`SEAT_IN` cells): its 20
//!    features, 4 zero, its own three pools (by its `seat` id), the game's 8
//!    features, the three board pools (`seat_inputs`).
//!
//! The trunk and heads are seat-shared: one function of a seat
//! row and of what every seat row sees alike, so turning the seat rows turns
//! the per-seat outputs.

pub mod front;

/// The front-end version this crate reads: 1, over `rows/2`.
pub const FRONT: u32 = 1;
/// The encoder front end [`FRONT`] reads.
pub const ENCODER: &str = "rows/2";
