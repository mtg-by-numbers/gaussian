//! `gx-core::act::entering::exceptions`: the copy exceptions an entering object is read with (CR 707.9b, 614.12).
//!
//! An exception that is made together with a token is a patch the store has only once the batch is written. Until
//! then its row in the batch says what it holds.

use gx_state::event::emit::patch::{MAX_PATCHES, patch_from_row};
use gx_state::event::{Event, EventKind as K};
use gx_state::store::d11_copy_faces::Patch;

/// The patch a permanent enters with (`0`: none), and the row of the batch that makes it, if one does.
#[derive(Clone, Copy)]
pub(crate) struct Exceptions {
    id: u8,
    new: Option<Patch>,
}

impl Exceptions {
    pub(super) const NONE: Self = Self { id: 0, new: None };

    /// Patch `id`, which a row of `rows` may make.
    pub(super) fn named(rows: &[Event], id: u8) -> Self {
        // Engine point (CR 707.9b, wrong): an exception made with the token itself is not read.
        if id == 0 || gx_state::mutant::on("entry-reads-no-new-exception") {
            return Self { id, new: None };
        }
        let makes = |r: &&Event| r.event_kind() == Some(K::PatchAdd) && r.c() == u32::from(id);
        let new = rows.iter().find(makes).and_then(patch_from_row);
        Self { id, new }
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
        if let Some(to) = now.get_mut(usize::from(self.id) - 1) {
            *to = new;
        }
        read(now.get(..all.len()).unwrap_or(all))
    }
}
