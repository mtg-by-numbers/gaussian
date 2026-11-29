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
//! **Stamps.** A view's **input stamp** is the wrapping sum of the generations
//! of its input facets and of the views it depends on (F1: a refreshed `ce`
//! makes `chars` stale). A refresh sets the view's generation to the sealed
//! stamp, `stamp + 1` (never 0, which means "never built in this epoch", D11).
//! The view is fresh when its generation equals the sealed stamp now: one
//! sum and one compare, no work. Generations and stamps only go up (D11), so
//! a view's generation does too; it moves by more than one per refresh.
//! Because the generation holds the stamp, no second slot is spent on it:
//! of `derived`'s 16 view generations (D11), 8 are views, one is the `chars`
//! epoch ([`CHARS_EPOCH`], 06 "Data"), one the `chars` output generation
//! ([`CHARS_OUT`]), one gx-state's record-write count ([`CE_RECORDS`]),
//! three the seen words of the quiet refreshes ([`CE_SEEN`], [`TRIG_SEEN`],
//! [`REPL_SEEN`]), one gx-state's slot high-water mark (`SLOT_HIGH`, 01
//! "Slot high-water mark") and one the fresh mask (F8).

pub use crate::ce::part::{NoProgram, Program};
use gx_state::event::facet::FacetSet;
use gx_state::event::{
    DerivedRegions,
    emit::{FRESH_WORD, VIEW_READS, VIEWS},
};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Seat, Slot};
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::d07_replacement::Shield;
use gx_state::zone::ZoneHeader;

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

/// View-generation index of the `chars` epoch (06 "Data": bumped when a
/// slot's 16-bit `gen` wraps; readers compare (epoch, `gen`)).
pub const CHARS_EPOCH: usize = COUNT;

/// View-generation index of the `chars` output generation (06 "Incremental
/// behaviour"): one more each time a `chars` refresh changes a chars field of
/// some entry. Views that depend on `chars` stamp this word, not `chars`'
/// own generation, so a refresh that moved nothing (a tap) leaves them fresh.
pub const CHARS_OUT: usize = COUNT + 1;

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
/// `chars` (09 "Read-sets and write-sets"). `cast_cand` reads `chars` and
/// each seat's `mana_potential` (05 "Flow", F2).
pub const SPECS: [Spec; COUNT] = [
    Spec {
        id: ViewId::Ce,
        name: "ce",
        deps: 0,
        slot_inputs: crate::ce::SLOT_INPUTS,
        seat_inputs: 0,
        built: true,
    },
    Spec {
        id: ViewId::Chars,
        name: "chars",
        deps: ViewId::Ce.bit(),
        slot_inputs: crate::chars::SLOT_INPUTS,
        seat_inputs: 0,
        built: true,
    },
    // `trig_index` depends on `ce` and `chars` (08); its sources' triggered
    // abilities are read through `trig_index::stub` until `chars` carries them.
    Spec {
        id: ViewId::TrigIndex,
        name: "trig_index",
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::trig_index::SLOT_INPUTS,
        seat_inputs: crate::trig_index::SEAT_INPUTS,
        built: true,
    },
    // `repl_index` depends on `ce` and `chars` (07). Its sources' abilities
    // are still read through `repl_index::stub` until `chars` carries them.
    Spec {
        id: ViewId::ReplIndex,
        name: "repl_index",
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::repl_index::SLOT_INPUTS,
        seat_inputs: crate::repl_index::SEAT_INPUTS,
        built: true,
    },
    Spec {
        id: ViewId::SbaCand,
        name: "sba_cand",
        // The object checks read `chars` (09 "Read-sets and write-sets").
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::sba_cand::SLOT_INPUTS,
        seat_inputs: crate::sba_cand::SEAT_INPUTS,
        built: true,
    },
    stub(ViewId::ManaPotential, "mana_potential", ViewId::Chars.bit()),
    stub(
        ViewId::CastCand,
        "cast_cand",
        ViewId::Chars.bit() | ViewId::ManaPotential.bit(),
    ),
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
    // View generations, the chars epoch and the fresh mask fit the 16 view
    // generations (D11) without overlapping.
    assert!(CHARS_EPOCH < FRESH_WORD && FRESH_WORD < VIEWS);
    assert!(CHARS_OUT < FRESH_WORD && CHARS_OUT != CHARS_EPOCH);
    assert!(CE_RECORDS == CHARS_OUT + 1 && CE_SEEN == CE_RECORDS + 1);
    assert!(TRIG_SEEN == CE_SEEN + 1 && REPL_SEEN == TRIG_SEEN + 1);
    assert!(REPL_SEEN < FRESH_WORD);
    assert!(gx_state::event::emit::SLOT_HIGH == REPL_SEEN + 1);
    assert!(gx_state::event::emit::SLOT_HIGH < FRESH_WORD);
    // gx-state's table of what each view reads (the fresh mask's source,
    // 03 "Incremental behaviour") is exactly these specs' inputs.
    let (mut reads, mut specs): (&[FacetSet], &[Spec]) = (&VIEW_READS, &SPECS);
    while let [r, reads_tail @ ..] = reads {
        let mine = match specs {
            [s, specs_tail @ ..] => {
                specs = specs_tail;
                s.inputs()
            }
            [] => 0,
        };
        assert!(*r == mine);
        reads = reads_tail;
    }
};

