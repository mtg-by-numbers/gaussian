//! `gx-search::seat::root`: the seat root, the one sanctioned read of the true
//! store a search makes.
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md) ("Redact":
//! what a seat that does not know an object sees of it); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map) (`seat`).
//!
//! [`SeatRoot::of`] forks the true root once and leaves in its own buffers only
//! what searching seat `seat` may know, plus the list knowledge [`Lists`] names:
//! - **refused** as a world is: an open undo record holds a hidden slot's
//!   identity, or a hidden owner's link value ([`Redeal::check_marks`]);
//! - **status**: every slot hidden from `seat` keeps the public status bits
//!   only (`seat_view::PUBLIC_STATUS`, the rule of `gx-blob::redact`);
//! - **frames**: the bit of every hidden slot in a `Choose` frame's picks and
//!   candidates and in a `Resolve` frame's set registers is cleared
//!   (`seat_view::redact_frames`, redact's rule; owner decision Q15);
//! - **links**: the value of every linked-ability record whose owner is hidden
//!   is blanked ([`Redeal::blank_hidden_links`]);
//! - **generator**: the header's generator is zeroed (every world reseeds it);
//! - **identities** (`Lists::Exact`): each owner's hidden identity units are
//!   written back in ascending order over that owner's hidden slots in
//!   canonical order, so no arrangement of the true root survives; rows move
//!   or are marked as the deal does ([`Redeal::mark_derived`]), the slots whose
//!   status changed are marked too, and the views a world reads are pulled.
//!
//! The root is then a function of what `seat` may know and the hidden multiset
//! of each owner: the fairness test holds `of(R)` equal to `of(P+(R))`, where
//! `P+` shuffles hidden identities, rewrites hidden status bits, hidden frame
//! bits, hidden links and the generator. The multiset itself is kept on
//! purpose: [`Lists::Exact`] is the knowledge every search has today, named.
//!
//! Not cleared: the saved bytes of open undo records (a world may roll back a
//! guard savepoint the root holds open), and the LKI records.
//!
//! Cost: one fork, one walk of the slots, of the frames and of the links, one
//! sort per owner's hidden run, and one pull of the rows the sort dirtied.
//! Every buffer is allocated in [`SeatRoot::new`]; [`SeatRoot::of`] allocates
//! nothing.

use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{DerivedRegions, EmitDerived};
use gx_state::fork::n4;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_view::derive::{self, DeriveError, Program, ViewId};
use gx_view::seat_view::{self, PUBLIC_STATUS};

use crate::determinise::{Dv, Redeal, Refused, St};

/// What a seat root keeps of each owner's hidden cards (owner decision Q1: a
/// table setting, seat-overridable).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lists {
    /// Each owner's hidden multiset is the true remainder of its list: the
    /// seat knows every list exactly, as in a precon game. What every search
    /// does today, and the default. An `Inferred` mode (lists from the
    /// commander and an archetype) is reserved, not built.
    #[default]
    Exact,
}

impl Lists {
    /// Its name as a settings value.
    pub const fn name(self) -> &'static str {
        match self {
            Lists::Exact => "exact",
        }
    }
}

/// What one [`SeatRoot::of`] did: the reports the fence counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Fenced {
    /// Slots hidden from the seat.
    pub hidden: u32,
    /// Of those, slots whose card the sort changed.
    pub moved: u32,
    /// Hidden slots that held a status bit past the public ones.
    pub status_cleared: u32,
    /// Hidden-slot bits cleared in `Choose` and `Resolve` frames.
    pub frame_bits: u32,
    /// Linked-ability records whose value was blanked.
    pub links_blanked: u32,
    /// Sorted slots that took the root's row of their card's old slot.
    pub rows_moved: u32,
    /// Sorted slots marked `CHARS_BASE` dirty instead.
    pub rows_marked: u32,
}

/// Why no seat root was made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unmade {
    /// The root refuses as a world would ([`Refused`]).
    Refused(Refused),
    /// A view could not be pulled current.
    Pull(DeriveError),
}

