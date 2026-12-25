//! `gx-core::control::phasing::attached`: everything attached to one permanent, directly or
//! through another attachment, at any depth and in any number: what phases out and in with it
//! (CR 702.26g).
//!
//! The walk goes along the store's own links, host before attachment, and keeps no list. The
//! caller says after each one whether to go on to what is attached to it ([`Attached::enter`]).
//!
//! Cost: nothing for a permanent with no attachment but one load; else each attachment costs one
//! walk along its host's chain up to itself.

use gx_state::event::emit::attached_to;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{ObjRef, resolve};

/// A walk over what is attached to `root`.
pub(crate) struct Attached {
    root: usize,
    /// The one the walk is at.
    at: usize,
    /// Whether what is attached to `at` comes next.
    into: bool,
    /// Whether the permanent phases out, not in; how many were found. For the wrong engines.
    out: bool,
    seen: u8,
}

impl Attached {
    /// The walk over what is attached to the permanent in slot `root`, which phases out or in.
    pub(crate) fn to(root: usize, out: bool) -> Self {
        Self {
            root,
            at: root,
            into: true,
            out,
            seen: 0,
        }
    }

    /// What is attached to the one [`Self::next`] gave last comes next.
    pub(crate) fn enter(&mut self) {
        self.into = !one_level_point(self.out);
    }

    /// The next attachment's slot. A ring of links ends at `root`: only a ring through `root`
    /// can be reached from it, as each permanent has one host.
    pub(crate) fn next(&mut self, slots: &[Slot]) -> Option<usize> {
        let root = self.root;
        let mut below = core::mem::take(&mut self.into)
            .then(|| attached_to(slots, self.at).find(|&x| x != root))
            .flatten();
        while below.is_none() {
            if self.at == root {
                return None;
            }
            let was = self.at;
            let host = slots.get(was)?.attached;
            self.at = usize::from(resolve(slots, ObjRef::from_u32(host))?);
            below = attached_to(slots, self.at)
                .skip_while(|&x| x != was)
                .skip(1)
                .find(|&x| x != root);
        }
        self.at = below?;
        self.seen = self.seen.saturating_add(1);
        (!few_point(self.out, self.seen)).then_some(self.at)
    }
}

/// Engine points (CR 702.26g): wrong, only what is attached to the permanent itself phases out
/// (`out`) or in with it, not what is attached to that.
fn one_level_point(out: bool) -> bool {
    if out {
        gx_state::mutant::on("phasing-out-one-level")
    } else {
        gx_state::mutant::on("phasing-in-one-level")
    }
}

/// Engine points (CR 702.26g): wrong, no more than 16 attachments phase out, or 8 in.
fn few_point(out: bool, seen: u8) -> bool {
    if out {
        seen > 16 && gx_state::mutant::on("phasing-out-sixteen-attachments")
    } else {
        seen > 8 && gx_state::mutant::on("phasing-in-eight-attachments")
    }
}
