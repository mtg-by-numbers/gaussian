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
use gx_state::store::d01_store_identity_zones::{CounterCell, Seat, SeatFacts, Slot};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeEntry, CeRecord, ChEntry};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d11_copy_faces::Patch;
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

/// Word index in `derived.generations` (0..64 facet-word range, unused by any
/// facet) of the `ce` output generation: one more each time a `ce` refresh
/// changes `ce_entries` or `ce_orders`. Views that depend on `ce` stamp this
/// word, not `ce`'s own generation, so a quiet `ce` refresh leaves them fresh.
pub const CE_OUT_WORD: usize = 63;
const _: () = assert!(gx_state::event::facet::COUNT <= CE_OUT_WORD && CE_OUT_WORD < 64);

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
        let [ce, chars, trig, repl, sba, mana, cast, seat] = &SPECS;
        match self {
            ViewId::Ce => ce,
            ViewId::Chars => chars,
            ViewId::TrigIndex => trig,
            ViewId::ReplIndex => repl,
            ViewId::SbaCand => sba,
            ViewId::ManaPotential => mana,
            ViewId::CastCand => cast,
            ViewId::SeatView => seat,
        }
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
    /// Store facets it reads per seat (cleared via `take_seat`).
    pub seat_inputs: FacetSet,
    /// Header-level store facets that invalidate the view without holding
    /// per-seat dirty bits (e.g. `SEAT_STATUS` for `Facts.left` in `chars`).
    pub header_inputs: FacetSet,
    /// Whether its refresh exists. A view not built reads nothing and
    /// reports [`DeriveError::NotBuilt`] when pulled.
    pub built: bool,
}

impl Spec {
    /// Every store facet the view reads, on slots, seats or the header.
    pub const fn inputs(&self) -> FacetSet {
        self.slot_inputs | self.seat_inputs | self.header_inputs
    }
}

const fn stub(id: ViewId, name: &'static str, deps: u8) -> Spec {
    Spec {
        id,
        name,
        deps,
        slot_inputs: 0,
        seat_inputs: 0,
        header_inputs: 0,
        built: false,
    }
}

mod specs;
pub use specs::{SPECS, dependents, is_fresh, sealed, stamp, stamps_fresh, takeable};
use specs::{dependents_of, takeable_fresh};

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

/// The life total seat `seat` started the game with (CR 103.4, 119.1): the one place it is read.
pub fn start_life(facts: &[SeatFacts], seat: usize) -> Option<i32> {
    facts.get(seat).map(|f| i32::from(f.start_life))
}

/// The unspent mana of seat `seat`, of every type and whatever it may be spent on (CR 106.4).
pub fn unspent(f: &Facts<'_>, seat: usize) -> u32 {
    use gx_state::event::mana;
    // Engine point (CR 106.4): wrong, only plain mana counts.
    let plain = gx_state::mutant::on("unspent-mana-counts-plain-only");
    f.seats.get(seat).map_or(0, |s| {
        let cells = (0..mana::CELLS).map(|i| mana::cell(&s.mana_pool, i));
        let counts = cells.filter(|&c| !plain || mana::class(mana::key_of(c)) == 0);
        counts.map(|c| u32::from(mana::count(c))).sum()
    })
}