/// The facets a hidden slot's non-public status bits feed: face state
/// (flipped, transformed), the deathtouch flag, piles and the revealed bit.
const STATUS_FACETS: FacetSet =
    facet::CHARS_BASE | facet::DEATHTOUCHED | facet::PILE | facet::KNOWN;

/// The views a world reads from its root, pulled current after the edits.
const PULLED: [ViewId; 5] = [
    ViewId::Ce,
    ViewId::Chars,
    ViewId::TrigIndex,
    ViewId::ReplIndex,
    ViewId::SbaCand,
];

/// A seat root: a store and `derived` holding what one seat may know.
pub struct SeatRoot {
    g: Box<St>,
    d: Box<Dv>,
    re: Redeal,
    seat: u8,
    lists: Lists,
}

impl Default for SeatRoot {
    fn default() -> Self {
        Self::new()
    }
}

impl SeatRoot {
    /// The buffers: every allocation a seat root needs happens here.
    pub fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            re: Redeal::new(),
            seat: 0,
            lists: Lists::Exact,
        }
    }

    /// The store, as the seat may know it (after a successful [`Self::of`]).
    pub fn store(&self) -> &St {
        &self.g
    }

    /// The store's `derived`, the views a world reads current.
    pub fn derived(&self) -> &Dv {
        &self.d
    }

    /// The seat the last [`Self::of`] was made for.
    pub fn seat(&self) -> u8 {
        self.seat
    }

    /// The list knowledge the last [`Self::of`] kept.
    pub fn lists(&self) -> Lists {
        self.lists
    }

    /// Makes this the seat root of the true root (`g`, `d`) for `seat`, with
    /// list knowledge `lists`. The root's `derived` must be current for its
    /// store, as [`Redeal::world`] asks. On `Err` the buffers hold a half-made
    /// root: do not read them.
    pub fn of<P: Program>(
        &mut self,
        (g, d): (&St, &Dv),
        seat: u8,
        lists: Lists,
        book: &P,
        x: &mut Scratch,
    ) -> Result<Fenced, Unmade> {
        self.seat = seat;
        self.lists = lists;
        let (sg, sd) = (&mut *self.g, &mut *self.d);
        n4::fork(g, d, sg, sd);
        self.re.check_marks(sg, seat).map_err(Unmade::Refused)?;
        let status_cleared = clear_status(sg, sd, seat);
        let frame_bits =
            seat_view::redact_frames(&mut sg.frames, &sg.control, &sg.slots, seat, lay::N) as u32;
        let (hidden, moved) = match lists {
            Lists::Exact => self.re.sort_identities(sg, seat),
        };
        let mut h = sg.header();
        h.rng = [0; 32];
        sg.set_header(h);
        let links_blanked = self.re.blank_hidden_links(sg, seat);
        // A row moved from a slot whose status was cleared would carry the
        // old face: with any cleared, every sorted slot is marked instead.
        self.re.set_move_rows(status_cleared == 0);
        let (rows_moved, rows_marked) = self.re.mark_derived((g, d), sd);
        if status_cleared > 0 {
            sd.regions().bump(STATUS_FACETS);
        }
        for v in PULLED {
            derive::pull(sg, sd, book, x, v).map_err(Unmade::Pull)?;
        }
        Ok(Fenced {
            hidden,
            moved,
            status_cleared,
            frame_bits,
            links_blanked,
            rows_moved,
            rows_marked,
        })
    }
}

/// Keeps only the public status bits of every slot hidden from `seat`, and
/// marks the facets they feed dirty for each slot changed; returns how many.
fn clear_status(g: &mut St, d: &mut Dv, seat: u8) -> u32 {
    let mut dr: DerivedRegions<'_> = d.regions();
    let mut k = 0;
    for (i, s) in g.slots.iter_mut().enumerate() {
        if seat_view::hidden(s, seat, lay::N) && s.status & !PUBLIC_STATUS != 0 {
            s.status &= PUBLIC_STATUS;
            dr.set_dirty_slot(i, STATUS_FACETS);
            k += 1;
        }
    }
    k
}
