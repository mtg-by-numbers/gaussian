//! `gx-search::batched`: coroutine leaf-batched N-seat IS-MCTS with virtual loss and belief pins.
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md);
//! module map in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod scratch;
pub mod session;
pub mod tree;

pub use session::{
    BatchNeed, BatchedConfig, BatchedError, BatchedResult, BatchedSearch, LeafRequest, LeafResult,
};
pub use tree::{ONE_Q16, RootEdgeStat, SEATS, VlEdge, VlNode, VlTree};
