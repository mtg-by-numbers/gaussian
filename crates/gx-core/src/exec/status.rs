//! `gx-core::exec` PHASE_OUT, PHASE_ALL, DESIGNATE, UNDESIGNATE (CR 702.26, 725, 726): the status lane's family. A stub: every op routed
//! here ends the routine with [`ExecError::Unsupported`], as the dispatcher
//! did before the family existed. The status lane replaces the body of
//! [`Exec::status_step`] (and adds its own helpers in this file); the router
//! (`route.rs`) is seams-owned and never edited.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none; it runs only for these ops, and today that stops the routine.

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// Runs one of PHASE_OUT, PHASE_ALL, DESIGNATE, UNDESIGNATE (CR 702.26, 725, 726).
    pub(super) fn status_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // `J` is the journal the lane's `emit` calls name.
        let _ = (g, d, log, chance, core::marker::PhantomData::<J>);
        Err(ExecError::Unsupported(at.ins.op))
    }
}