/// The store fields the built views read, borrowed from one store.
pub struct Facts<'a> {
    /// Seat count N of the layout (zone ids are sized by it).
    pub n: usize,
    /// Seats in this game (13-seat-header byte 0, set by `GameSetup`; N
    /// while it is 0). Seats from here to N are unused and never lose
    /// (CR 704.5a reads players).
    pub n_seats: usize,
    /// The seat records.
    pub seats: &'a [Seat],
    /// The seat facts records (`gx_state::facts`): the recorded starting life
    /// total (`START_LIFE`) a condition over it reads (CR 103.4, 119.1).
    pub seat_facts: &'a [SeatFacts],
    /// The seats' this-turn tally rows (`history`, ids `gx_state::event::tally`)
    /// a static's turn-history condition reads (CR 500.4, 611.3a).
    pub history: &'a [[u16; gx_state::event::tally::COUNT]],
    /// Commander damage `[victim][2 x owner + index]`, flattened by victim (13).
    pub cmd_damage: &'a [u8],
    /// The header's left mask (13-seat-header: seats that have left the game).
    pub left: u8,
    /// The active seat (13-seat-header byte 2).
    pub active: u8,
    /// The current step id of the turn plan (CR 500.1).
    pub step: u8,
    /// The format row (13-seat-header byte 6, `gx-prog::format`), set by
    /// `GameSetup` before any check reads it.
    pub format: u8,
    /// The slots (01): `ce`, `chars` and `repl_index` sources.
    pub slots: &'a [Slot],
    /// The store's slot high-water mark (01 "Slot high-water mark"), at most S.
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
    /// The facts word of each slot (`gx_state::facts`, D-ARCH1): `repl_index`
    /// reads the unearth fact here.
    pub slot_facts: &'a [u64],
    /// The linked-ability records (05): `chars` and `ce` read chosen and riot marks here.
    pub links: &'a [LinkedAbilityRecord],
    /// The linked-ability free mask (set = free).
    pub links_free: &'a [u32],
    /// The counter spill pool (01): kinds past a slot's three inline cells.
    pub counter_spill: &'a [CounterCell],
    /// The header's generator state (03): the legal list's store key folds
    /// it in, so another game's state copied into the buffer misses (04).
    pub rng: &'a [u8; 32],
    /// The header's next timestamp (CR 613.7): folded into the same key.
    pub next_ts: u32,
    /// The LKI records (01, D17): a stack ability reads its departed
    /// source's here (CR 113.7a, 608.2h).
    pub lki: &'a [gx_state::store::d01_store_identity_zones::Lki],
    /// The combat of the store (10), asked by what a combat status or a combat filter reads, and its stickers
    /// ([`Self::stickers`]): one reference, as every refresh builds these facts and few read it.
    pub fight: &'a dyn crate::chars::Fight,
    /// The copy-exception patch pool (11): layer 0 and sublayer 1a walk a
    /// `CopyVal`'s patch chain here (CR 707.9b).
    pub patches: &'a [Patch],
    /// The pile pool: melded and merged permanents (11, CR 713, 731).
    pub piles: &'a [gx_state::store::d11_copy_faces::Pile],
    /// The patch pool free mask (set = free), and whether some patch adds a card's abilities
    /// ([`Facts::any_part`]).
    pub patches_free: &'a [u32],
}

impl Facts<'_> {
    /// Whether some object has the abilities of more than one card (CR 702.140e, 707.2).
    #[inline(always)]
    pub fn any_part(&self) -> bool {
        gx_state::event::emit::patch::any_part(self.patches_free)
    }

    /// The slot an ObjRef names, if it still resolves (CR 400.7).
    pub fn resolve(&self, r: u32) -> Option<usize> {
        gx_state::store::resolve(self.slots, ObjRef::from_u32(r)).map(usize::from)
    }
}

/// A store derive reads.
pub trait Source {
    /// The fields views read.
    fn facts(&self) -> Facts<'_>;

    /// The shield pool's free mask (set = free) and rows (07), without building
    /// [`Facts`]: a caller that reads only these pays two loads.
    fn shields_live(&self) -> (&[u32], &[gx_state::store::d07_replacement::Shield]) {
        let f = self.facts();
        (f.shields_free, f.shields)
    }

    /// The active seat (13-seat-header byte 2), without building [`Facts`].
    #[inline]
    fn active_seat(&self) -> u8 {
        self.facts().active
    }

