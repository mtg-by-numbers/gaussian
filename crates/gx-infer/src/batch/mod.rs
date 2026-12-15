//! `gx-infer::batch`: framework-agnostic binary framing, async coalescing UDS
//! batcher, and synchronous [`LocalBatchAdapter`] for [`Model`] parity.
//!
//! Design: [28-rl-interface-spec.md](../../../docs/hld/28-rl-interface-spec.md#7-gpu-accelerated-rl-pipelines),
//! [22-encoders.md](../../../docs/hld/22-encoders.md); module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod frame;
pub mod uds;

pub use frame::{
    ArrayBuf, ArraySlice, Dtype, FrameMeta, MAX_HEADER_BYTES, MAX_PAYLOAD_BYTES, read_frame,
    write_frame,
};
#[cfg(unix)]
pub use uds::UdsBatchClient;
pub use uds::{BatchReply, BatchRequest, BatcherConfig, BatcherStats, PendingEval, WorkerGuard};

use crate::model::{EvalError, Heads, Model, Obs, Out, Scratch};

/// Synchronous adapter wrapping any [`Model`] for batch-evaluation parity.
#[derive(Clone, Debug)]
pub struct LocalBatchAdapter<M>(pub M);
impl<M: Model> LocalBatchAdapter<M> {
    pub fn new(model: M) -> Self {
        Self(model)
    }
    pub fn eval_obs_batch(
        &self,
        obs: &[Obs<'_>],
        heads: Heads,
        s: &mut Scratch,
        out: &mut [Out<'_>],
    ) -> Result<(), EvalError> {
        self.0.eval_batch(obs, heads, s, out)
    }
}
