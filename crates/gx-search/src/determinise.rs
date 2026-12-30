//! `gx-search::determinise`: a world is a fork of the search root, redealt by
//! what the searching seat `d` may know.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Redact");
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The contract of [`Redeal::world`], over the four-seat layout:
//! - **dealt**: the identity unit (card, face, copiable values, commander
//!   marker, subgame origin) of every slot hidden from `d`, redealt among the
//!   hidden slots of the same owner, from the sorted multiset;
//! - **re-seeded**: the header generator, so no world draws the real game's
//!   future shuffles or coin flips;
//! - **blanked**: the value of every linked-ability record whose owner is
//!   hidden from `d` (the rule `d`'s own blob gets);
//! - **marked**: a dealt library or hand slot whose pair passes
//!   `chars::adopt::row_moves` takes the root's row of its card's old slot;
//!   every other dealt slot's `CHARS_BASE` and every blanked owner's `LINK` are
//!   marked dirty, one generation more, so the views that read identity refresh;
//! - **drawn**: what another player secretly chose and `d` doesn't know (CR 101.4), evenly from the answers there
//!   can be, by who asked for the world ([`draw_answers`]: it needs the program); until then, and in a seat root, it is blank;
//! - **refused**: a root whose open undo records hold a hidden slot's earlier
//!   identity or a hidden owner's link record ([`Refused::MarkHoldsHidden`]).
//!
//! The two streams: world `w` of search seed `s` is `ws = stream(s, REDEAL, w)`
//! ([`world_seed`]); the deal draws from `Xoshiro256::from_seed(ws)` and the
//! world's header generator is `Xoshiro256::from_seed(child(ws, CHANCE))`.

mod answers;
mod deal;
mod marks;
mod memory;

pub use answers::{draw_answers, unseen_answer};
pub use memory::{BeliefPins, MAX_HAND_PINS, MAX_LIB_BOTTOM, MAX_LIB_TOP, ObservationMemory};

use crate::clair::Sight;

use gx_policy::seed::{self, tag};
use gx_state::event::emit::{SECRET_LINK, secret};
use gx_state::event::facet;
use gx_state::event::{DerivedRegions, EmitDerived, EmitStore};
use gx_state::play::fork as n4;
use gx_state::play::store as lay;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::relocate;
use gx_view::chars::adopt;
use gx_view::derive::{Buffer, Source};
use gx_view::seat_view;

/// The four-seat store.
pub type St = lay::Store;
/// The four-seat `derived`.
pub type Dv = lay::Derived;

/// World `w` of a search at `search_seed`: `stream(search_seed, REDEAL, w)`.
pub const fn world_seed(search_seed: u64, w: u32) -> u64 {
    seed::stream(search_seed, tag::REDEAL, w as u64)
}

/// What one [`Redeal::world`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Dealt {
    /// Slots hidden from the searching seat, all redealt.
    pub hidden: u32,
    /// Of those, slots whose card changed.
    pub moved: u32,
    /// Linked-ability records whose value was blanked.
    pub links_blanked: u32,
    /// Dealt slots that took the root's row of their card's old slot.
    pub rows_moved: u32,
    /// Dealt slots marked `CHARS_BASE` dirty instead.
    pub rows_marked: u32,
}

/// Why a root cannot be made into a world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// An open undo record holds a hidden slot's identity bytes (or a hidden
    /// owner's link record), or the record section cannot be read: a rollback
    /// in the world would put the true card back. The caller counts it and
    /// plays the base policy's answer.
    MarkHoldsHidden,
}

