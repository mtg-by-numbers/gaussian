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
//!   identity, or a hidden owner's link record ([`Redeal::check_marks`]);
//! - **status**: every slot hidden from `seat` keeps the public status bits
//!   only (`seat_view::PUBLIC_STATUS`, the rule of `gx-blob::redact`);
//! - **frames**: the bit of every hidden slot in a `Choose` frame's picks and
//!   candidates and in a `Resolve` frame's set registers is cleared
//!   (`seat_view::redact_frames`, redact's rule; owner decision Q15);
//! - **left rows**: the creature of a left row of the combat table is cleared when
//!   it is hidden now (`seat_view::redact_left`, redact's rule);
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
//! A search reads the true root through this module only: `Truth`, the
//! root's store and `derived` inside [`Root`](crate::sim::Root), has fields
//! no other module can name, and `SeatRoot::of_root` is their one reader,
//! once per search. A refused root is still fenced whole, so the base answer
//! the search falls back to is read from a copy of it
//! ([`SeatRoot::dealable`] is `false`, and every world of it is refused).
//!
//! Kept as they are, each for a reason:
//! - the saved bytes of open undo records: a world may roll back a guard
//!   savepoint the root holds open, and the rollback must restore a whole
//!   store, so they are not zeroed as a seat blob's are (12 "Redact"). The
//!   records that would put hidden knowledge back are refused instead, from
//!   their headers and link owners ([`Redeal::check_marks`]). Over the 6,603
//!   seat roots of `pair --candidate search-tree-25 --field hbot --seeds
//!   1..4`, 191 held open records, in the seat, header (never the generator's
//!   bytes), order, pool and control regions only: none saved a hidden slot
//!   or a hidden owner's link;
//! - the LKI records: images of objects as they left a zone (CR 608.2h,
//!   603.10), on which 12 "Redact" states no rule. Over the same seat roots,
//!   56 held LKI rows, none imaged from or into a hand or a library and none
//!   of an object hidden from the seat now. A rule for them is a change to 12
//!   first.
//!
//! Cost: one fork, one walk of the slots, of the frames and of the links, one
//! sort per owner's hidden run, and one pull of the rows the sort dirtied.
//! Every buffer is allocated in [`SeatRoot::new`]; [`SeatRoot::of`] allocates
//! nothing.

use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{DerivedRegions, EmitDerived};
use gx_state::play::fork as n4;
use gx_state::play::scratch::Scratch;
use gx_state::play::store as lay;
use gx_view::derive::{self, DeriveError, Program, ViewId};
use gx_view::seat_view::{self, PUBLIC_STATUS};

use crate::clair::Sight;
use crate::determinise::{Dv, Redeal, Refused, St};
use crate::sim::Root;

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

/// The true root a driver hands a search, inside its [`Root`]: the live
/// store and its `derived`. Its fields are private to this module, so the
/// seat root is the one reader of the true store a search has.
#[derive(Clone, Copy)]
pub(crate) struct Truth<'a> {
    g: &'a St,
    d: &'a Dv,
}

impl<'a> Truth<'a> {
    /// The true root (`g`, `d`), for [`Root::new`].
    pub(crate) const fn new(g: &'a St, d: &'a Dv) -> Self {
        Self { g, d }
    }
}

