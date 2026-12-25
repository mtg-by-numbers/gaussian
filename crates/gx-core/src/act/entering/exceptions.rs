//! `gx-core::act::entering::exceptions`: the copy exceptions an entering object is read with (CR 707.9b, 614.12).
//!
//! An exception that is made together with a token is a patch the store has only once the batch is written. Until
//! then its row in the batch says what it holds. One that is made on top of another in the same batch (the mark of a
//! copy that has one face, over what the effect adds; CR 707.8a) names that one as its parent.

use gx_state::event::emit::patch::{MAX_PATCHES, patch_from_row};
use gx_state::event::{Event, EventKind as K};
use gx_state::store::d11_copy_faces::Patch;

/// The patch a permanent enters with (`0`: none), and the patch the batch makes for it, if it does.
#[derive(Clone, Copy)]
pub(crate) struct Exceptions {
    id: u8,
    new: Option<Patch>,
    /// The parent of `new`, if the batch makes that too. An effect makes at most these two.
    under: Option<Patch>,
}

/// The patch with `id` that a row of the batch makes.
fn made(rows: &[Event], id: u8) -> Option<Patch> {
    let makes = |r: &&Event| r.event_kind() == Some(K::PatchAdd) && r.c() == u32::from(id);
    rows.iter().find(makes).and_then(patch_from_row)
}

/// The parent of `new`, for a patch made on top of one of the same batch.
#[cold]
#[inline(never)]
fn below(rows: &[Event], new: &Patch) -> Option<Patch> {
    // Engine point (CR 707.9b, wrong): only the last of the exceptions made with the token is read.
    if gx_state::mutant::on("entry-reads-one-new-exception") {
        return None;
    }
    made(rows, new.parent)
}

impl Exceptions {
    pub(super) const NONE: Self = Self {
        id: 0,
        new: None,
        under: None,
    };

    /// Patch `id`, which a row of `rows` may make.
    pub(super) fn named(rows: &[Event], id: u8) -> Self {
        // Engine point (CR 707.9b, wrong): an exception made with the token itself is not read.
        if id == 0 || gx_state::mutant::on("entry-reads-no-new-exception") {
            return Self { id, ..Self::NONE };
        }
        let new = made(rows, id);
        let on_other = new.as_ref().filter(|p| p.parent != 0);
        let under = on_other.and_then(|p| below(rows, p));
        Self { id, new, under }
    }

    /// Those of the token that `mv` creates; none for any other move.
    pub(super) fn of(rows: &[Event], mv: &Event) -> Self {
        Self::named(rows, super::own::create_patch(mv))
    }

    /// The patch's id.
    pub(super) const fn id(&self) -> u8 {
        self.id
    }

    /// `read` over the store's patches `all` and the one the batch makes.
    pub(super) fn over<R>(&self, all: &[Patch], read: impl FnOnce(&[Patch]) -> R) -> R {
        match self.new {
            None => read(all),
            Some(new) => self.with_new(all, new, read),
        }
    }

    #[cold]
    #[inline(never)]
    fn with_new<R>(&self, all: &[Patch], new: Patch, read: impl FnOnce(&[Patch]) -> R) -> R {
        let mut now = [new; MAX_PATCHES];
        for (to, p) in now.iter_mut().zip(all) {
            *to = *p;
        }
        for (id, p) in [(self.id, Some(new)), (new.parent, self.under)] {
            if let (Some(p), Some(to)) = (
                p,
                usize::from(id).checked_sub(1).and_then(|i| now.get_mut(i)),
            ) {
                *to = p;
            }
        }
        read(now.get(..all.len()).unwrap_or(all))
    }
}