/// The world maker. Its buffers are fixed and allocated once, in
/// [`Redeal::new`]; [`Redeal::world`] allocates nothing.
pub struct Redeal {
    /// The slots dealt by the last deal: owner `t`'s run starts at `t x S`,
    /// in canonical order (zone header, then position).
    pub(crate) dealt: Box<[u16]>,
    /// Each run's length.
    pub(crate) runs: [usize; deal::OWNERS],
    /// How many cards of each run, its last ones, are an Attraction deck: dealt among themselves (CR 718.2).
    apart: [usize; deal::OWNERS],
    /// Before the sort, the identity units of the dealt slots but their
    /// origin, as keys; after a deal, the source slot of each dealt slot's
    /// unit (`heads[t x S + k]` was read from, `dealt[t x S + k]` written to).
    pub(crate) heads: Box<[u64]>,
    /// One run's sort keys: the whole unit, then its source slot.
    pub(crate) wide: Box<[u128]>,
    /// Cached sorted units per owner for the current seat root (`OWNERS * S`).
    pub(crate) sorted_units: Box<[u128]>,
    /// Owner slots of the links the last blank touched.
    pub(crate) link_owners: Box<[u16]>,
    pub(crate) n_links: usize,
    /// Whether the last pass over the links met a secret answer the seat doesn't know: each world draws it.
    pub(crate) secrets: bool,
    /// The root's pinned slots, for the last [`Self::mark_derived`].
    pub(crate) pinned: [u32; adopt::WORDS],
    /// The root's slots whose `ce` entries go with their card, with `pinned`.
    riders: [u32; adopt::WORDS],
    /// What `adopt::plain_slots` says of the root, with `pinned`.
    plain: [u32; adopt::WORDS],
    hand: [u32; adopt::WORDS],
    move_rows: bool,
    /// What is dealt: every hidden slot unless a clairvoyant search said
    /// otherwise ([`Self::set_sight`]).
    sight: Sight,
    /// Cache validity key for [`Self::world_of`] and [`Self::world_cached`].
    cache_stamp: u64,
    cache_seat: u8,
    cache_sight: Sight,
    cache_move_rows: bool,
    cache_pinned_ok: bool,
    cache_links_zero: bool,
    cache_external: bool,
    cache_hidden_unpinned: bool,
}

impl Default for Redeal {
    fn default() -> Self {
        Self::new()
    }
}

