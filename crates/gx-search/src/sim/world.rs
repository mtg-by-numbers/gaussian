//! `gx-search::sim::world`: the world one simulation plays in, and whether
//! the root could become one.
//!
//! A world is [`Redeal::world`]'s fork of the seat root ([`SeatRoot`], the
//! search's one read of the true store), redealt by what the searching seat
//! may know (SR3B), plus the root's posed decision. A seat root that could not
//! be made refuses every world, as the true root's open records refused each
//! one before. The redeal
//! writes no `CONTROL` byte, so the decision's tag is still current — and the
//! world's `Scratch` list tag is cleared anyway, because the store key it was
//! folded with (`legal::Id::addr`, the header generator included) is gone
//! (04 "Flow"). If `apply` refuses the tag regardless, the walk re-poses with
//! `step` (`walk::answer`), as `playout`'s `re_pose` does after a rollback.
//!
//! The root's legal list is checked once per world: it is the set of the
//! searching seat's public actions in canonical order (04), and the redeal
//! must leave it alone. A world whose list differs is refused and counted
//! (`Refuse::List`): the assumption is measured, never assumed.
//!
//! A search's worlds are held: [`World::hold`] sizes a ring and [`World::build`]
//! deals each world seed once, then copies the held store and `derived` into
//! the working buffers. A world that was refused is never held.

use gx_core::control::Decision;
use gx_core::legal;
use gx_state::play::fork as fk;
use gx_state::play::scratch::Scratch;

// `super::super`, not `crate`: tests/dup_rollouts compiles this file inside a module.
use super::super::determinise::{Dv, Redeal, St, draw_answers};
use super::super::seat::root::SeatRoot;

use super::walk::list_codes;
use super::{CODES, Root};

/// The most worlds a search holds: 64 store plus `derived` blocks, inside the
/// `search.fork` sign-off's "one store + derived block per held world plus one
/// child" (`alloc/signoffs.toml`).
pub const MAX_HELD: u32 = 64;

/// One held world: its seed and the two buffers a copy needs (the `Scratch`
/// is the caller's, cleared after every build).
pub(crate) struct Held {
    ws: u64,
    g: Box<St>,
    d: Box<Dv>,
}

/// Why a root could not become a world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refuse {
    /// [`Redeal::world`] refused it: an open undo record holds a hidden
    /// slot's identity, so a rollback in the world would put the true card
    /// back (SR3B's `Refused::MarkHoldsHidden`).
    Mark,
    /// The world's legal list at the root is not the root's: the redeal
    /// changed a public action, or the two lists are not the same set.
    List,
}