/// The views whose refresh exists, as a [`ViewId::bit`] mask.
pub const BUILT: u8 = {
    let mut m = 0u8;
    let mut rest: &[Spec] = &SPECS;
    while let [s, tail @ ..] = rest {
        if s.built {
            m |= s.id.bit();
        }
        rest = tail;
    }
    m
};

/// The views that read view `v`'s output, directly or through others: what
/// a refresh of `v` makes stale (F1).
pub const fn dependents(v: usize) -> u8 {
    let mut m = 0u8;
    let mut rest: &[Spec] = &SPECS;
    while let [s, tail @ ..] = rest {
        if s.id as usize != v && closure(s.id) & (1 << v) != 0 {
            m |= s.id.bit();
        }
        rest = tail;
    }
    m
}

/// The dependents of every view in mask `views`.
const fn dependents_of(views: u8) -> u8 {
    let mut m = 0u8;
    let mut i = 0;
    while i < COUNT {
        if views & (1 << i) != 0 {
            m |= dependents(i);
        }
        i += 1;
    }
    m
}

/// Why a pull did nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeriveError {
    /// The view, or a view it depends on, has no refresh yet.
    NotBuilt(ViewId),
    /// The store and `derived` (or `Scratch`) are for different seat or slot
    /// counts, or a region has the wrong length (F4).
    Mismatch,
    /// A declared capacity stall (06 "Cost and allocation"): the view's pool ran out.
    Capacity(ViewId),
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
    /// Seat count N of the layout (zone ids are sized by it).
    pub n: usize,
    /// Seats in this game (13-seat-header byte 0, set by `GameSetup`; N
    /// while it is 0). Seats from here to N are unused and never lose
    /// (CR 704.5a reads players, REVIEW-main F5).
    pub n_seats: usize,
    /// The seat records.
    pub seats: &'a [Seat],
    /// Commander damage `[victim][2 x owner + index]`, flattened by victim (13).
    pub cmd_damage: &'a [u8],
    /// The header's left mask (13-seat-header: seats that have left the game).
    pub left: u8,
    /// The active seat (13-seat-header byte 2).
    pub active: u8,
    /// The format row (13-seat-header byte 6, `gx-prog::format`), set by
    /// `GameSetup` before any check reads it.
    pub format: u8,
    /// The slots (01): `ce`, `chars` and `repl_index` sources.
    pub slots: &'a [Slot],
    /// The store's slot high-water mark (01 "Slot high-water mark"), at
    /// most S: every slot at or past it is a never-used free slot, so a
    /// rebuild that collects from live slots stops there.
    pub slot_high: usize,
    /// The `ce` records (06).
    pub ce: &'a [CeRecord],
    /// The `ce` record free mask (set = free).
    pub ce_free: &'a [u32],
    /// The locked sets, flattened (16 sets of S/32 words).
    pub locked: &'a [u32],
    /// The order array.
    pub order: &'a [u16],
    /// The zone headers.
    pub zones: &'a [ZoneHeader],
    /// Zone number to header index.
    pub index: &'a [u8; 256],
    /// The prevention shields (07, D1).
    pub shields: &'a [Shield],
    /// The shield free mask (set = free).
    pub shields_free: &'a [u32],
    /// The delayed trigger records (08, D1): `trig_index` sources.
    pub delayed: &'a [gx_state::store::d08_triggers::Delayed],
    /// The delayed free mask (set = free).
    pub delayed_free: &'a [u32],
    /// The counter spill pool (01): kinds past a slot's three inline cells.
    pub counter_spill: &'a [CounterCell],
    /// The header's generator state (03): the legal list's store key folds
    /// it in, so another game's state copied into the buffer misses (04).
    pub rng: &'a [u8; 32],
    /// The header's next timestamp (CR 613.7): folded into the same key.
    pub next_ts: u32,
}