/// A seat root: a store and `derived` holding what one seat may know.
pub struct SeatRoot {
    g: Box<St>,
    d: Box<Dv>,
    re: Redeal,
    seat: u8,
    lists: Lists,
    dealable: bool,
    /// True when built by [`Self::of`] (masked sight): open marks passed,
    /// hidden links are blanked, and `re` holds the canonical hidden runs,
    /// slots, and sorted `(unit, sr_slot)` keys for `g`.
    fenced: bool,
    /// True when `re`'s `pinned`/`riders`/`plain`/`hand` sets computed during
    /// [`Self::of`] are bit-identical for the resulting `(g, d)`.
    pinned_ready: bool,
    /// Monotonic counter bumped on every `of` / `of_root` rebuild so
    /// [`Redeal::world_of`] can cache per-root pinned sets and sorted units.
    stamp: u64,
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
            dealable: false,
            fenced: false,
            pinned_ready: false,
            stamp: 0,
        }
    }

    /// Monotonic stamp of the current seat root (0 before first build).
    pub(crate) fn stamp(&self) -> u64 {
        self.stamp
    }

    /// Whether this seat root was built via [`Self::of`] for `seat` and is
    /// dealable (hidden links already blanked, marks checked, sorted units cached).
    pub(crate) fn fenced_for(&self, seat: u8) -> bool {
        self.fenced && self.dealable && self.seat == seat
    }

    /// The internal `Redeal` holding cached `runs`/`dealt`/`sorted_units` (and
    /// `pinned`/`plain`/`hand` when the second flag is true).
    pub(crate) fn cached_redeal(&self) -> (&Redeal, bool) {
        (&self.re, self.pinned_ready)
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

    /// Whether worlds may be dealt from this root: the last [`Self::of`]
    /// returned `Ok`. A search deals none from a root that is not.
    pub fn dealable(&self) -> bool {
        self.dealable
    }

    /// Makes this the seat root a search of `root` reads, for the root's
    /// answering seat with exact lists ([`Self::of`]). A clairvoyant `sight`
    /// (`crate::clair`, research only) knows what the seat may not, by name:
    /// its seat root is the true root, copied whole, and its worlds are dealt
    /// by the sight as before.
    pub(crate) fn of_root(
        &mut self,
        root: &Root<'_>,
        sight: Sight,
        x: &mut Scratch,
    ) -> Result<Fenced, Unmade> {
        let Truth { g, d } = root.truth;
        if sight != Sight::Masked {
            n4::fork(g, d, &mut self.g, &mut self.d);
            self.seat = root.answerer();
            self.lists = Lists::Exact;
            self.dealable = true;
            self.fenced = false;
            self.pinned_ready = false;
            self.stamp = self.stamp.wrapping_add(1).max(1);
            return Ok(Fenced::default());
        }
        self.of((g, d), root.answerer(), Lists::Exact, &root.program, x)
    }

    /// Makes this the seat root of the true root (`g`, `d`) for `seat`, with
    /// list knowledge `lists`. The root's `derived` must be current for its
    /// store, as [`Redeal::world`] asks. A root refused as a world is
    /// ([`Unmade::Refused`]) is still fenced whole, so a copy of it may be
    /// read, but no world may be dealt from it ([`Self::dealable`]); after
    /// [`Unmade::Pull`] the buffers hold a half-made root: do not read them.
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
        self.dealable = false;
        self.fenced = false;
        self.pinned_ready = false;
        self.stamp = self.stamp.wrapping_add(1).max(1);
        let (sg, sd) = (&mut *self.g, &mut *self.d);
        n4::fork(g, d, sg, sd);
        let refused = self.re.check_marks(sg, seat).err();
        let status_cleared = clear_status(sg, sd, seat);
        let frame_bits =
            seat_view::redact_frames(&mut sg.frames, &sg.control, &sg.slots, seat, lay::N) as u32;
        seat_view::redact_left(&mut sg.combatants, &sg.slots, seat, lay::N);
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
        let (rows_moved, rows_marked, pin_ok) = self.re.mark_derived_checked((g, d), sd);
        if status_cleared > 0 {
            sd.regions().bump(STATUS_FACETS);
        }
        let mut all_fresh = true;
        for v in PULLED {
            if !matches!(
                derive::pull(sg, sd, book, x, v).map_err(Unmade::Pull)?,
                derive::Pull::Fresh
            ) {
                all_fresh = false;
            }
        }
        if let Some(why) = refused {
            return Err(Unmade::Refused(why));
        }
        self.dealable = true;
        self.fenced = true;
        self.pinned_ready = pin_ok
            && status_cleared == 0
            && links_blanked == 0
            && rows_marked == 0
            && all_fresh
            && self.re.riders_empty();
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
    // Past the high-water mark every slot is free, and a free slot is not
    // hidden (`hidden` needs a live one).
    let hi = usize::from(g.header.slot_high);
    for (i, s) in g.slots.iter_mut().enumerate().take(hi) {
        if seat_view::hidden(s, seat, lay::N) && s.status & !PUBLIC_STATUS != 0 {
            s.status &= PUBLIC_STATUS;
            dr.set_dirty_slot(i, STATUS_FACETS);
            k += 1;
        }
    }
    k
}
