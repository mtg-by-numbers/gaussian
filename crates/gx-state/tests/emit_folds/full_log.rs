//! The `Full` log test double for `emit_folds`: a row ring and a rolling hash.

use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark};

/// A test double of gx-log's ring: rows and a rolling hash.
pub(super) struct Log {
    pub(super) rows: [Event; 64],
    pub(super) n: u32,
    pub(super) hash: u64,
}
impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        self.rows[self.n as usize % 64] = *ev;
        self.n += 1;
        for b in ev.to_bytes() {
            self.hash = (self.hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: self.hash,
        }
    }
    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        if m.ring_tail > self.n as u64 {
            return Err(FullLogError::Ahead {
                mark: m.ring_tail,
                tail: self.n as u64,
            });
        }
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.check(m)?;
        self.n = m.ring_tail as u32;
        self.hash = m.chain_hash;
        Ok(())
    }
}