impl Facts<'_> {
    /// The slot an ObjRef names, if it still resolves (CR 400.7).
    pub fn resolve(&self, r: u32) -> Option<usize> {
        gx_state::store::resolve(self.slots, ObjRef::from_u32(r)).map(usize::from)
    }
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
    /// The `trig_index` region (08).
    pub trig_index: &'a mut [u8],
    /// The `mana_potential` region (05): its first `2 x N x S/8` bytes hold
    /// the per-seat activation sets `sba_cand`'s refresh keeps
    /// ([`crate::act_sets`]).
    pub mana_potential: &'a mut [u8],
    /// `chars`: one 48-byte `ChEntry` per slot (06).
    pub chars: &'a mut [u8],
    /// `ce` entries: 32 bytes each, S/2 of them (06).
    pub ce_entries: &'a mut [u8],
    /// `ce` orders and read index: 14 bytes per entry (06); `ce` keeps its header here.
    pub ce_orders: &'a mut [u8],
}

/// A shared read of `derived` (F7): what readers of a current view borrow.
pub struct View<'a> {
    /// Seat count N.
    pub n: usize,
    /// Slot count S.
    pub s: usize,
    /// u32 generations: 64 facets, then 16 views.
    pub generations: &'a [u8],
    /// The `sba_cand` region.
    pub sba_cand: &'a [u8],
    /// The `repl_index` region.
    pub repl_index: &'a [u8],
    /// The `trig_index` region.
    pub trig_index: &'a [u8],
    /// The `mana_potential` region (see [`Parts::mana_potential`]).
    pub mana_potential: &'a [u8],
    /// `chars`.
    pub chars: &'a [u8],
    /// `ce` entries.
    pub ce_entries: &'a [u8],
    /// `ce` orders and header.
    pub ce_orders: &'a [u8],
}

impl View<'_> {
    /// View-generation slot `v` (0 to 15).
    pub fn view_generation(&self, v: usize) -> u32 {
        let at = 4 * (64 + v);
        let mut w = [0u8; 4];
        if v < VIEWS
            && let Some(b) = self.generations.get(at..at + 4)
        {
            w.copy_from_slice(b);
        }
        u32::from_le_bytes(w)
    }
}

/// A `derived` buffer derive refreshes.
pub trait Buffer {
    /// Its regions, for a refresh.
    fn parts(&mut self) -> Parts<'_>;
    /// Its regions, for a read.
    fn view(&self) -> View<'_>;
    /// The fresh mask (gx-state `FRESH_WORD`): one word load.
    fn fresh_mask(&self) -> u32 {
        self.view().view_generation(FRESH_WORD)
    }
}

