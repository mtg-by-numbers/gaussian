//! `gx-core::exec` randomness: how a run draws a chance result.
//!
//! Design: [03 "Randomness"](../../../../../docs/hld/03-events-journal.md#randomness). A draw comes from the
//! `ChanceSource` type parameter, or, for an `Rng`-flagged source with no
//! generator of its own, from the store header's generator; the caller commits
//! the generator only once the row is staged (F2).

use super::{Exec, ExecError};
use gx_state::event::{EmitStore, Purpose, SourceFlag};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};

impl Exec<'_> {
    /// Draws a result in `0..bound` from `src`. With an `Rng`-flagged
    /// source, `src`'s generator is first set to the run's (the header's,
    /// or the one the open batch has advanced), so wrappers such as
    /// `Recording<Rng>` see the draw (F1). Returns the value and the
    /// generator after it; the caller commits that only once the row is
    /// staged (F2). A value outside `0..bound` is refused (F24).
    pub(super) fn chance<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        purpose: Purpose,
        bound: u32,
        pc: u16,
    ) -> Result<(u32, Option<Xoshiro256>), ExecError> {
        let (v, next) = if let Some(mut store) = self.store_draw(g, src, pc)? {
            let v = store
                .chance(purpose, bound)
                .map_err(|err| ExecError::Chance { pc, err })?;
            (v, Some(store.state))
        } else {
            self.sync(g, src, pc)?;
            let v = src
                .chance(purpose, bound)
                .map_err(|err| ExecError::Chance { pc, err })?;
            (v, Self::after(src))
        };
        if v >= bound {
            let err = ChanceError::BadResult { draw: 0 };
            return Err(ExecError::Chance { pc, err });
        }
        Ok((v, next))
    }

    /// For an `Rng`-flagged source that holds no generator of its own
    /// (`StoreRng`), a live [`Rng`] over the run's generator (the header's,
    /// or the one the open batch has advanced): the draw is made from the
    /// store's own state, and the caller commits the state after it.
    pub(super) fn store_draw<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        pc: u16,
    ) -> Result<Option<Rng>, ExecError> {
        if C::FLAG == SourceFlag::Rng && src.generator().is_none() {
            Ok(Some(Rng::new(self.generator(g, pc)?)))
        } else {
            Ok(None)
        }
    }

    /// Sets an `Rng`-flagged source's generator to the run's.
    pub(super) fn sync<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        pc: u16,
    ) -> Result<(), ExecError> {
        if C::FLAG == SourceFlag::Rng {
            let start = self.generator(g, pc)?;
            if let Some(st) = src.generator() {
                *st = start;
            }
        }
        Ok(())
    }

    /// An `Rng`-flagged source's generator after a draw.
    pub(super) fn after<C: ChanceSource>(src: &mut C) -> Option<Xoshiro256> {
        if C::FLAG == SourceFlag::Rng {
            src.generator().map(|s| *s)
        } else {
            None
        }
    }

    /// Commits a staged draw: the payload words it used and the generator.
    pub(super) fn commit(&mut self, words: usize, next: Option<Xoshiro256>) {
        self.payload += words;
        if next.is_some() {
            self.rng = next;
        }
    }

    pub(super) fn generator<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        pc: u16,
    ) -> Result<Xoshiro256, ExecError> {
        match self.rng {
            Some(s) => Ok(s),
            None => Xoshiro256::from_bytes(&g.regions().header.rng).ok_or(ExecError::Unseeded(pc)),
        }
    }
}