/// The working buffers a simulation plays in, allocated once, and the ring of
/// worlds a search deals once and copies after. It plays the program of the
/// root it was built from.
pub struct World {
    pub(crate) g: Box<St>,
    pub(crate) d: Box<Dv>,
    pub(crate) x: Box<Scratch>,
    /// The root's legal list, written up to `n` and never read past it.
    pub(crate) codes: Box<[u32; CODES]>,
    held: Vec<Held>,
    held_n: u32,
    held_next: u32,
    held_k: u32,
    redeals: u32,
    copies: u32,
    hold_on: bool,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    /// The buffers: every allocation a world ever needs happens here.
    pub fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            codes: Box::new([0u32; CODES]),
            held: Vec::new(),
            held_n: 0,
            held_next: 0,
            held_k: 0,
            redeals: 0,
            copies: 0,
            hold_on: true,
        }
    }

    /// Worlds this search deals once and copies after: `worlds`, at most
    /// [`MAX_HELD`], or none while the hold is switched off. Grows the ring
    /// (inside `alloc_scope!(search.fork)`) and resets the run's counters.
    pub fn hold(&mut self, worlds: u32) {
        let k = worlds.min(MAX_HELD);
        if self.held.len() < k as usize {
            gx_alloc::alloc_scope!(search.fork);
            while self.held.len() < k as usize {
                self.held.push(Held {
                    ws: 0,
                    g: Box::new(St::EMPTY),
                    d: Box::new(Dv::ZERO),
                });
            }
        }
        self.held_n = 0;
        self.held_next = 0;
        self.redeals = 0;
        self.copies = 0;
        self.held_k = if self.hold_on { k } else { 0 };
    }

    /// Whether [`World::build`] holds and copies worlds (the test switch).
    pub fn set_hold(&mut self, on: bool) {
        self.hold_on = on;
    }

    /// Swaps the held-world slab vector with `held`, clearing live ring indices.
    pub(crate) fn swap_held(&mut self, held: &mut Vec<Held>) {
        core::mem::swap(&mut self.held, held);
        self.held_n = 0;
        self.held_next = 0;
        self.held_k = 0;
    }

    /// Worlds this run redealt.
    pub fn redeals(&self) -> u32 {
        self.redeals
    }

    /// Worlds this run copied out of the ring.
    pub fn copies(&self) -> u32 {
        self.copies
    }

    /// Whether the ring holds world seed `ws`: a [`World::build`] at it would
    /// copy the held deal.
    pub fn holds(&self, ws: u64) -> bool {
        self.held_k > 0 && self.held[..self.held_n as usize].iter().any(|h| h.ws == ws)
    }

    /// Makes this a world of `root` for the searching `seat` at world seed
    /// `ws`, dealt from `sr`, the root's seat root: a held copy when this seed
    /// is in the ring, else the fork and the redeal. Either way the list tag is
    /// cleared and the root's list is checked against the world's. `Err`
    /// leaves the buffers holding a half-made world: discard them.
    pub fn build(
        &mut self,
        redeal: &mut Redeal,
        sr: &SeatRoot,
        root: &Root<'_>,
        seat: u8,
        ws: u64,
    ) -> Result<Decision, Refuse> {
        if self.held_k > 0 {
            let n = self.held_n as usize;
            if let Some(h) = self.held[..n].iter().find(|h| h.ws == ws) {
                fk::fork(&h.g, &h.d, &mut self.g, &mut self.d);
                self.copies += 1;
                self.keep_list(root);
                return Ok(root.dec);
            }
        }
        self.redeals += 1;
        if !sr.dealable() {
            return Err(Refuse::Mark);
        }
        redeal
            .world_of(sr, &mut self.g, &mut self.d, seat, ws)
            .map_err(|_| Refuse::Mark)?;
        if redeal.has_secrets() {
            draw_answers(&mut self.g, root.program, seat, ws);
        }
        legal::clear_tag(&mut self.x.legal_tag);
        let dec = root.dec;
        let n = list_codes(
            &mut self.g,
            &mut self.d,
            &mut self.x,
            root.program,
            &dec,
            &mut self.codes,
        );
        if self.codes.get(..n) != Some(root.codes) {
            return Err(Refuse::List);
        }
        if self.held_k > 0 {
            let slot = (self.held_next % self.held_k) as usize;
            let h = &mut self.held[slot];
            fk::fork(&self.g, &self.d, &mut h.g, &mut h.d);
            h.ws = ws;
            self.held_n = (self.held_n + 1).min(self.held_k);
            self.held_next += 1;
        }
        self.keep_list(root);
        Ok(dec)
    }

    /// The root's list, checked against this world's, as the list of the
    /// decision it stands at, so the first `apply` does not list it again.
    fn keep_list(&mut self, root: &Root<'_>) {
        let list = (&mut self.x.legal[..], &mut self.x.legal_tag);
        legal::keep(list, &*self.g, &root.dec, root.codes);
    }

    /// A plain copy of the seat root, with no redeal: the store the base
    /// policy's answer at the root is read from when world 0 could not be
    /// made. Only reads follow.
    pub fn copy(&mut self, sr: &SeatRoot) {
        fk::fork(sr.store(), sr.derived(), &mut self.g, &mut self.d);
        legal::clear_tag(&mut self.x.legal_tag);
    }
}