    /// The step of the turn (the plan's cursor, CR 500.1), without building [`Facts`].
    #[inline]
    fn step(&self) -> u8 {
        self.facts().step
    }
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
    /// The `mana_potential` region (05): its first [`crate::act_sets::bytes`]
    /// bytes hold the per-seat activation sets (three per seat) and the
    /// three ability-mask bytes per slot that `sba_cand`'s refresh keeps
    /// ([`crate::act_sets`]), followed by `N` per-seat `SeatSupply` records
    /// ([`crate::mana_potential`]).
    pub mana_potential: &'a mut [u8],
    /// The `cast_cand` region (05): `N` per-seat `ListingMemo` records
    /// ([`crate::cast_cand`]).
    pub cast_cand: &'a mut [u8],
    /// `chars`: one 48-byte `ChEntry` per slot (06).
    pub chars: &'a mut [u8],
    /// `chars` spill: entry 0 is the pool header (the u16 high-water mark at
    /// bytes 0-1, 0 for an empty pool), then 16-byte `ChSpill` entries (06).
    pub chars_spill: &'a mut [u8],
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
    /// The `cast_cand` region (see [`Parts::cast_cand`]).
    pub cast_cand: &'a [u8],
    /// `chars`.
    pub chars: &'a [u8],
    /// `chars` spill (see [`Parts::chars_spill`]).
    pub chars_spill: &'a [u8],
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

pub use layouts::{ReplBuf, WalkParts};

/// The `Scratch` regions the walk uses (D2), borrowed from the caller's buffer.
pub struct WorkParts<'a> {
    /// Working `ChEntry` per slot.
    pub walk: &'a mut [ChEntry],
    /// Started bits per effect id (CR 613.6): S/2 bits.
    pub started: &'a mut [u32],
    /// Walk-made entries (06 "Statics made mid-walk"): 64 entries.
    pub walk_made: &'a mut [CeEntry; 64],
    /// 64 slot sets of S/32 words, flattened (set 0 is R; rest are fixed sets).
    pub sets: &'a mut [u32],
    /// Layer-6 grant records (06 "Granted abilities"): word 0 is count.
    pub grants: &'a mut [u32],
    /// Replacement batch backing, taken for one `Rows` scope and returned on exit.
    pub repl: Option<ReplBuf<'a>>,
}

