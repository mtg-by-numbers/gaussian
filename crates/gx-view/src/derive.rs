//! `gx-view::derive`: pull-based refresh in dependency order.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Flow", "Incremental
//! behaviour"), [03-events-journal.md](../../../docs/hld/03-events-journal.md)
//! ("Incremental behaviour"), [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md)
//! (dirty bits and generations); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! `emit` only marks (D4): it sets dirty facets on the slots and seats it wrote
//! and bumps each written facet's generation. Nothing is recomputed until a
//! view is read. [`pull`] then refreshes the view, after the views it depends
//! on, in [`ViewId`] order (`ce`, `chars`, then indexes and candidate views; D4).
//!
//! A view is **stale** when it was never built in this game epoch (its view
//! generation is 0, D11) or when its **input stamp** differs from the one it
//! stored at its last refresh. The stamp is the wrapping sum of the
//! generations of the view's input facets: generations only go up (D11), and
//! every set-dirty of `emit` and `rollback` bumps the same facets, so an
//! unchanged stamp means no input was written since the refresh. A fresh view
//! costs one stamp compare and does no work.
//!
//! Dirty bits are shared by every view. A refresh takes (clears) a facet's
//! dirty bits only when every other built view that reads that facet is fresh
//! too, so no reader misses a write. A bit left set is re-tested by its
//! readers at their next refresh, which is harmless: a refresh recomputes from
//! the store.
//!
//! Views not built yet are listed with their slot in the dependency order and
//! report [`DeriveError::NotBuilt`]. Nothing here allocates.

use gx_state::event::facet::FacetSet;
use gx_state::event::{DerivedRegions, emit::VIEWS};
use gx_state::store::d01_store_identity_zones::{Seat, Slot};
use gx_state::store::d07_replacement::Shield;

/// A view, numbered in dependency order (D4): a view depends only on views
/// with a lower id. The id is also the view's generation index in `derived`.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewId {
    /// The continuous effect set (06).
    Ce = 0,
    /// Characteristics and signatures (06).
    Chars = 1,
    /// Trigger buckets (08).
    TrigIndex = 2,
    /// Replacement buckets (07).
    ReplIndex = 3,
    /// State-based action candidates (09).
    SbaCand = 4,
    /// What each seat could pay (05).
    ManaPotential = 5,
    /// Castable and activatable candidates (05).
    CastCand = 6,
    /// What each seat may know (12).
    SeatView = 7,
}

/// Views in the module map.
pub const COUNT: usize = 8;

impl ViewId {
    /// Every view, in dependency order.
    pub const ALL: [ViewId; COUNT] = [
        ViewId::Ce,
        ViewId::Chars,
        ViewId::TrigIndex,
        ViewId::ReplIndex,
        ViewId::SbaCand,
        ViewId::ManaPotential,
        ViewId::CastCand,
        ViewId::SeatView,
    ];

    /// The bit of this view in a view mask.
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }

    /// This view's spec row.
    pub const fn spec(self) -> &'static Spec {
        &SPECS[self as usize]
    }
}

/// One view's place in derive: what it depends on and which store facets it
/// reads on slots and on seats.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// The view.
    pub id: ViewId,
    /// Its module-map name.
    pub name: &'static str,
    /// Views it reads, as a mask of [`ViewId::bit`]; all with lower ids.
    pub deps: u8,
    /// Store facets it reads per slot.
    pub slot_inputs: FacetSet,
    /// Store facets it reads per seat.
    pub seat_inputs: FacetSet,
    /// Whether its refresh exists. A view not built reads nothing and
    /// reports [`DeriveError::NotBuilt`] when pulled.
    pub built: bool,
}

impl Spec {
    /// Every store facet the view reads, on slots or seats.
    pub const fn inputs(&self) -> FacetSet {
        self.slot_inputs | self.seat_inputs
    }
}

const fn stub(id: ViewId, name: &'static str, deps: u8) -> Spec {
    Spec {
        id,
        name,
        deps,
        slot_inputs: 0,
        seat_inputs: 0,
        built: false,
    }
}

