//! A record moves its start to a checkpoint (#439): its replayed store
//! becomes the start, and the rows, actions, random results and staged
//! entries before it are dropped, while the log's tail and chain hash
//! continue (03 "`Full` journal ring", 12 "Invariants and verify").

use super::{Record, ReplayError, ReplayStore, STAGED_VERSION, replay};
use crate::log::FullRing;

impl<St: ReplayStore> Record<St> {
    /// Moves the record's start to its end: replays it, takes the replayed
    /// store as the new start, and keeps the log's tail and chain hash, so a
    /// record checkpointed and then extended replays to the store and hash
    /// of the same rows recorded without the checkpoint. The actions, tape
    /// and staged entries are emptied (the staged stream keeps its version
    /// word). A lost record is refused ([`ReplayError::RecordFull`]), and a
    /// replay that fails, or one whose chain hash is not the log's
    /// ([`ReplayError::Hash`]), is returned; either way nothing changes.
    ///
    /// A `Full` journal mark taken before the checkpoint is refused afterward
    /// (`FullLogError::Overwritten`), as a mark the ring wrapped past is: a
    /// rollback cannot reach back before the record's start. The new ring is
    /// [`FullRing::resume`]'s one allocation, inside `log.ring` as
    /// [`FullRing::new`]'s; the old ring is freed in that scope.
    pub fn checkpoint(&mut self) -> Result<(), ReplayError> {
        if self.is_lost() {
            return Err(ReplayError::RecordFull);
        }
        let end = replay(self)?;
        // A chain hash its rows do not fold to is not baked into the new start.
        if end.hash != self.log.hash() {
            return Err(ReplayError::Hash {
                recorded: self.log.hash(),
                replayed: end.hash,
            });
        }
        self.start = end.store;
        self.base_hash = self.log.hash();
        self.base_tail = self.log.len();
        self.log = FullRing::resume(self.base_hash, self.base_tail);
        self.actions.clear();
        self.action_tails.clear();
        self.tape.clear();
        self.tape_entries.clear();
        self.bodies.clear();
        self.bodies.push(STAGED_VERSION);
        self.body_entries.clear();
        self.lost_at = None;
        Ok(())
    }
}
