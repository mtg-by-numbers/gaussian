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
//! - **marked**: every rewritten slot's `CHARS_BASE` and every blanked owner's
//!   `LINK` dirty, one generation more, so the views that read identity refresh;
//! - **refused**: a root whose open undo records hold a hidden slot's earlier
//!   identity ([`Refused::MarkHoldsHidden`]).
//!
//! The two streams: world `w` of search seed `s` is `ws = stream(s, REDEAL, w)`
//! ([`world_seed`]); the deal draws from `Xoshiro256::from_seed(ws)` and the
//! world's header generator is `Xoshiro256::from_seed(child(ws, CHANCE))`.

mod deal;
mod marks;

use gx_policy::seed::{self, tag};
use gx_state::event::facet;
use gx_state::event::{DerivedRegions, EmitDerived, EmitStore};
use gx_state::fork::n4;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4 as lay;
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
}

/// Why a root cannot be made into a world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// An open undo record holds a hidden slot's identity bytes (or a hidden
    /// owner's link value), or the record section cannot be read: a rollback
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
    /// Before the sort, the identity units of the dealt slots but their
    /// origin, as keys; after a deal, the source slot of each dealt slot's
    /// unit (`heads[t x S + k]` was read from, `dealt[t x S + k]` written to).
    pub(crate) heads: Box<[u64]>,
    /// One run's sort keys: the whole unit, then its source slot.
    pub(crate) wide: Box<[u128]>,
    /// Owner slots of the links the last blank touched.
    pub(crate) link_owners: Box<[u16]>,
    pub(crate) n_links: usize,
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
            heads: vec![0; deal::OWNERS * lay::S].into_boxed_slice(),
            wide: vec![0; lay::S].into_boxed_slice(),
            link_owners: vec![0; lay::S / 2].into_boxed_slice(),
            n_links: 0,
        }
    }

    /// Makes (`g`, `d`) a world of the root (`root_g`, `root_d`) for searching
    /// seat `seat` and world seed `ws`: the fork, then [`Self::check_marks`],
    /// [`Self::deal_identities`], [`reseed_chance`],
    /// [`Self::blank_hidden_links`] and [`Self::mark_derived`], in that order.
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
        n4::fork(root_g, root_d, g, d);
        self.check_marks(g, seat)?;
        let (hidden, moved) = self.deal_identities(g, seat, ws);
        reseed_chance(g, ws);
        let links_blanked = self.blank_hidden_links(g, seat);
        self.mark_derived(d);
        Ok(Dealt {
            hidden,
            moved,
            links_blanked,
        })
    }

    /// Blanks the value of every linked-ability record (CR 607) whose owner
    /// is hidden from `seat` (the rule of `seat_view::redact_links`, in the
    /// same one pass that remembers the owners for [`Self::mark_derived`]).
    /// Returns how many records.
    pub fn blank_hidden_links(&mut self, g: &mut St, seat: u8) -> u32 {
        let r = g.regions();
        let n = r.n;
        self.n_links = 0;
        let mut k = 0;
        for l in r.links.iter_mut() {
            let owner = usize::from(l.owner as u16);
            if l.owner != 0
                && r.slots
                    .get(owner)
                    .is_some_and(|s| seat_view::hidden(s, seat, n))
            {
                l.value = 0;
                k += 1;
                if let Some(x) = self.link_owners.get_mut(self.n_links) {
                    *x = owner as u16;
                    self.n_links += 1;
                }
            }
        }
        k
    }

    /// Marks `derived` stale where the deal and the blanking wrote: every
    /// dealt slot's `CHARS_BASE`, every blanked owner's `LINK`, then one
    /// generation more of both (which clears the fresh mask).
    pub fn mark_derived(&mut self, d: &mut Dv) {
        let mut dr: DerivedRegions<'_> = d.regions();
        for (t, &c) in self.runs.iter().enumerate() {
            for &s in self.dealt.get(t * lay::S..t * lay::S + c).unwrap_or(&[]) {
                dr.set_dirty_slot(usize::from(s), facet::CHARS_BASE);
            }
        }
        for &s in self.link_owners.iter().take(self.n_links) {
            dr.set_dirty_slot(usize::from(s), facet::LINK);
        }
        dr.bump(facet::CHARS_BASE | facet::LINK);
    }
}

/// Re-seeds the world's header generator from `ws`, so every random result
/// the walk draws through the store's generator comes from the world.
pub fn reseed_chance(g: &mut St, ws: u64) {
    g.set_rng(&Xoshiro256::from_seed(seed::child(ws, tag::CHANCE)));
}
