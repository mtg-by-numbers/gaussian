//! `gx-search::sim::world`: the world one simulation plays in, and whether
//! the root could become one.
//!
//! A world is [`Redeal::world`]'s fork of the root, redealt by what the
//! searching seat may know (SR3B), plus the root's posed decision. The redeal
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

use gx_core::control::Decision;
use gx_core::legal;
use gx_state::fork::n4 as fk;
use gx_state::scratch::n4::Scratch;

use crate::determinise::{Dv, Redeal, St};

use super::walk::list_codes;
use super::{CODES, Root};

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

/// The working buffers a simulation plays in, allocated once. It plays the
/// program of the root it was built from.
pub struct World {
    pub(crate) g: Box<St>,
    pub(crate) d: Box<Dv>,
    pub(crate) x: Box<Scratch>,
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
        }
    }

    /// Makes this a world of `root` for the searching `seat` at world seed
    /// `ws`: the fork and the redeal, the list tag cleared, then the root's
    /// list checked against the world's. `Err` leaves the buffers holding a
    /// half-made world: discard them.
    pub fn build(
        &mut self,
        redeal: &mut Redeal,
        root: &Root<'_>,
        seat: u8,
        ws: u64,
    ) -> Result<Decision, Refuse> {
        redeal
            .world(root.g, root.d, &mut self.g, &mut self.d, seat, ws)
            .map_err(|_| Refuse::Mark)?;
        legal::clear_tag(&mut self.x.legal_tag);
        let dec = root.dec;
        let mut codes = [0u32; CODES];
        let n = list_codes(
            &mut self.g,
            &mut self.d,
            &mut self.x,
            root.program,
            &dec,
            &mut codes,
        );
        if codes.get(..n) != Some(root.codes) {
            return Err(Refuse::List);
        }
        Ok(dec)
    }

    /// A plain copy of the root's live bytes and `derived`, with no redeal:
    /// the store the base policy's answer at the root is read from when world
    /// 0 could not be made. Only reads follow.
    pub fn copy(&mut self, root: &Root<'_>) {
        fk::fork(root.g, root.d, &mut self.g, &mut self.d);
        legal::clear_tag(&mut self.x.legal_tag);
    }
}