/// The `Scratch` regions the walk uses (D2), borrowed from the caller's buffer.
pub struct WorkParts<'a> {
    /// Working `ChEntry` per slot.
    pub walk: &'a mut [ChEntry],
    /// Started bits per effect id (CR 613.6): S/2 bits.
    pub started: &'a mut [u32],
    /// 64 slot sets of S/32 words, flattened: set 0 is R; the rest hold the
    /// fixed members of started multi-part effects.
    pub sets: &'a mut [u32],
}

/// A `Scratch` the walk works in (D2).
pub trait Work {
    /// Its walk regions.
    fn work(&mut self) -> WorkParts<'_>;
}

/// A caller that has split its `Scratch` (exec's staging beside the walk)
/// hands the walk regions on as they are.
impl Work for WorkParts<'_> {
    fn work(&mut self) -> WorkParts<'_> {
        WorkParts {
            walk: &mut *self.walk,
            started: &mut *self.started,
            sets: &mut *self.sets,
        }
    }
}

/// The program and the walk regions as one value (F6), for callers that
/// carry them down to a pull (gx-core `act` and `replace`).
pub struct PullCx<'a> {
    /// The program.
    pub prog: &'a dyn Program,
    /// The caller's `Scratch` walk regions.
    pub work: WorkParts<'a>,
}

impl<'a> PullCx<'a> {
    /// Program `prog` and the walk regions of `w`.
    pub fn new<W: Work + ?Sized>(prog: &'a dyn Program, w: &'a mut W) -> Self {
        Self {
            prog,
            work: w.work(),
        }
    }

    /// Pulls view `v` with this program and walk (see [`pull`]).
    pub fn pull<G, D>(&mut self, g: &G, d: &mut D, v: ViewId) -> Result<Pull, DeriveError>
    where
        G: Source + ?Sized,
        D: Buffer + ?Sized,
    {
        pull(g, d, &self.prog, &mut self.work, v)
    }
}

mod layouts;
mod quiet;
pub use quiet::{CE_RECORDS, CE_SEEN, REPL_SEEN, TRIG_SEEN};
pub(crate) use quiet::{any_dirty, seen_sum};

// ---------------------------------------------------------------- stamps

/// The input stamp of `spec` now: the wrapping sum of its input facets'
/// generations and its dependencies' view generations (F1).
pub fn stamp(dr: &DerivedRegions<'_>, spec: &Spec) -> u32 {
    let mut m = spec.inputs();
    let mut sum = 0u32;
    while m != 0 {
        sum = sum.wrapping_add(dr.generation(m.trailing_zeros() as usize));
        m &= m - 1;
    }
    let mut deps = spec.deps;
    while deps != 0 {
        // A `chars` dependent reads what `chars` holds, not when it last ran.
        let d = match deps.trailing_zeros() as usize {
            c if c == ViewId::Chars as usize => CHARS_OUT,
            d => d,
        };
        sum = sum.wrapping_add(dr.view_generation(d));
        deps &= deps - 1;
    }
    sum
}

/// The generation a view refreshed at stamp `s` holds: `s + 1`, never 0.
pub const fn sealed(s: u32) -> u32 {
    match s.wrapping_add(1) {
        0 => 1,
        g => g,
    }
}

pub(crate) fn set_view_generation(dr: &mut DerivedRegions<'_>, v: usize, g: u32) {
    let at = 4 * (64 + v);
    if v < VIEWS
        && let Some(b) = dr.generations.get_mut(at..at + 4)
    {
        b.copy_from_slice(&g.to_le_bytes());
    }
}

/// Whether `v` itself is fresh: built in this epoch and no input or direct
/// dependency's generation changed since its refresh (F1). A dependency may
/// still be stale; [`pull`] walks the closure in order.
fn own_fresh(dr: &DerivedRegions<'_>, v: ViewId) -> bool {
    let g = dr.view_generation(v as usize);
    g != 0 && g == sealed(stamp(dr, v.spec()))
}

/// Whether a read of `v` now is current: `v` and every view it depends on are
/// fresh, so [`pull`] of `v` would do nothing (F8).
pub fn is_fresh(dr: &DerivedRegions<'_>, v: ViewId) -> bool {
    let need = closure(v);
    if dr.fresh() & u32::from(need) == u32::from(need) {
        return true;
    }
    ViewId::ALL
        .iter()
        .all(|&x| need & x.bit() == 0 || own_fresh(dr, x))
}