/// The views of the module map, in dependency order (D4; 00-overview).
/// `sba_cand` holds only its seat checks today, which read no
/// characteristics, so it depends on nothing yet; its object checks will add
/// `chars` (09 "Read-sets and write-sets").
pub const SPECS: [Spec; COUNT] = [
    stub(ViewId::Ce, "ce", 0),
    stub(ViewId::Chars, "chars", ViewId::Ce.bit()),
    stub(
        ViewId::TrigIndex,
        "trig_index",
        ViewId::Ce.bit() | ViewId::Chars.bit(),
    ),
    // `repl_index` reads its sources' abilities through `repl_index::stub`
    // until `chars` is built; it then depends on `ce` and `chars` (07).
    Spec {
        id: ViewId::ReplIndex,
        name: "repl_index",
        deps: 0,
        slot_inputs: crate::repl_index::SLOT_INPUTS,
        seat_inputs: crate::repl_index::SEAT_INPUTS,
        built: true,
    },
    Spec {
        id: ViewId::SbaCand,
        name: "sba_cand",
        deps: 0,
        slot_inputs: 0,
        seat_inputs: crate::sba_cand::SEAT_INPUTS,
        built: true,
    },
    stub(ViewId::ManaPotential, "mana_potential", ViewId::Chars.bit()),
    stub(ViewId::CastCand, "cast_cand", ViewId::Chars.bit()),
    stub(ViewId::SeatView, "seat_view", ViewId::Chars.bit()),
];

const _: () = {
    let mut i = 0;
    while i < COUNT {
        assert!(SPECS[i].id as usize == i);
        // Dependency order: every dependency has a lower id.
        assert!((SPECS[i].deps as u32) >> i == 0);
        // A view not built reads nothing, so it never holds a dirty bit back.
        assert!(SPECS[i].built || SPECS[i].inputs() == 0);
        i += 1;
    }
    // View generations and stamps fit the 16 view generations (D11).
    assert!(2 * COUNT <= VIEWS);
};

/// Why a pull did nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeriveError {
    /// The view, or a view it depends on, has no refresh yet.
    NotBuilt(ViewId),
    /// The store and `derived` are for different seat counts.
    Mismatch,
}

/// What a pull did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pull {
    /// Nothing: the view and its dependencies were fresh (one stamp compare each).
    Fresh,
    /// Views refreshed (a [`ViewId::bit`] mask) and entries re-tested.
    Refreshed {
        /// The views that refreshed.
        views: u8,
        /// Slots and seats re-tested, summed over those views.
        entries: u32,
    },
}

// ---------------------------------------------------------------- inputs

/// The store fields the built views read, borrowed from one store.
pub struct Facts<'a> {
    /// Seat count N.
    pub n: usize,
    /// The seat records.
    pub seats: &'a [Seat],
    /// Commander damage `[victim][2 x owner + index]`, flattened by victim (13).
    pub cmd_damage: &'a [u8],
    /// The header's left mask (13-seat-header: seats that have left the game).
    pub left: u8,
    /// The slots (01), for `repl_index` sources.
    pub slots: &'a [Slot],
    /// The prevention shields (07, D1).
    pub shields: &'a [Shield],
    /// The shield free mask (set = free).
    pub shields_free: &'a [u32],
}

/// A store derive reads.
pub trait Source {
    /// The fields views read.
    fn facts(&self) -> Facts<'_>;
}

/// The `derived` regions views write, borrowed from one `derived`.
pub struct Parts<'a> {
    /// Seat count N.
    pub n: usize,
    /// Dirty bits and generations (gx-state).
    pub dr: DerivedRegions<'a>,
    /// The `sba_cand` region (09).
    pub sba_cand: &'a mut [u8],
    /// The `repl_index` region (07).
    pub repl_index: &'a mut [u8],
}

/// A `derived` buffer derive refreshes.
pub trait Buffer {
    /// Its regions.
    fn parts(&mut self) -> Parts<'_>;
}

/// Header byte of the left mask (13-seat-header.toml: `left` at byte 4).
const LEFT_AT: usize = 4;

macro_rules! layout {
    ($m:ident) => {
        impl Source for gx_state::store::$m::Store {
            fn facts(&self) -> Facts<'_> {
                Facts {
                    n: gx_state::store::$m::N,
                    seats: &self.seats,
                    cmd_damage: self.cmd_damage.as_flattened(),
                    left: self.header.seat_fields[LEFT_AT],
                    slots: &self.slots,
                    shields: &self.shields,
                    shields_free: &self.shields_free,
                }
            }
        }
        impl Buffer for gx_state::store::$m::Derived {
            fn parts(&mut self) -> Parts<'_> {
                Parts {
                    n: gx_state::store::$m::N,
                    dr: DerivedRegions {
                        dirty: &mut self.dirty,
                        generations: &mut self.generations,
                        s: gx_state::store::$m::S,
                    },
                    sba_cand: &mut self.sba_cand,
                    repl_index: &mut self.repl_index,
                }
            }
        }
    };
}
layout!(n4);
layout!(n8);

// ---------------------------------------------------------------- stamps

/// Generation index of view `v`'s input stamp: the view generations after
/// the module map's views (D11 reserves 16; 8 are views).
const fn stamp_index(v: ViewId) -> usize {
    64 + COUNT + v as usize
}

