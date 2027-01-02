//! `gx-view::chars::scope::count::amount`: a size that is no count of permanents (CR 604.3, 613.4c):
//! a life total, the cards in opponents' hands, the players, a party, or the cards exiled with the
//! source, or an amount of the object the part changes. One reader for each [`amount`] of a count word.
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md), "Algorithms", counted parts.

use super::super::Walk;
use crate::ce::linked;
use crate::chars::scope::board::Board;
use crate::chars::values::Values;
use crate::chars::{ChEntry, field, has_subtype, party, shared, sig, sig_of};
use crate::derive;
use gx_prog::count::{
    COUNT_OPPONENTS, amount, amount_each, amount_of, counts_filter, counts_unspent, of_it,
};
use gx_prog::filter::values;
use gx_prog::subtype_kinds::ty::CREATURE;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;

impl Walk<'_, '_> {
    /// The amount the word `arg` names ([`amount_of`]) for `e`, whose controller is `ctl`.
    #[cold]
    #[inline(never)]
    pub(super) fn amount(&self, arg: u64, ctl: u8, e: &CeEntry) -> i32 {
        let n = i32::from(arg as u8);
        let mut who = self.players(arg & COUNT_OPPONENTS != 0, ctl);
        match amount_of(arg) {
            amount::LIFE => self.life(usize::from(ctl)),
            amount::LESS_MOST_LIFE => n - who.map(|s| self.life(s)).max().unwrap_or(0),
            amount::HAND_MOST => who
                .map(|s| self.hand_cards(zone::hand(s)))
                .max()
                .unwrap_or(0),
            amount::HANDS => who.map(|s| self.hand_cards(zone::hand(s))).sum(),
            // Engine point (CR 104.3, wrong): the players still in the game.
            amount::PLAYERS if n != 0 && gx_state::mutant::on("lost-players-are-the-living") => {
                n * who.count() as i32
            }
            amount::PLAYERS if n != 0 => n * self.f.left.count_ones() as i32,
            amount::PLAYERS => who.count() as i32,
            amount::YARDS => who.filter(|&s| self.held(zone::graveyard(s)) >= n).count() as i32,
            amount::PARTY if who.any(|s| s == usize::from(ctl)) => {
                party::size_by(self.prog, self.f, ctl, |si| self.entry(si)).into()
            }
            amount::ON_HOST => self.on_host(arg, e),
            // One for each object the part changes: [`Self::amount_of_it`].
            _ if counts_unspent(arg) => derive::unspent(self.f, usize::from(ctl)) as i32,
            _ if counts_filter(arg) => self.filtered_size(arg, ctl, e),
            _ if amount_each(arg) => 0,
            what => self.linked(what, arg as u8, e),
        }
    }

    /// The amount the word `arg` names for the object `it` the part changes ([`amount_each`]), `ctl` the
    /// controller of the part's effect.
    #[cold]
    #[inline(never)]
    pub(super) fn amount_of_it(&self, arg: u64, ctl: u8, it: usize) -> i32 {
        let id = arg as u8;
        if amount_of(arg) == amount::COUNTERS_ON_IT {
            return self.counters_on(id, it);
        }
        let Some(own) = self.entry(it) else {
            return 0;
        };
        match id {
            of_it::CREATURE_TYPES => {
                let mut v = Values::new(values::CREATURE_TYPES);
                v.add(self.prog, &own, false)
                    .map_or(0, |()| v.number().min(10) as i32)
            }
            of_it::SHARING_TYPE | of_it::SHARING => self.sharing(arg, ctl, (it, &own)),
            of_it::MANA_VALUE => i32::from(own.mana_value),
            of_it::COLOURS => {
                (field(sig_of(&own), sig::COLOURS, 8) as u8 & 0x1F).count_ones() as i32
            }
            // CR 702.179f: the speed of the effect's controller, the fixed id being the
            // property code.
            id if id == gx_prog::filter::prop::SPEED => {
                if gx_state::mutant::on("speed-static-number-unread") {
                    0
                } else {
                    self.f
                        .seats
                        .get(usize::from(ctl))
                        .map_or(0, |s| i32::from(s.speed))
                }
            }
            _ => 0,
        }
    }

    /// The creatures that share a property with `own`, the object in slot `it`, itself left out (CR
    /// 109.3, 201.2a, 205.3m): `arg` says which property and whose ([`gx_prog::count::sharing_word`]).
    fn sharing(&self, arg: u64, ctl: u8, (it, own): (usize, &ChEntry)) -> i32 {
        let (property, yours) = gx_prog::count::sharing_of(arg);
        // Engine point (CR 109.4): wrong, everybody's creatures count.
        let yours = yours && !gx_state::mutant::on("sharing-size-any-controller");
        self.count_if(CREATURE, yours.into(), ctl, |w, si| {
            let itself = si == it && !gx_state::mutant::on("sharing-size-counts-itself");
            !itself && shared::in_common(self.prog, property, own, w)
        })
    }