/// Facets of `inputs` whose slot (`seat` false) or seat (`seat` true) dirty
/// bits `v` may take now: those no other built view reads on the same side
/// while stale. A view never built yet does a full refresh from the store
/// and reads no dirty bit, so it holds none back (F9).
pub fn takeable(dr: &DerivedRegions<'_>, v: ViewId, inputs: FacetSet, seat: bool) -> FacetSet {
    let mut t = inputs;
    for w in ViewId::ALL {
        let spec = w.spec();
        let reads = if seat {
            spec.seat_inputs
        } else {
            spec.slot_inputs
        };
        if w != v
            && spec.built
            && reads & t != 0
            && dr.view_generation(w as usize) != 0
            && !own_fresh(dr, w)
        {
            t &= !reads;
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
    /// The program.
    pub prog: &'p dyn Program,
    /// The caller's `Scratch` regions.
    pub work: &'p mut WorkParts<'p>,
    /// True when the view was never built in this epoch: every entry is
    /// rebuilt from zero (F5).
    pub full: bool,
    /// Seat facets the refresh may take after re-testing a seat.
    pub take_seat: FacetSet,
    /// Slot facets the refresh may take after re-testing a slot.
    pub take_slot: FacetSet,
}

/// Checks that the store, `derived` and `Scratch` agree on N and S and that
/// every region has its ledger length (F4).
fn check(facts: &Facts<'_>, parts: &Parts<'_>, work: &WorkParts<'_>) -> Result<(), DeriveError> {
    let s = parts.dr.s;
    let ok = facts.n == parts.n
        && facts.slots.len() == s
        && parts.chars.len() == ChEntry::SIZE * s
        && parts.mana_potential.len() >= crate::act_sets::bytes(facts.n, s)
        && parts.ce_entries.len() == 32 * (s / 2)
        && parts.ce_orders.len() == 14 * (s / 2)
        && crate::sba_cand::region_fits(parts.sba_cand.len(), s)
        && crate::repl_index::Layout::of(parts.repl_index.len(), s).is_some()
        && crate::trig_index::region_fits(parts.trig_index.len(), s)
        && work.walk.len() == s
        && work.started.len() * 64 >= s
        && work.sets.len() == 64 * (s / 32)
        && parts.dr.dirty.len() >= 8 * (s + facts.n)
        && parts.dr.generations.len() >= 4 * (64 + VIEWS);
    if ok {
        Ok(())
    } else {
        Err(DeriveError::Mismatch)
    }
}

/// Refreshes view `v` if stale, after the views it depends on, in dependency
/// order (D4; 06 "Flow"). Returns what it did. A failed refresh leaves the
/// view stale (F4). Each view's module reads it after a pull
/// (`sba_cand::pull`, `chars::get`, `ce::entries`).
pub fn pull<G, D, P, W>(
    g: &G,
    d: &mut D,
    prog: &P,
    w: &mut W,
    v: ViewId,
) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    let need = closure(v);
    // The fresh mask (03 "Incremental behaviour"): one load and a test when
    // nothing `v` needs was bumped since its last pull.
    if need & !BUILT == 0 && d.fresh_mask() & u32::from(need) == u32::from(need) {
        return Ok(Pull::Fresh);
    }
    let facts = g.facts();
    let mut parts = d.parts();
    let work = w.work();
    check(&facts, &parts, &work)?;
    // `derived`'s mark covers the store's (a zeroed `derived` after a load
    // starts at 0): one compare (01 "Slot high-water mark").
    parts.dr.raise_high(facts.slot_high);
    for x in ViewId::ALL {
        if need & x.bit() != 0 && !x.spec().built {
            return Err(DeriveError::NotBuilt(x));
        }
    }
    let mut views = 0u8;
    let mut moved = 0u8;
    let res = refresh_closure(&facts, &mut parts, prog, work, need, &mut views, &mut moved);
    // A view whose output moved makes its dependents stale (F1); `need` is
    // fresh only when every view in it refreshed or was fresh.
    let fresh = parts.dr.fresh() & !u32::from(dependents_of(moved));
    parts.dr.set_fresh(match res {
        Ok(_) => fresh | u32::from(need),
        Err(_) => fresh,
    });
    let entries = res?;
    Ok(if views == 0 {
        Pull::Fresh
    } else {
        Pull::Refreshed { views, entries }
    })
}

/// Refreshes the stale views of `need` in dependency order, recording each
/// refreshed view in `views`; returns the entries re-tested.
fn refresh_closure(
    facts: &Facts<'_>,
    parts: &mut Parts<'_>,
    prog: &dyn Program,
    work: WorkParts<'_>,
    need: u8,
    views: &mut u8,
    moved: &mut u8,
) -> Result<u32, DeriveError> {
    let mut entries = 0u32;
    for x in ViewId::ALL {
        if need & x.bit() == 0 || own_fresh(&parts.dr, x) {
            continue;
        }
        let spec = x.spec();
        let now = stamp(&parts.dr, spec);
        let full = parts.dr.view_generation(x as usize) == 0;
        let take_seat = takeable(&parts.dr, x, spec.seat_inputs, true);
        let take_slot = takeable(&parts.dr, x, spec.slot_inputs, false);
        let mut wp = WorkParts {
            walk: &mut *work.walk,
            started: &mut *work.started,
            sets: &mut *work.sets,
        };
        let out = parts.dr.view_generation(CHARS_OUT);
        let mut r = Refresh {
            facts,
            parts: &mut *parts,
            prog,
            work: &mut wp,
            full,
            take_seat,
            take_slot,
        };
        entries += match x {
            ViewId::Ce => crate::ce::refresh(&mut r)?,
            ViewId::Chars => crate::chars::refresh(&mut r)?,
            ViewId::ReplIndex => crate::repl_index::refresh(&mut r)?,
            ViewId::TrigIndex => crate::trig_index::refresh(&mut r)?,
            ViewId::SbaCand => crate::sba_cand::refresh(&mut r)?,
            other => return Err(DeriveError::NotBuilt(other)),
        };
        set_view_generation(&mut parts.dr, x as usize, sealed(now));
        *views |= x.bit();
        if x != ViewId::Chars || parts.dr.view_generation(CHARS_OUT) != out {
            *moved |= x.bit();
        }
    }
    Ok(entries)
}

/// View `v`'s generation: the sealed stamp of its last refresh, 0 until the
/// first (D11). It only goes up.
pub fn view_generation<D: Buffer + ?Sized>(d: &D, v: ViewId) -> u32 {
    d.view().view_generation(v as usize)
}

/// The `chars` epoch (06 "Data").
pub fn chars_epoch<D: Buffer + ?Sized>(d: &D) -> u32 {
    d.view().view_generation(CHARS_EPOCH)
}

/// Bits `i` of a word set.
pub(crate) fn has(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

/// The set bits of a word set, ascending: a walk over R touches its members
/// only, a word at a time, instead of testing every slot.
pub(crate) fn members(words: &[u32]) -> impl Iterator<Item = usize> + '_ {
    words.iter().enumerate().flat_map(|(k, &w)| {
        let mut m = w;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let b = m.trailing_zeros() as usize;
            m &= m - 1;
            Some(32 * k + b)
        })
    })
}

/// Sets bit `i` of a word set.
pub(crate) fn put(words: &mut [u32], i: usize, on: bool) {
    if let Some(w) = words.get_mut(i / 32) {
        if on {
            *w |= 1 << (i % 32);
        } else {
            *w &= !(1 << (i % 32));
        }
    }
}

/// The seat bit of seat `s` in a u8 seat mask, or 0 past eight seats (F3).
pub const fn seat_bit(s: usize) -> u8 {
    if s < 8 { 1 << s } else { 0 }
}