/// The input stamp of `spec` now: the wrapping sum of its input facets' generations.
pub fn stamp(dr: &DerivedRegions<'_>, spec: &Spec) -> u32 {
    let mut m = spec.inputs();
    let mut sum = 0u32;
    while m != 0 {
        sum = sum.wrapping_add(dr.generation(m.trailing_zeros() as usize));
        m &= m - 1;
    }
    sum
}

/// The stamp `v` stored at its last refresh.
pub fn stored_stamp(dr: &DerivedRegions<'_>, v: ViewId) -> u32 {
    dr.generation(stamp_index(v))
}

fn set_stamp(dr: &mut DerivedRegions<'_>, v: ViewId, g: u32) {
    let at = 4 * stamp_index(v);
    if let Some(b) = dr.generations.get_mut(at..at + 4) {
        b.copy_from_slice(&g.to_le_bytes());
    }
}

/// Whether `v` is fresh: built in this epoch and no input written since.
pub fn is_fresh(dr: &DerivedRegions<'_>, v: ViewId) -> bool {
    let spec = v.spec();
    dr.view_generation(v as usize) != 0 && stored_stamp(dr, v) == stamp(dr, spec)
}

/// Facets of `inputs` whose dirty bits `v` may take now: those no other
/// built, stale view reads.
pub fn takeable(dr: &DerivedRegions<'_>, v: ViewId, inputs: FacetSet) -> FacetSet {
    let mut t = inputs;
    for w in ViewId::ALL {
        if w != v && w.spec().built && w.spec().inputs() & t != 0 && !is_fresh(dr, w) {
            t &= !w.spec().inputs();
        }
    }
    t
}

/// The views `v` needs, itself included: its dependency closure.
pub const fn closure(v: ViewId) -> u8 {
    let mut m = v.bit();
    let mut i = COUNT;
    while i > 0 {
        i -= 1;
        if m & (1 << i) != 0 {
            m |= SPECS[i].deps;
        }
    }
    m
}

// ---------------------------------------------------------------- pull

/// A refresh's context, handed to one view's refresh.
pub struct Refresh<'p, 'a, 'f> {
    /// The store's fields.
    pub facts: &'p Facts<'f>,
    /// `derived`'s regions.
    pub parts: &'p mut Parts<'a>,
    /// True when the view was never built in this epoch: every entry is re-tested.
    pub full: bool,
    /// Seat facets the refresh may take after re-testing a seat.
    pub take_seat: FacetSet,
    /// Slot facets the refresh may take after re-testing a slot.
    pub take_slot: FacetSet,
}

/// Refreshes view `v` if stale, after the views it depends on, in dependency
/// order (D4; 06 "Flow"). Returns what it did. The views' read access is
/// their own modules' (`sba_cand::read`); this only brings them current.
pub fn pull<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    v: ViewId,
) -> Result<Pull, DeriveError> {
    let facts = g.facts();
    let mut parts = d.parts();
    if facts.n != parts.n {
        return Err(DeriveError::Mismatch);
    }
    let need = closure(v);
    for w in ViewId::ALL {
        if need & w.bit() != 0 && !w.spec().built {
            return Err(DeriveError::NotBuilt(w));
        }
    }
    let (mut views, mut entries) = (0u8, 0u32);
    for w in ViewId::ALL {
        if need & w.bit() == 0 || is_fresh(&parts.dr, w) {
            continue;
        }
        let spec = w.spec();
        let now = stamp(&parts.dr, spec);
        let full = parts.dr.view_generation(w as usize) == 0;
        let take_seat = takeable(&parts.dr, w, spec.seat_inputs);
        let take_slot = takeable(&parts.dr, w, spec.slot_inputs);
        let mut r = Refresh {
            facts: &facts,
            parts: &mut parts,
            full,
            take_seat,
            take_slot,
        };
        entries += match w {
            ViewId::SbaCand => crate::sba_cand::refresh(&mut r),
            ViewId::ReplIndex => crate::repl_index::refresh(&mut r),
            other => return Err(DeriveError::NotBuilt(other)),
        };
        set_stamp(&mut parts.dr, w, now);
        parts.dr.bump_view(w as usize);
        if parts.dr.view_generation(w as usize) == 0 {
            // A u32 wrap: skip 0, which means "never built" (D11).
            parts.dr.bump_view(w as usize);
        }
        views |= w.bit();
    }
    Ok(if views == 0 {
        Pull::Fresh
    } else {
        Pull::Refreshed { views, entries }
    })
}

/// View `v`'s generation: bumped by each refresh, 0 until the first (D11).
pub fn view_generation<D: Buffer + ?Sized>(d: &mut D, v: ViewId) -> u32 {
    d.parts().dr.view_generation(v as usize)
}