impl Redeal {
    /// The last deal's moves as (destination, source) slot pairs: the unit
    /// now in the destination was the source's in the root.
    pub fn dealt_pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.runs.iter().enumerate().flat_map(move |(t, &c)| {
            let run = t * lay::S..t * lay::S + c;
            let (d, h) = (self.dealt.get(run.clone()), self.heads.get(run));
            d.into_iter()
                .flatten()
                .zip(h.into_iter().flatten())
                .map(|(&d, &h)| (usize::from(d), h as usize))
        })
    }

    /// The buffers, sized from the four-seat slot count: the one allocation.
    pub fn new() -> Self {
        Self {
            dealt: vec![0; deal::OWNERS * lay::S].into_boxed_slice(),
            runs: [0; deal::OWNERS],
            apart: [0; deal::OWNERS],
            heads: vec![0; deal::OWNERS * lay::S].into_boxed_slice(),
            wide: vec![0; lay::S].into_boxed_slice(),
            sorted_units: vec![0; deal::OWNERS * lay::S].into_boxed_slice(),
            link_owners: vec![0; lay::S / 2].into_boxed_slice(),
            n_links: 0,
            secrets: false,
            pinned: [0; adopt::WORDS],
            riders: [0; adopt::WORDS],
            plain: [0; adopt::WORDS],
            hand: [0; adopt::WORDS],
            move_rows: true,
            sight: Sight::Masked,
            cache_stamp: 0,
            cache_seat: 0,
            cache_sight: Sight::Masked,
            cache_move_rows: true,
            cache_pinned_ok: false,
            cache_links_zero: false,
            cache_external: false,
            cache_hidden_unpinned: false,
        }
    }

    /// What [`Self::world`] deals (`crate::clair`): only a clairvoyant
    /// search sets anything but [`Sight::Masked`].
    pub(crate) fn set_sight(&mut self, sight: Sight) {
        self.sight = sight;
    }

    /// What [`Self::world`] deals: the seat root of a search with a
    /// clairvoyant sight is the true root (`seat::root`).
    pub(crate) fn sight(&self) -> Sight {
        self.sight
    }

    /// Whether `s` is dealt for `seat`: hidden from it, and under
    /// [`Sight::Hands`] not in a hand; nothing under [`Sight::Peek`]. The
    /// masked sight is [`seat_view::hidden`] itself.
    pub(crate) fn deals(&self, s: &Slot, seat: u8, n: usize) -> bool {
        match self.sight {
            Sight::Masked => seat_view::hidden(s, seat, n),
            Sight::Hands => {
                seat_view::hidden(s, seat, n) && !matches!(zone::kind(s.zone, n), ZoneKind::Hand)
            }
            Sight::Peek => false,
        }
    }

    /// Whether [`Self::mark_derived`] moves rows with their cards (the
    /// default) or marks every dealt slot (the reference path).
    pub fn set_move_rows(&mut self, on: bool) {
        self.move_rows = on;
    }

    /// Whether the last world dealt has an answer that a player chose secretly (CR 101.4): it is blank there, and
    /// [`draw_answers`] draws one that its question offers, for which it needs the program.
    pub const fn has_secrets(&self) -> bool {
        self.secrets
    }

    /// Makes (`g`, `d`) a world of the root (`root_g`, `root_d`) for searching
    /// seat `seat` and world seed `ws` (a search's root is its seat root,
    /// `seat::root`, never the true store): the fork, then [`Self::check_marks`],
    /// [`Self::deal_identities`], [`reseed_chance`],
    /// [`Self::blank_hidden_links`] and [`Self::mark_derived`], in that order.
    /// Precondition: the root's `derived` is current for the root store (true
    /// of any root maintained through `emit`); a store edited behind `emit`
    /// must have its `derived` rebuilt before it is a root.
    /// On `Err` the world buffers hold a half-made world: discard them.
    pub fn world(
        &mut self,
        root_g: &St,
        root_d: &Dv,
        g: &mut St,
        d: &mut Dv,
        seat: u8,
        ws: u64,
    ) -> Result<Dealt, Refused> {
        self.clear_cache();
        n4::fork(root_g, root_d, g, d);
        self.check_marks(g, seat)?;
        let (hidden, moved) = self.deal_identities(g, seat, ws);
        reseed_chance(g, ws);
        let links_blanked = self.blank_hidden_links(g, seat);
        let (rows_moved, rows_marked) = self.mark_derived((root_g, root_d), d);
        Ok(Dealt {
            hidden,
            moved,
            links_blanked,
            rows_moved,
            rows_marked,
        })
    }

    fn clear_cache(&mut self) {
        self.cache_stamp = 0;
        self.cache_external = false;
        self.cache_pinned_ok = false;
        self.cache_links_zero = false;
        self.cache_hidden_unpinned = false;
    }

    /// Like [`Self::world`], caching the per-root `pinned` bitset, sorted
    /// hidden identity units, and zero-hidden-links status under a
    /// caller-supplied `cache_stamp` (`0` disables caching). The caller must
    /// supply a distinct non-zero `cache_stamp` whenever `root` changes.
    /// Bit-identical to [`Self::world`].
    pub fn world_cached(
        &mut self,
        cache_stamp: u64,
        (root_g, root_d): (&St, &Dv),
        (g, d): (&mut St, &mut Dv),
        seat: u8,
        ws: u64,
    ) -> Result<Dealt, Refused> {
        if cache_stamp == 0 {
            return self.world(root_g, root_d, g, d, seat, ws);
        }
        let hit = self.cache_external
            && self.cache_stamp == cache_stamp
            && self.cache_seat == seat
            && self.cache_sight == self.sight
            && self.cache_move_rows == self.move_rows;
        n4::fork(root_g, root_d, g, d);
        let (hidden, moved) = if hit {
            self.deal_from_cache(g, ws, None)
        } else {
            self.clear_cache();
            self.check_marks(g, seat)?;
            self.deal_identities_cached(g, seat, ws, None)
        };
        reseed_chance(g, ws);
        let links_blanked = if hit && self.cache_links_zero {
            self.n_links = 0;
            0
        } else {
            self.blank_hidden_links(g, seat)
        };
        let (rows_moved, rows_marked) = if hit {
            self.mark_derived_with((root_g, root_d), d, self.cache_pinned_ok)
        } else {
            let mv = self.move_rows && self.pin(root_g, d);
            self.cache_stamp = cache_stamp;
            self.cache_seat = seat;
            self.cache_sight = self.sight;
            self.cache_move_rows = self.move_rows;
            self.cache_pinned_ok = mv;
            self.cache_links_zero = links_blanked == 0;
            self.cache_external = true;
            self.cache_hidden_unpinned = mv && links_blanked == 0 && self.compute_hidden_unpinned();
            self.mark_derived_with((root_g, root_d), d, mv)
        };
        Ok(Dealt {
            hidden,
            moved,
            links_blanked,
            rows_moved,
            rows_marked,
        })
    }

    /// True when the last [`Self::world_cached`] call succeeded with row
    /// moving enabled, blanked no hidden links, and verified that no dealt
    /// hidden slot is in `pinned` or `riders` (no hidden card has any CE,
    /// static, trigger, replacement, locked scope, granted ability, or
    /// dirty/owed view entry).
    #[inline]
    pub fn hidden_all_unpinned(&self) -> bool {
        self.cache_external
            && self.cache_pinned_ok
            && self.cache_hidden_unpinned
            && self.cache_sight == self.sight
            && self.cache_move_rows == self.move_rows
    }

    fn compute_hidden_unpinned(&self) -> bool {
        for (t, &c) in self.runs.iter().enumerate() {
            let run = &self.dealt[t * lay::S..t * lay::S + c];
            for &slot in run {
                let s = usize::from(slot);
                let word = s / 32;
                let bit = 1u32 << (s % 32);
                if (self.pinned[word] | self.riders[word]) & bit != 0 {
                    return false;
                }
            }
        }
        true
    }

    /// Like [`Self::world`], caching the per-root `pinned` bitset and sorted
    /// hidden identity units across repeated worlds of the same [`SeatRoot`].
    pub fn world_of(
        &mut self,
        sr: &crate::seat::root::SeatRoot,
        g: &mut St,
        d: &mut Dv,
        seat: u8,
        ws: u64,
    ) -> Result<Dealt, Refused> {
        self.world_of_inner(sr, (g, d), seat, ws, None)
    }

    /// Like [`Self::world_of`], constrained by `pins` ([`ObservationMemory`]):
    /// remembered hand cards and known library positions stay fixed, falling
    /// back cleanly on stale pins. Zero allocation.
    pub fn world_of_pinned(
        &mut self,
        sr: &crate::seat::root::SeatRoot,
        g: &mut St,
        d: &mut Dv,
        seat: u8,
        ws: u64,
        pins: &ObservationMemory,
    ) -> Result<Dealt, Refused> {
        self.world_of_inner(sr, (g, d), seat, ws, (!pins.is_empty()).then_some(pins))
    }

    fn world_of_inner(
        &mut self,
        sr: &crate::seat::root::SeatRoot,
        (g, d): (&mut St, &mut Dv),
        seat: u8,
        ws: u64,
        pins: Option<&ObservationMemory>,
    ) -> Result<Dealt, Refused> {
        let (root_g, root_d) = (sr.store(), sr.derived());
        let stamp = sr.stamp();
        let fenced = sr.fenced_for(seat) && self.sight == Sight::Masked;
        let hit = !self.cache_external
            && stamp != 0
            && self.cache_stamp == stamp
            && self.cache_seat == seat
            && self.cache_sight == self.sight
            && self.cache_move_rows == self.move_rows;
        n4::fork(root_g, root_d, g, d);
        let (hidden, moved) = if hit {
            self.deal_from_cache(g, ws, pins)
        } else if fenced {
            self.clear_cache();
            // `SeatRoot::of` already verified open marks and sorted each
            // owner's hidden units for `sr.store()`: reuse them directly.
            let (cached, _) = sr.cached_redeal();
            self.copy_sorted_from(cached);
            self.deal_from_cache(g, ws, pins)
        } else {
            self.clear_cache();
            self.check_marks(g, seat)?;
            self.deal_identities_cached(g, seat, ws, pins)
        };
        reseed_chance(g, ws);
        // `SeatRoot::of` already blanked hidden links for `seat` and pulled
        // all views, so a masked world of a fenced seat root needs no link pass.
        let links_blanked = if fenced {
            self.n_links = 0;
            self.secrets = sr.cached_redeal().0.secrets;
            0
        } else {
            self.blank_hidden_links(g, seat)
        };
        let (rows_moved, rows_marked) = if hit {
            self.mark_derived_with((root_g, root_d), d, self.cache_pinned_ok)
        } else {
            let mv = if self.move_rows {
                let (cached, pinned_ready) = sr.cached_redeal();
                if fenced && pinned_ready {
                    self.copy_pins_from(cached);
                    true
                } else {
                    self.pin(root_g, d)
                }
            } else {
                false
            };
            self.cache_stamp = stamp;
            self.cache_seat = seat;
            self.cache_sight = self.sight;
            self.cache_move_rows = self.move_rows;
            self.cache_pinned_ok = mv;
            self.cache_links_zero = fenced || links_blanked == 0;
            self.cache_external = false;
            self.cache_hidden_unpinned = false;
            self.mark_derived_with((root_g, root_d), d, mv)
        };
        Ok(Dealt {
            hidden,
            moved,
            links_blanked,
            rows_moved,
            rows_marked,
        })
    }

    /// Copies the cached hidden runs, slot lists, and sorted units computed by
    /// `SeatRoot::of`.
    fn copy_sorted_from(&mut self, src: &Redeal) {
        self.runs = src.runs;
        self.apart = src.apart;
        for (t, &c) in self.runs.iter().enumerate() {
            if c == 0 {
                continue;
            }
            let run = t * lay::S..t * lay::S + c;
            self.dealt[run.clone()].copy_from_slice(&src.dealt[run.clone()]);
            self.sorted_units[run.clone()].copy_from_slice(&src.sorted_units[run]);
        }
    }

    /// Copies the cached pin/rider/plain/hand bitsets computed by `SeatRoot::of`.
    fn copy_pins_from(&mut self, src: &Redeal) {
        self.pinned = src.pinned;
        self.riders = src.riders;
        self.plain = src.plain;
        self.hand = src.hand;
    }

    /// Blanks the value of every linked-ability record (CR 607) whose owner
    /// is hidden from `seat`, but a kind of [`seat_view::PUBLIC_LINKS`] (the rule of `seat_view::redact_links`, in the
    /// same one pass that remembers the owners for [`Self::mark_derived`]).
    /// Returns how many records.
    pub fn blank_hidden_links(&mut self, g: &mut St, seat: u8) -> u32 {
        let r = g.regions();
        let n = r.n;
        let len = r.links.len();
        self.n_links = 0;
        self.secrets = false;
        let known = match self.sight {
            Sight::Masked | Sight::Hands => secret::known(r.seat_facts, seat),
            // Research only: who sees all sees what the players chose.
            Sight::Peek => u8::MAX,
        };
        let mut k = 0;
        for (wi, &word) in r.links_free.iter().enumerate() {
            let mut live = !word;
            while live != 0 {
                let bit = live.trailing_zeros() as usize;
                live &= live - 1;
                let idx = wi * 32 + bit;
                if idx >= len {
                    break;
                }
                let l = &mut r.links[idx];
                let owner = usize::from(l.owner as u16);
                if l.link == SECRET_LINK {
                    if secret::hidden(l.value, known) {
                        l.value = secret::covered(l.value);
                        self.secrets = true;
                    }
                    continue;
                }
                if l.owner != 0
                    && !seat_view::link_is_public(l.link)
                    && r.slots.get(owner).is_some_and(|s| self.deals(s, seat, n))
                {
                    l.value = 0;
                    k += 1;
                    if let Some(x) = self.link_owners.get_mut(self.n_links) {
                        *x = owner as u16;
                        self.n_links += 1;
                    }
                }
            }
        }
        k
    }

    /// Brings `derived` to the dealt world: a dealt library or hand slot whose
    /// pair passes [`adopt::row_moves`] takes the root's row of its source;
    /// every other dealt slot's `CHARS_BASE` and every blanked owner's `LINK`
    /// are marked dirty, then one generation more of the facets marked (which
    /// clears the fresh mask). `d` is the fork of `root.1`, not yet written.
    /// Returns (rows moved, rows marked).
    pub fn mark_derived(&mut self, root: (&St, &Dv), d: &mut Dv) -> (u32, u32) {
        let (moved, marked, _) = self.mark_derived_checked(root, d);
        (moved, marked)
    }

    /// Like [`Self::mark_derived`], also reporting whether `adopt::pinned`
    /// succeeded on the root (used by `SeatRoot::of` to detect when its
    /// `pinned`/`plain`/`hand` sets carry over unchanged to the seat root).
    pub(crate) fn mark_derived_checked(
        &mut self,
        root: (&St, &Dv),
        d: &mut Dv,
    ) -> (u32, u32, bool) {
        let mv = self.move_rows && self.pin(root.0, d);
        let (moved, marked) = self.mark_derived_with(root, d, mv);
        (moved, marked, mv)
    }

    /// Whether the last `pin` pass found no CDA riders.
    pub(crate) fn riders_empty(&self) -> bool {
        self.riders.iter().all(|&w| w == 0)
    }

    /// Reads what may move from root `g` (`d` its `derived`, or a fork of it not
    /// yet written); false when nothing may (`adopt::pinned`).
    fn pin(&mut self, g: &St, d: &mut Dv) -> bool {
        let ok = adopt::pinned(g, d, &mut self.pinned, &mut self.riders);
        if ok {
            adopt::plain_slots(g, &self.pinned, &mut self.plain, &mut self.hand);
        }
        ok
    }

    /// The dealt pairs' rows: each moves with its card or is marked dirty, and
    /// the `ce` entries of the riders that moved follow them. Returns (rows
    /// moved, rows marked).
    fn move_rows_of(&self, root: (&St, &Dv), d: &mut Dv) -> (u32, u32) {
        let (mut moved, mut marked, mut any) = (0, 0, false);
        let rv = root.1.view();
        let f = root.0.facts();
        // The moves of cards whose `ce` entries go with them; `stays` when one
        // could not: its new slot is dirty, so `ce` is rebuilt whole.
        let (mut rides, mut n, mut stays) = ([(0u16, 0u16); relocate::MOST], 0, false);
        let mut parts = d.parts();
        let sets = (&self.pinned[..], &self.plain[..], &self.hand[..]);
        for (dst, src) in self.dealt_pairs() {
            if src == dst {
                // The card was dealt to the slot it came from: the row
                // forked with it is its own.
                moved += 1;
                continue;
            }
            let rider = self.riders[src / 32] & (1 << (src % 32)) != 0;
            let full = rider && n == rides.len();
            if full || !adopt::pair_moves(&f, sets, src, dst) {
                parts.dr.set_dirty_slot(dst, facet::CHARS_BASE);
                marked += 1;
                stays |= rider;
                continue;
            }
            any |= adopt::adopt_row(&rv, &mut parts, src, dst);
            moved += 1;
            if rider {
                rides[n] = (src as u16, dst as u16);
                n += 1;
            }
        }
        if n > 0 && !stays {
            relocate::relocate(&f, d, &rides[..n]);
        }
        adopt::adopted(d, any);
        (moved, marked)
    }

    /// [`Self::mark_derived`] given a precomputed `mv` and `self.pinned`.
    fn mark_derived_with(&mut self, root: (&St, &Dv), d: &mut Dv, mv: bool) -> (u32, u32) {
        let (mut moved, mut marked) = (0, 0);
        if mv {
            (moved, marked) = self.move_rows_of(root, d);
        } else {
            let mut dr: DerivedRegions<'_> = d.regions();
            for (t, &c) in self.runs.iter().enumerate() {
                for &s in self.dealt.get(t * lay::S..t * lay::S + c).unwrap_or(&[]) {
                    dr.set_dirty_slot(usize::from(s), facet::CHARS_BASE);
                    marked += 1;
                }
            }
        }
        let mut dr: DerivedRegions<'_> = d.regions();
        for &s in self.link_owners.iter().take(self.n_links) {
            dr.set_dirty_slot(usize::from(s), facet::LINK);
        }
        // The reference path bumps both facets, as it always has; the moving
        // path only the ones it marked.
        let mut bump = if mv {
            0
        } else {
            facet::CHARS_BASE | facet::LINK
        };
        if mv && marked > 0 {
            bump |= facet::CHARS_BASE;
        }
        if mv && self.n_links > 0 {
            bump |= facet::LINK;
        }
        if bump != 0 {
            dr.bump(bump);
        }
        (moved, marked)
    }
}

/// Re-seeds the world's header generator from `ws`, so every random result
/// the walk draws through the store's generator comes from the world.
pub fn reseed_chance(g: &mut St, ws: u64) {
    g.set_rng(&Xoshiro256::from_seed(seed::child(ws, tag::CHANCE)));
}