/// A `Scratch` the walk works in (D2).
pub trait Work {
    /// Its walk regions.
    fn work(&mut self) -> WorkParts<'_>;
    /// Walk-only regions for a derive pull (omits `repl`, never read by views).
    #[inline]
    fn walk_parts(&mut self) -> WalkParts<'_> {
        let w = self.work();
        WalkParts {
            walk: w.walk,
            started: w.started,
            walk_made: w.walk_made,
            sets: w.sets,
            grants: w.grants,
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

pub(crate) mod dynamic;
mod layouts;
pub mod links_seen;
mod quiet;
pub use dynamic::{DYN, fresh_by_mask, fresh_or_answered};
pub use quiet::{CE_RECORDS, CE_SEEN, REPL_SEEN, TRIG_SEEN, has};
pub(crate) use quiet::{any_dirty, any_dirty_mask, any_owed, members, owed_within, put, seen_sum};

// ---------------------------------------------------------------- stamps

pub(crate) fn set_view_generation(dr: &mut DerivedRegions<'_>, v: usize, g: u32) {
    let at = 4 * (64 + v);
    if v < VIEWS
        && let Some(b) = dr.generations.get_mut(at..at + 4)
    {
        b.copy_from_slice(&g.to_le_bytes());
    }
}

/// The `ce` output generation ([`CE_OUT_WORD`]): bumped only when a `ce`
/// refresh actually changes `ce_entries` or `ce_orders`.
#[inline]
pub(crate) fn ce_out_generation(dr: &DerivedRegions<'_>) -> u32 {
    dr.generation(CE_OUT_WORD)
}

/// Bumps the `ce` output generation ([`CE_OUT_WORD`]) by one (D11).
#[inline]
pub(crate) fn bump_ce_out(dr: &mut DerivedRegions<'_>) {
    let at = 4 * CE_OUT_WORD;
    let next = dr.generation(CE_OUT_WORD).wrapping_add(1);
    if let Some(b) = dr.generations.get_mut(at..at + 4) {
        b.copy_from_slice(&next.to_le_bytes());
    }
}

/// The owed-set index of view `v` (gx-state `OWED_VIEWS`), if it has one:
/// `trig_index` 0, `repl_index` 1, `sba_cand` 2.
pub const fn owed_index(v: ViewId) -> Option<usize> {
    match v {
        ViewId::TrigIndex => Some(0),
        ViewId::ReplIndex => Some(1),
        ViewId::SbaCand => Some(2),
        _ => None,
    }
}

const fn compute_closure(v: ViewId) -> u8 {
    let mut m = v.bit();
    let mut rest: &[Spec] = &SPECS;
    while let [head @ .., s] = rest {
        if m & s.id.bit() != 0 {
            m |= s.deps;
        }
        rest = head;
    }
    m
}

/// The views `v` needs, itself included: its dependency closure.
#[inline(always)]
pub const fn closure(v: ViewId) -> u8 {
    match v {
        ViewId::Ce => const { compute_closure(ViewId::Ce) },
        ViewId::Chars => const { compute_closure(ViewId::Chars) },
        ViewId::TrigIndex => const { compute_closure(ViewId::TrigIndex) },
        ViewId::ReplIndex => const { compute_closure(ViewId::ReplIndex) },
        ViewId::SbaCand => const { compute_closure(ViewId::SbaCand) },
        ViewId::ManaPotential => const { compute_closure(ViewId::ManaPotential) },
        ViewId::CastCand => const { compute_closure(ViewId::CastCand) },
        ViewId::SeatView => const { compute_closure(ViewId::SeatView) },
    }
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
    /// The caller's `Scratch` walk regions.
    pub work: &'p mut WalkParts<'a>,
    /// True when the view was never built in this epoch: every entry is
    /// rebuilt from zero (F5).
    pub full: bool,
    /// Seat facets the refresh may take after re-testing a seat.
    pub take_seat: FacetSet,
    /// Slot facets the refresh may take after re-testing a slot.
    pub take_slot: FacetSet,
}

/// Checks that the store, `derived` and `Scratch` agree on N and S and that
/// every region has its ledger length (F4). Inlined into `pull` so fixed-size
/// store/derived/scratch layouts constant-fold their length checks.
#[inline(always)]
fn check(facts: &Facts<'_>, parts: &Parts<'_>, work: &WalkParts<'_>) -> Result<(), DeriveError> {
    let s = parts.dr.s;
    let ok = facts.n == parts.n
        && facts.slots.len() == s
        && parts.chars.len() == ChEntry::SIZE * s
        && parts.chars_spill.len() == 16 * (s / 2)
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

/// Refreshes view `v` if stale, after its dependencies (D4; 06 "Flow").
/// A failed refresh leaves `v` stale (F4).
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
    let mask = d.fresh_mask();
    // CR 613.5: the layers are applied continually, so a built `chars` is
    // never read stale.
    if need & ViewId::Chars.bit() != 0
        && view_generation(&*d, ViewId::Chars) != 0
        && gx_state::mutant::on("layers-not-reapplied")
    {
        return Ok(Pull::Fresh);
    }
    let dyn_ce = dynamic::is_active(need, mask);
    if !dyn_ce && need & !BUILT == 0 && mask & u32::from(need) == u32::from(need) {
        return Ok(Pull::Fresh);
    }
    if dyn_ce {
        return dynamic::pull(g, d, prog, w, (need, mask));
    }
    run::<false, _, _, _, _>(g, d, prog, w, (need, mask))
}

#[cold]
#[inline(never)]
fn first_unbuilt(need: u8) -> DeriveError {
    for x in ViewId::ALL {
        if need & x.bit() != 0 && !x.spec().built {
            return DeriveError::NotBuilt(x);
        }
    }
    DeriveError::NotBuilt(ViewId::SeatView)
}

/// The refresh of a [`pull`] that found something stale; `DYN_CE`: beside a
/// live dynamic condition.
#[inline(always)]
fn run<const DYN_CE: bool, G, D, P, W>(
    g: &G,
    d: &mut D,
    prog: &P,
    w: &mut W,
    (need, mask): (u8, u32),
) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    let facts = g.facts();
    let mut parts = d.parts();
    let mut work = w.walk_parts();
    check(&facts, &parts, &work)?;
    parts.dr.raise_high(facts.slot_high);
    if need & !BUILT != 0 {
        return Err(first_unbuilt(need));
    }
    let mut views = 0u8;
    let mut moved = 0u8;
    let res = if DYN_CE {
        dynamic::refresh(
            &facts,
            &mut parts,
            prog,
            &mut work,
            need,
            mask,
            (&mut views, &mut moved),
        )
    } else {
        refresh_closure(
            &facts,
            &mut parts,
            prog,
            &mut work,
            need,
            false,
            (&mut views, &mut moved),
        )
    };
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
/// refreshed view in `views`; returns the entries re-tested. `ce_moved`: `ce`'s
/// entries changed though `chars`' stamp did not (a dynamic condition on a
/// seat's life, CR 611.3a), so `chars` is not skipped.
fn refresh_closure<'a>(
    facts: &Facts<'_>,
    parts: &mut Parts<'a>,
    prog: &dyn Program,
    work: &mut WalkParts<'a>,
    need: u8,
    ce_moved: bool,
    (views, moved): (&mut u8, &mut u8),
) -> Result<u32, DeriveError> {
    let mut entries = 0u32;
    let mut fresh = parts.dr.fresh() as u8;
    let mut rem = need & !fresh;
    while rem != 0 {
        let i = rem.trailing_zeros() as usize;
        rem &= rem - 1;
        let Some(spec) = SPECS.get(i) else {
            continue;
        };
        let x = spec.id;
        let now = specs::stamp_in(&parts.dr, spec);
        let cur = parts.dr.view_generation(i);
        if !(ce_moved && x == ViewId::Chars) && cur != 0 && cur == sealed(now) {
            fresh |= x.bit();
            continue;
        }
        let full = cur == 0 || parts.dr.rebuild_owed(i);
        let take_seat = if spec.seat_inputs != 0 {
            takeable_fresh(&parts.dr, fresh, x, spec.seat_inputs, true)
        } else {
            0
        };
        let take_slot = if spec.slot_inputs != 0 {
            takeable_fresh(&parts.dr, fresh, x, spec.slot_inputs, false)
        } else {
            0
        };
        let prev_out = match x {
            ViewId::Ce => ce_out_generation(&parts.dr),
            ViewId::Chars => parts.dr.view_generation(CHARS_OUT),
            _ => 0,
        };
        let mut r = Refresh {
            facts,
            parts: &mut *parts,
            prog,
            work: &mut *work,
            full,
            take_seat,
            take_slot,
        };
        let got = match x {
            ViewId::Ce => crate::ce::refresh(&mut r),
            ViewId::Chars => crate::chars::refresh(&mut r),
            ViewId::ReplIndex => crate::repl_index::refresh(&mut r),
            ViewId::TrigIndex => crate::trig_index::refresh(&mut r),
            ViewId::SbaCand => crate::sba_cand::refresh(&mut r),
            other => return Err(DeriveError::NotBuilt(other)),
        };
        match got {
            Ok(n) => {
                entries += n;
                parts.dr.rebuilt(i);
            }
            Err(e) => {
                // The region may be half written: the next pull rebuilds it.
                parts.dr.owe_rebuild(i);
                return Err(e);
            }
        }
        set_view_generation(&mut parts.dr, i, sealed(now));
        if x == ViewId::Chars {
            dynamic::take_read(parts, facts, prog);
        }
        fresh |= x.bit();
        *views |= x.bit();
        let output_moved = match x {
            ViewId::Ce => ce_out_generation(&parts.dr) != prev_out,
            ViewId::Chars => parts.dr.view_generation(CHARS_OUT) != prev_out,
            _ => true,
        };
        if output_moved {
            *moved |= x.bit();
            let deps = dependents(i);
            fresh &= !deps;
            rem |= need & deps;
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

/// The seat bit of seat `s` in a u8 seat mask, or 0 past eight seats (F3).
pub const fn seat_bit(s: usize) -> u8 {
    if s < 8 { 1 << s } else { 0 }
}