    /// The permanents that pass the filter beside `e`'s static, or what they add together, counted as a condition counts them
    /// ([`Walk::count_gate`], CR 107.1a, 611.3a); 0 without one.
    fn filtered_size(&self, arg: u64, ctl: u8, e: &CeEntry) -> i32 {
        // Engine point (wrong): every permanent its controller has counts, whatever the filter asks.
        let all = gx_state::mutant::on("static-size-filter-ignored");
        let Some(g) = crate::ce::cond::size_filter(self.f, self.prog, e) else {
            return 0;
        };
        let g = (!all).then_some(g);
        let (each, kind) = ((arg >> 32) as u8, (arg >> 40) as u8);
        // Engine point (wrong): each permanent adds 1, whatever it should add.
        if each == of_it::EACH_ONE || gx_state::mutant::on("static-size-sum-counts-objects") {
            return self.count_gate(e, 0, ctl, g);
        }
        let n = core::cell::Cell::new(0i32);
        self.gated(e, 0, ctl, g, |w, si| {
            let adds = match each {
                of_it::EACH_MANA_VALUE => w.mana_value.into(),
                of_it::EACH_COUNTERS => self.counters_on(kind, si),
                _ => 0,
            };
            n.set(n.get().saturating_add(adds));
            false
        });
        n.get()
    }

    /// What is attached to the host of `e`'s source, of either subtype `arg` names (CR 301.5,
    /// 303.4); 0 while the source is attached to nothing.
    fn on_host(&self, arg: u64, e: &CeEntry) -> i32 {
        let host = |si: usize| {
            self.f
                .slots
                .get(si)
                .and_then(|x| self.f.resolve(x.attached))
        };
        let Some(h) = self.f.resolve(e.src).and_then(host) else {
            return 0;
        };
        // Engine point (wrong): only the first of the two subtypes counts.
        let second = if gx_state::mutant::on("on-host-first-subtype-only") {
            0
        } else {
            (arg >> 48) as u16
        };
        self.count_if(0, 0, 0, |w, si| {
            host(si) == Some(h)
                && [(arg >> 32) as u16, second]
                    .iter()
                    .any(|&t| has_subtype(self.prog, w, t))
        })
    }

    /// The players still in the game (CR 800.4a), or only the opponents of `ctl` (CR 102.3).
    pub(in crate::chars::scope) fn players(
        &self,
        opponents: bool,
        ctl: u8,
    ) -> impl Iterator<Item = usize> + '_ {
        // Engine points (wrong): the controller is an opponent too; a player who left still counts.
        let own = !opponents || gx_state::mutant::on("opponents-counters-count-own");
        let left = if gx_state::mutant::on("opponents-counters-count-the-lost") {
            0
        } else {
            self.f.left
        };
        (0..self.f.n_seats.min(8))
            .filter(move |&s| (own || s != usize::from(ctl)) && left & derive::seat_bit(s) == 0)
    }

    /// The life total of seat `s` (CR 119.1).
    fn life(&self, s: usize) -> i32 {
        self.f.seats.get(s).map_or(0, |x| x.life)
    }

    /// The cards in zone `z` (CR 108.2, 402.1, 404.1).
    pub(in crate::chars::scope) fn held(&self, z: u8) -> i32 {
        zone::cards_in(
            self.f.order,
            self.f.zones,
            self.f.index,
            self.f.slots,
            z,
            self.f.n,
        ) as i32
    }

    /// The cards exiled with `e`'s source under `link` (CR 607.2a), or their power or toughness
    /// together as the walk has them (CR 208.3a); a card that left exile is none of them.
    fn linked(&self, what: u8, link: u8, e: &CeEntry) -> i32 {
        let creatures = matches!(
            what,
            amount::LINKED_CREATURE_POWER | amount::LINKED_CREATURE_TOUGHNESS // Engine point (wrong): "creature card" is asked where it is not said, and not where it is.
        ) != gx_state::mutant::on("linked-size-creature-test-swapped");
        linked::members(self.f, e.src, link)
            .filter_map(|(si, _)| self.entry(si))
            .filter(|w| !creatures || field(sig_of(w), sig::TYPES, 16) as u16 & CREATURE != 0)
            .map(|w| match what {
                amount::LINKED => 1,
                // Engine point (CR 604.3a): wrong, each card adds 1 and not its power.
                amount::LINKED_POWER if gx_state::mutant::on("linked-power-counts-cards") => 1,
                amount::LINKED_POWER | amount::LINKED_CREATURE_POWER => w.power.into(),
                amount::LINKED_TOUGHNESS | amount::LINKED_CREATURE_TOUGHNESS => w.toughness.into(),
                _ => 0,
            })
            .sum()
    }
}
