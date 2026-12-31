//! `gx-view::chars::scope::board`: the conditions of static abilities (CR 611.3a, 604.1), asked
//! of a [`Board`]: the objects as the layer walk has them ([`Walk`]), or as the current views do,
//! for a permanent that enters ([`super::entered`], CR 614.12). One reader for both, so what enters is
//! never asked a condition another way.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static conditions").

use super::Cx;
use super::compound::Ask;
use super::count::counts_phased_point;
use crate::ce::part::{static_cond, zone_bit};
use crate::chars::{ChEntry, Walk, field, has_subtype, sig, sig_of};
use crate::derive::{self, Facts, Program};
use core::cell::Cell;
use gx_prog::filter::Filter;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, status};

/// The objects a condition asks about, and the condition codes read from them.
pub(in crate::chars) trait Board: Sized {
    /// The fields of the store.
    fn facts(&self) -> &Facts<'_>;

    /// The program.
    fn prog(&self) -> &dyn Program;

    /// The entry of the object in slot `si`.
    fn at(&self, si: usize) -> Option<ChEntry>;

    /// What a program filter is tested with.
    fn cx(&self) -> Cx<'_, '_>;

    /// Whether the one object `q` asks about, its host or its source, passes its filter;
    /// `None` where there is no such object to ask.
    fn object_matches(&self, q: &Ask<'_>, ctl: u8) -> Option<bool> {
        Some(super::host::host_matches(self, q, ctl))
    }

    /// Whether condition `q` holds with `ctl` as its "you" (CR 109.5); `None` for a code no
    /// walk decides, and for an object this board has not.
    fn asked(&self, q: &Ask<'_>, ctl: u8) -> Option<bool> {
        let (f, (mask, n)) = (self.facts(), q.arg);
        Some(match q.code {
            static_cond::NONE => true,
            static_cond::CITYS_BLESSING => crate::ce::seat_blessed(f, ctl),
            static_cond::HAS_DESIGNATION => crate::ce::seat_designated(f, ctl, mask),
            static_cond::MAX_SPEED => crate::ce::seat_max_speed(f, ctl),
            static_cond::CONTROLS_AT_LEAST if n == 0 => true,
            static_cond::CONTROLS_AT_LEAST => {
                let have = match q.filter {
                    None => self.count_if(mask, 1, ctl, |_, _| true),
                    Some(gate) if mask == static_cond::COUNTERS_ON_THEM => {
                        self.counters_among(q.e, ctl, gate)
                    }
                    Some(gate) if mask == static_cond::DOORS_ON_THEM => {
                        self.doors_among(q.e, ctl, gate)
                    }
                    Some(gate) => self.count_gate(q.e, mask, ctl, Some(gate)),
                };
                have >= i32::from(n)
            }
            static_cond::COUNTER_KINDS_AMONG => self.counter_kinds_hold(q, ctl),
            static_cond::CONTROLS_COMMANDER => self.controls_commander(ctl),
            static_cond::HOST_CONTROLLER_MONARCH => self.host_monarch(q.e) == Some(true),
            static_cond::HOST_CONTROLLER_NOT_MONARCH => self.host_monarch(q.e) == Some(false),
            static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES => {
                self.object_matches(q, ctl)?
            }
            // CR 102.1, 500.1: the controller is the active player.
            static_cond::DURING_YOUR_TURN => ctl == f.active,
            static_cond::DURING_STEP => step_holds(f, mask, ctl),
            static_cond::DUNGEONS_DONE => {
                // Engine point (wrong, CR 309.7): a dungeon that any player completed counts.
                let any = gx_state::mutant::on("static-dungeon-of-any-player");
                (f.seat_facts.iter().enumerate())
                    .any(|(s, x)| (any || s == usize::from(ctl)) && x.dungeons_done >= n)
            }
            static_cond::LIFE_AT_LEAST => {
                let seat = f.seats.get(usize::from(ctl));
                seat.is_some_and(|s| s.life >= i32::from(n))
            }
            static_cond::UNSPENT_AT_LEAST => {
                crate::derive::unspent(f, usize::from(ctl)) >= u32::from(n)
            }
            static_cond::YARD_AT_LEAST => self.yard_holds(q.arg, ctl),
            static_cond::YARD_TYPES_AT_LEAST => self.yard_types_holds(n, ctl),
            static_cond::YARD_SUBTYPE_AT_LEAST => self.yard_subtype_holds(q.arg, ctl),
            static_cond::HAND_AT_LEAST => self.hand_holds(q.arg, ctl),
            static_cond::DEVOTION_AT_LEAST => self.devotion_holds(q, ctl),
            static_cond::COLOURS_AMONG => self.colours_hold(q, ctl),
            static_cond::TURN_HISTORY => self.history_holds(q.arg, ctl, q.e.src),
            static_cond::OPPONENT_SEAT_COUNTERS => self.opponent_seat_counters_holds(q.arg, ctl),
            static_cond::EXILE_AT_LEAST => self.exile_holds(q, ctl),
            static_cond::LIBRARY_AT_LEAST if mask == static_cond::LIBRARY_TOP_MATCHES => {
                self.library_top_holds(q, ctl)
            }
            static_cond::LIBRARY_AT_LEAST => self.library_holds(n, ctl),
            static_cond::LINKED_CREATURE_CARD if mask != 0 => self.linked_holds(q),
            static_cond::LINKED_CREATURE_CARD => {
                crate::ce::linked::entry_holds(f, self.prog(), q.e.src, n)
            }
            static_cond::CHOSEN_WORD => {
                use gx_prog::chosen::{kind, one};
                // Engine point (CR 607.2m, wrong): every ability functions, whatever word was chosen.
                gx_state::mutant::on("static-of-every-word")
                    || crate::chars::chosen::Choices::from(f)
                        .linked(q.e.src, one(kind::WORD))
                        .get(kind::WORD)
                        == Some(u16::from(n))
            }
            // The seat's life total over the one it started at (CR 119.1,
            // 103.4): `i32`, so a total below the start is negative and
            // fails every `n` of one or more, never a wrapped positive.
            static_cond::LIFE_OVER_START => f
                .seats
                .get(usize::from(ctl))
                .zip(derive::start_life(f.seat_facts, usize::from(ctl)))
                .is_some_and(|(s, start)| {
                    if mask == static_cond::AT_MOST_HALF {
                        s.life <= start / 2
                    } else {
                        s.life - start >= i32::from(n)
                    }
                }),
            _ => return None,
        })
    }

    /// The condition of static entry `e`, whose controller is `ctl`, its negation not counted
    /// ([`super::negate::turned`]). A source that is gone holds nothing.
    fn entry_asked(&self, e: &CeEntry, ctl: u8) -> Option<bool> {
        let code = e.reserve as u8;
        if code == static_cond::COMPOUND {
            return Some(super::compound::compound_holds(self, e, ctl));
        }
        let (mut arg, mut filter) = ((0, 0), None);
        // Two codes keep an argument for the flag of a negation alone (`turned` reads it).
        let bare = matches!(
            code,
            static_cond::DURING_YOUR_TURN | static_cond::CITYS_BLESSING
        );
        if !bare && static_cond::gate(code).arg {
            let Some(slot) = self.facts().slots.get(e.src as u16 as usize) else {
                return Some(false);
            };
            arg = crate::ce::cond::entry_arg(self.facts(), self.prog(), slot, e);
            if matches!(
                code,
                static_cond::CONTROLS_AT_LEAST
                    | static_cond::COUNTER_KINDS_AMONG
                    | static_cond::HOST_MATCHES
                    | static_cond::SOURCE_MATCHES
                    | static_cond::EXILE_AT_LEAST
                    | static_cond::LIBRARY_AT_LEAST
                    | static_cond::COLOURS_AMONG
            ) {
                filter = crate::ce::cond::entry_filter(self.facts(), self.prog(), slot, e);
            }
        }
        let ask = Ask {
            e,
            code,
            arg,
            filter,
        };
        self.asked(&ask, ctl)
    }

    /// Whether seat `ctl` controls a commander it owns (CR 611.3a, 613.1b, 903.3, 702.26b).
    fn controls_commander(&self, ctl: u8) -> bool {
        stored_slots(self.facts(), zone::battlefield(self.facts().n)).any(|si| {
            stored_commander(self.facts(), si, ctl)
                && self.at(si).is_some_and(|w| w.controller() == ctl)
        })
    }

    /// Whether tally `id` of `ctl` holds the entry of `src` itself, for a static that asks for
    /// another's (CR 400.7): the source's `gx_prog::spell::tally::OWN_ENTRY` mark tells.
    fn own_entry(&self, id: u16, ctl: u8, src: u32) -> bool {
        use crate::repl_index::unearth::{has_live_links, live_links};
        use gx_prog::spell::tally::{OWN_ENTRY, own_entry};
        let (f, watches) = (self.facts(), self.prog().history_watches());
        // The value with every flag: whether the watch asks for another at all.
        own_entry(watches, id, ctl, !7 | u16::from(ctl))
            && has_live_links(f.links_free, f.links.len())
            && live_links(f.links_free, f.links.len())
                .filter_map(|i| f.links.get(i))
                .any(|r| {
                    r.link == OWN_ENTRY && r.owner == src && own_entry(watches, id, ctl, r.value)
                })
    }

    /// Whether `ctl`'s own this-turn tally `id` (CR 500.4) is at least `n` (CR 611.3a).
    #[cold]
    #[inline(never)]
    fn history_holds(&self, (id, n): (u16, u8), ctl: u8, src: u32) -> bool {
        use gx_prog::spell::tally::{ANY_OPPONENT, assert_read};
        let (some, id) = (id & ANY_OPPONENT != 0, id & !ANY_OPPONENT);
        assert_read(self.prog().tally_reads(), id);
        if some {
            return self.opponents_history_holds((id, n), ctl);
        }
        let tally = |s: usize| stored_tally(self.facts(), s, id);
        // Engine point: every seat's tally counts, not only the
        // controller's own (CR 611.3a, "under your control").
        let have = if gx_state::mutant::on("static-turn-history-any-seat") {
            (0..self.facts().n_seats).map(tally).sum()
        } else {
            tally(usize::from(ctl)) - i32::from(self.own_entry(id, ctl, src))
        };
        // Engine point: "two or more" reads as "more than two" (CR 611.3a).
        if gx_state::mutant::on("static-turn-history-strict") {
            have > i32::from(n)
        } else {
            have >= i32::from(n)
        }
    }

    /// Whether some opponent of `ctl` has a this-turn tally `id` of at least `n` (CR 102.2, 611.3a). What a
    /// player who left the game did this turn, or was dealt, still counts (CR 800.4i).
    fn opponents_history_holds(&self, (id, n): (u16, u8), ctl: u8) -> bool {
        let (f, prog) = (self.facts(), self.prog());
        // Engine points (wrong): the static's controller is asked, or one who left is not.
        if gx_state::mutant::on("static-opponent-history-reads-controller") {
            return stored_tally(f, usize::from(ctl), id) >= i32::from(n);
        }
        let found = || {
            use gx_prog::spell::tally::found_of_one_who_left;
            found_of_one_who_left(id, prog.history_watches(), prog.history_kept())
                && !gx_state::mutant::on("static-history-forgets-who-left")
        };
        (0..f.n_seats).any(|s| {
            s != usize::from(ctl)
                && stored_tally(f, s, id) >= i32::from(n)
                && (f.left & (1 << s) == 0 || found())
        })
    }

    /// Whether some living opponent of `ctl` has at least `n` seat counters of
    /// kind `id` (CR 122.1f, 611.3a, 102.2, 800.4a).
    #[cold]
    #[inline(never)]
    fn opponent_seat_counters_holds(&self, (id, n): (u16, u8), ctl: u8) -> bool {
        let need = u16::from(n);
        let kind = id as u8;
        (0..self.facts().n_seats.min(8)).any(|s| {
            s != usize::from(ctl)
                && (self.facts().left & (1u8 << s)) == 0
                && s < self.facts().seats.len()
                && gx_state::event::counter::of_seat(
                    self.facts().seats,
                    self.facts().seat_facts,
                    s,
                    kind,
                ) >= need
        })
    }

    /// Whether the controller of the host of `e`'s source holds the monarch
    /// designation, with the host's controller as the walk has it (CR 726.2,
    /// 611.3a, 613.1b): `None` with no host (unattached or gone, CR 400.7) or
    /// no such seat. A layer-2 control change of the host made earlier in this
    /// walk counts, whatever the store controller still says.
    fn host_monarch(&self, e: &CeEntry) -> Option<bool> {
        let slot = self.facts().slots.get(e.src as u16 as usize)?;
        let host = self.facts().resolve(slot.attached)?;
        let ctl = self.at(host)?.controller();
        let bit = 1u8 << gx_state::event::designation::MONARCH;
        Some(self.facts().seats.get(usize::from(ctl))?.designations & bit != 0)
    }

    /// The `CONTROLS_AT_LEAST` count of entry `e`: the permanents `ctl`
    /// controls of `types_any` that also pass the static's gate filter `gate`
    /// when it has one ("as long as you control a [filter]", CR 611.3a,
    /// 109.4), tested against the walk as it stands. `gx-compile` serves a
    /// gate only on a static whose parts apply in layer 6 or later, and only
    /// one that reads characteristics final by then (CR 613.1, 613.8).
    fn count_gate(&self, e: &CeEntry, types_any: u16, ctl: u8, gate: Option<&Filter>) -> i32 {
        self.gated(e, types_any, ctl, gate, |_, _| true)
    }

    /// The counters of every kind on the permanents that pass `gate` for `ctl`, together (CR 122.1).
    #[cold]
    #[inline(never)]
    fn counters_among(&self, e: &CeEntry, ctl: u8, gate: &Filter) -> i32 {
        let f = self.facts();
        // Engine points (wrong, CR 122.1): each permanent counts once, or only one of them does.
        let once = gx_state::mutant::on("static-counters-count-permanents");
        let alone = gx_state::mutant::on("static-counters-of-one-permanent");
        let sum = Cell::new(0u32);
        self.gated(e, 0, ctl, Some(gate), |_, si| {
            let held = |s| crate::sba_cand::counters_total(f.counter_spill, s);
            let on = f.slots.get(si).map_or(0, held);
            let (on, so_far) = (if once { on.min(1) } else { on }, sum.get());
            sum.set(if alone {
                so_far.max(on)
            } else {
                so_far.saturating_add(on)
            });
            true
        });
        i32::try_from(sum.get()).unwrap_or(i32::MAX)
    }

    /// Whether the `COUNTER_KINDS_AMONG` condition `q` holds: the permanents that pass its filter
    /// for `ctl` hold at least `n` different kinds of counters among them (CR 122.1, 611.3a).
    #[cold]
    #[inline(never)]
    fn counter_kinds_hold(&self, q: &Ask<'_>, ctl: u8) -> bool {
        let Some(gate) = q.filter else {
            return q.arg.1 == 0;
        };
        self.counter_kinds_among(q.e, ctl, gate) >= i32::from(q.arg.1)
    }

    /// The different kinds of counters held among the permanents that pass `gate` for `ctl`, over
    /// all of them together (CR 122.1).
    fn counter_kinds_among(&self, e: &CeEntry, ctl: u8, gate: &Filter) -> i32 {
        let f = self.facts();
        // Engine point (wrong, CR 122.1): every counter counts, not every kind of them.
        let counters = gx_state::mutant::on("static-counter-kinds-count-counters");
        let kinds = Cell::new([0u64; 4]);
        let total = Cell::new(0u32);
        self.gated(e, 0, ctl, Some(gate), |_, si| {
            let Some(slot) = f.slots.get(si) else {
                return true;
            };
            crate::sba_cand::counter::each_kind(f.counter_spill, slot, |id, held| {
                if counters {
                    total.set(total.get().saturating_add(held));
                } else {
                    let mut k = kinds.get();
                    if let Some(word) = k.get_mut(usize::from(id) >> 6) {
                        *word |= 1u64 << (id & 63);
                    }
                    kinds.set(k);
                }
            });
            true
        });
        if counters {
            return i32::try_from(total.get()).unwrap_or(i32::MAX);
        }
        let n: u32 = kinds.get().iter().map(|k| k.count_ones()).sum();
        i32::try_from(n).unwrap_or(i32::MAX)
    }

    /// The unlocked doors of the Rooms that pass `gate` for `ctl`, together: a permanent has a door for
    /// each half that is unlocked, none if it entered without being cast (CR 709.5, 709.5d).
    #[cold]
    #[inline(never)]
    fn doors_among(&self, e: &CeEntry, ctl: u8, gate: &Filter) -> i32 {
        let f = self.facts();
        let sum = Cell::new(0);
        self.gated(e, 0, ctl, Some(gate), |_, si| {
            let w = f.slot_facts.get(si).copied().unwrap_or(0);
            sum.set(sum.get() + gx_state::facts::open_doors(w).cast_signed());
            true
        });
        sum.get()
    }

    /// [`Self::count_gate`] with `last` asked of each permanent that passes, slot and all.
    #[inline]
    fn gated(
        &self,
        e: &CeEntry,
        types_any: u16,
        ctl: u8,
        gate: Option<&Filter>,
        last: impl Fn(&ChEntry, usize) -> bool,
    ) -> i32 {
        let Some(g) = gate.filter(|_| !gx_state::mutant::on("static-gate-filter-ignored")) else {
            return self.count_if(types_any, 1, ctl, last);
        };
        let cx = self.cx();
        // The gate filter names the controller (`gx-compile::statics::gate`).
        let rel = if gx_state::mutant::on("static-gate-counts-only-yours") {
            1
        } else if gx_state::mutant::on("static-gate-counts-only-opponents") {
            2
        } else {
            0
        };
        self.count_if(types_any, rel, ctl, |w, si| {
            let asked = super::host::wrongly_printed(self, *w, si);
            cx.program_filter(g, e, &asked, ctl, si) && last(w, si)
        })
    }

    /// [`Walk::count`] with `pass` deciding each typed candidate (the tests a
    /// count makes past its type mask, [`Extra`], CR 611.3a). Every call site
    /// instantiates one closure, so a plain count pays no test for them.
    fn count_if(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        pass: impl Fn(&ChEntry, usize) -> bool,
    ) -> i32 {
        let mut n = 0i32;
        for si in stored_slots(self.facts(), zone::battlefield(self.facts().n)) {
            // Engine point (CR 702.26b): wrong, a phased-out permanent counts.
            if stored_phased_out(self.facts(), si) && !counts_phased_point() {
                continue;
            }
            let Some(w) = self.at(si) else {
                continue;
            };
            let s = sig_of(&w);
            if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD {
                continue;
            }
            if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                continue;
            }
            let ok = match rel {
                1 => w.controller() == ctl,
                2 => w.controller() != ctl,
                _ => true,
            };
            if ok && pass(&w, si) {
                n += 1;
            }
        }
        n
    }

    /// Counts the cards in graveyards matching `types_any` (0 any, any of its
    /// bits, CR 205.2a), owner relation `rel` (0 any, 1 `ctl`'s, 2 another
    /// seat's) and `subtype` (0 none) (CR 604.3, 613.4a). Only the graveyard
    /// segments are walked. A card its owner no longer has in the game is not
    /// counted, whatever the segment still holds (CR 800.4a).
    fn count_yards(&self, types_any: u16, rel: u8, ctl: u8, subtype: u16) -> i32 {
        let prog = self.prog();
        self.count_yards_if(types_any, rel, ctl, |w, _| {
            subtype == 0 || has_subtype(prog, w, subtype)
        })
    }

    /// [`Self::count_yards`] with `pass` deciding each typed candidate.
    fn count_yards_if(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        mut pass: impl FnMut(&ChEntry, usize) -> bool,
    ) -> i32 {
        let mut n = 0i32;
        for seat in 0..self.facts().n {
            let gy = zone::graveyard(seat);
            for si in stored_slots(self.facts(), gy) {
                let Some(slot) = self.facts().slots.get(si) else {
                    continue;
                };
                if zone::no_card(slot, self.facts().n) {
                    continue;
                }
                let owner = slot.owner();
                let ok = match rel {
                    1 => owner == ctl,
                    2 => owner != ctl,
                    _ => true,
                };
                if !ok || self.facts().left & derive::seat_bit(usize::from(owner)) != 0 {
                    continue;
                }
                let Some(w) = self.at(si) else {
                    continue;
                };
                let s = sig_of(&w);
                if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                    continue;
                }
                if pass(&w, si) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Whether the `YARD_AT_LEAST` condition holds for its controller `ctl`: at least `n` cards of
    /// the condition's type mask (`0`: any card) in `ctl`'s own graveyard ("your graveyard", CR
    /// 611.3a, 404.1), counted over the graveyard segments as the objects stand.
    #[cold]
    #[inline(never)]
    fn yard_holds(&self, (mask, n): (u16, u8), ctl: u8) -> bool {
        // Engine points: every seat's graveyard counts, not only the
        // controller's own (CR 404.1); a card of any type counts (CR 205.2a).
        let rel = if gx_state::mutant::on("static-yard-count-any-owner") {
            0
        } else {
            1
        };
        let mask = if gx_state::mutant::on("static-yard-count-any-type") {
            0
        } else {
            mask
        };
        self.count_yards(mask, rel, ctl, 0) >= i32::from(n)
    }

    /// Whether the `YARD_TYPES_AT_LEAST` condition holds for its
    /// controller `ctl`: the cards in `ctl`'s own graveyard have at least `n`
    /// different card types among them (CR 611.3a, 205.2a, 404.1, 709.4), the
    /// types folded as a resolving `COUNT_DISTINCT` folds them
    /// ([`sig::type_bits`]).
    #[cold]
    #[inline(never)]
    fn yard_types_holds(&self, n: u8, ctl: u8) -> bool {
        // Engine point: counts the cards, not the types among them.
        if gx_state::mutant::on("card-types-counts-cards") {
            return self.count_yards(0, 1, ctl, 0) >= i32::from(n);
        }
        self.yard_card_types(0, 1, ctl) >= i32::from(n)
    }

    /// The number of different card types among the graveyard cards matching
    /// `types_any` and owner relation `rel` (CR 205.2a, 404.1, 604.3), the types
    /// folded as a resolving `COUNT_DISTINCT` folds them ([`sig::type_bits`]).
    fn yard_card_types(&self, types_any: u16, rel: u8, ctl: u8) -> i32 {
        // Engine point: counts the cards, not the types among them.
        if gx_state::mutant::on("cda-distinct-types-counts-cards") {
            return self.count_yards(types_any, rel, ctl, 0);
        }
        let types = core::cell::Cell::new(0u32);
        self.count_yards_if(types_any, rel, ctl, |w, _| {
            types.set(types.get() | sig::type_bits(sig_of(w)));
            false
        });
        types.get().count_ones() as i32
    }

    /// Whether the `EXILE_AT_LEAST` condition holds: at least `n` cards in exile (CR 611.3a, 406.1)
    /// that pass its filter, if it has one, whoever owns them; no token or copy there is a card (CR 108.2).
    /// `ctl` controls the static.
    #[cold]
    #[inline(never)]
    fn exile_holds(&self, q: &Ask<'_>, ctl: u8) -> bool {
        let (f, n) = (self.facts(), q.arg.1);
        // Engine point: only the controller's own cards count.
        let own = gx_state::mutant::on("static-exile-count-own-only");
        let card = |si: usize| {
            let s = f.slots.get(si);
            s.is_some_and(|s| {
                let gone = f.left & derive::seat_bit(usize::from(s.owner())) != 0;
                !zone::no_card(s, f.n) && !gone && (!own || s.owner() == ctl)
            })
        };
        // Engine point (wrong): every card there counts, whatever it is and whoever owns it.
        let all = gx_state::mutant::on("static-exile-filter-ignored");
        let of = q.filter.filter(|_| !all);
        let passes = |si: usize| {
            let test = |g| {
                self.at(si)
                    .is_some_and(|w| self.cx().program_filter(g, q.e, &w, ctl, si))
            };
            of.is_none_or(test)
        };
        let have = stored_slots(f, zone::exile(f.n)).filter(|&si| card(si) && passes(si));
        have.count() >= usize::from(n)
    }

    /// Whether the top card of `ctl`'s library passes `q.filter` (CR 401.5, 611.3a).
    #[cold]
    #[inline(never)]
    fn library_top_holds(&self, q: &Ask<'_>, ctl: u8) -> bool {
        let Some(gate) = q.filter else {
            return false;
        };
        let f = self.facts();
        let lib = (zone::library(usize::from(ctl)), f.n);
        let Some(slot) = zone::cards(f.order, f.zones, f.index, f.slots, lib).next() else {
            return false;
        };
        let si = usize::from(slot);
        let mut w = ChEntry::ZERO;
        crate::chars::base::write_base(f, self.prog(), si, false, &mut w);
        self.cx().program_filter(gate, q.e, &w, ctl, si)
    }

    /// Whether the `LIBRARY_AT_LEAST` condition holds for its controller `ctl`: at least `n` cards in
    /// `ctl`'s library (CR 611.3a, 401.3).
    #[cold]
    #[inline(never)]
    fn library_holds(&self, n: u8, ctl: u8) -> bool {
        let f = self.facts();
        // Engine point (wrong): any player's library is looked at.
        let any = gx_state::mutant::on("static-library-of-any-player");
        let has = |s: usize| {
            let library = (zone::library(s), f.n);
            zone::cards_from(f.order, f.zones, f.index, f.slots, library, n.into()) >= n.into()
        };
        if any {
            (0..f.n_seats).all(has)
        } else {
            has(ctl.into())
        }
    }

    /// Whether a `LINKED_CREATURE_CARD` condition that asks for a number holds: so many cards were
    /// exiled with its source and are there still, or so many card types are among them (CR 607.2a, 611.3a,
    /// 205.2a), folded as [`Self::yard_card_types`] folds them.
    #[cold]
    #[inline(never)]
    fn linked_holds(&self, q: &Ask<'_>) -> bool {
        let (f, (least, link)) = (self.facts(), q.arg);
        if least & static_cond::CARDS_THEMSELVES != 0 {
            let least = usize::from(least & !static_cond::CARDS_THEMSELVES);
            // Engine point (wrong): every card in exile was exiled with the source.
            if gx_state::mutant::on("linked-count-of-all-exile") {
                return stored_slots(f, zone::exile(f.n)).count() >= least;
            }
            return crate::ce::linked::members(f, q.e.src, link).count() >= least;
        }
        let types = crate::ce::linked::members(f, q.e.src, link)
            .filter_map(|(si, _)| self.at(si))
            .map(|w| sig::type_bits(sig_of(&w)));
        // Engine point: the cards are counted, not their types.
        if gx_state::mutant::on("linked-types-counts-cards") {
            return types.count() >= usize::from(least);
        }
        types.fold(0, |a, t| a | t).count_ones() >= u32::from(least)
    }

    /// Whether the `HAND_AT_LEAST` condition holds for its
    /// controller `ctl`: at least `n` cards in `ctl`'s hand (CR 611.3a, 402.1), or more than in
    /// each opponent's ([`static_cond::MORE_THAN_EACH_OPPONENT`], CR 402.3). A player who left
    /// has no cards there (800.4a).
    #[cold]
    #[inline(never)]
    fn hand_holds(&self, (than, n): (u16, u8), ctl: u8) -> bool {
        let f = self.facts();
        let you = usize::from(ctl);
        if than != static_cond::MORE_THAN_EACH_OPPONENT {
            let hand = (zone::hand(you), f.n);
            return zone::cards_from(f.order, f.zones, f.index, f.slots, hand, n.into())
                >= n.into();
        }
        let hand =
            |s: usize| zone::cards_in(f.order, f.zones, f.index, f.slots, zone::hand(s), f.n);
        let own = hand(you);
        // Engine points (wrong): a tie is enough, or one opponent with fewer cards.
        let tie = gx_state::mutant::on("most-in-hand-with-a-tie");
        let more = |s: usize| own > hand(s) || tie && own == hand(s);
        let left = self.facts().left;
        let mut others = (0..self.facts().n_seats).filter(|&s| s != you && left & (1 << s) == 0);
        if gx_state::mutant::on("most-in-hand-of-two") {
            others.any(more)
        } else {
            others.all(more)
        }
    }

    /// Whether the `DEVOTION_AT_LEAST` condition holds for its
    /// controller `ctl`: the mana symbols of the colours of the condition's mask
    /// among the mana costs of the permanents `ctl` controls, phased in, are at
    /// least `n` (CR 611.3a, 700.5). The copy and control layers have been
    /// applied, and no later layer moves a mana cost (CR 700.5a, 707.2).
    #[cold]
    #[inline(never)]
    fn devotion_holds(&self, q: &Ask<'_>, ctl: u8) -> bool {
        let (mask, n) = q.arg;
        // Engine point: the source's own mana cost does not count.
        let but_own = gx_state::mutant::on("static-devotion-skips-its-source");
        let mut have = 0u32;
        for si in stored_slots(self.facts(), zone::battlefield(self.facts().n)) {
            if stored_phased_out(self.facts(), si) || but_own && si == q.e.src as u16 as usize {
                continue;
            }
            if let Some(w) = self.at(si)
                && w.controller() == ctl
            {
                have +=
                    crate::chars::devotion::symbols(self.prog(), self.facts(), &w, si, mask as u8);
            }
        }
        have >= u32::from(n)
    }

    /// Whether the `COLOURS_AMONG` condition `q` holds: a colour, or one of the host's, is the most common
    /// among all permanents phased in, or tied for it, or those of its filter all share one (CR 105.1, 105.2,
    /// 702.26b). The colours are final: no part of the static is of layer 5 or before.
    #[cold]
    #[inline(never)]
    fn colours_hold(&self, q: &Ask<'_>, ctl: u8) -> bool {
        // Engine point (wrong): the permanents of the static's controller alone are counted.
        let own = gx_state::mutant::on("static-common-colour-of-its-controller");
        let (f, cx) = (self.facts(), self.cx());
        let (mut held, mut n) = (crate::chars::colour::Held::default(), 0);
        for si in stored_slots(f, zone::battlefield(f.n)) {
            let Some(w) = self.at(si).filter(|_| !stored_phased_out(f, si)) else {
                continue;
            };
            let asked = |g: &Filter| cx.program_filter(g, q.e, &w, ctl, si);
            if q.filter.is_none_or(asked) && (!own || w.controller() == ctl) {
                held.add(crate::chars::colours(&w));
                n += 1;
            }
        }
        let of = q.arg.0;
        if of & static_cond::SHARED_BY_ALL != 0 {
            // Engine point (wrong, CR 105.2): a colour that two of them have is enough.
            let two = gx_state::mutant::on("static-colour-that-two-share");
            return n > 0 && held.at_least(if two { n.min(2) } else { n }) != 0;
        }
        let asked = if of & static_cond::OF_THE_HOST == 0 {
            1 << (of & 7)
        } else {
            let source = f.slots.get(usize::from(q.e.src as u16));
            // Engine point (wrong, CR 303.4): the colours of the aura and not of its host are asked.
            let aura = gx_state::mutant::on("static-common-colour-of-the-aura");
            let on = |s: &gx_state::store::d01_store_identity_zones::Slot| f.resolve(s.attached);
            let host = source.and_then(|s| {
                self.at(if aura {
                    usize::from(q.e.src as u16)
                } else {
                    on(s)?
                })
            });
            host.map_or(0, |w| crate::chars::colours(&w))
        };
        held.most_common() & asked != 0
    }

    /// Whether the `YARD_SUBTYPE_AT_LEAST` condition holds for its
    /// controller `ctl`: at least `n` cards of the subtype in `ctl`'s own
    /// graveyard (CR 611.3a, 404.1, 205.3), a card of any type counted.
    #[cold]
    #[inline(never)]
    fn yard_subtype_holds(&self, (subtype, n): (u16, u8), ctl: u8) -> bool {
        // Engine point: counts every card of the graveyard, not those of the subtype.
        let subtype = if gx_state::mutant::on("static-yard-subtype-ignored") {
            0
        } else {
            subtype
        };
        // Engine point: every seat's graveyard counts, not only the controller's own.
        let rel = if gx_state::mutant::on("static-yard-subtype-any-owner") {
            0
        } else {
            1
        };
        self.count_yards(0, rel, ctl, subtype) >= i32::from(n)
    }
}

/// The slots of the objects in zone `z` of the store.
#[inline]
fn stored_slots<'a>(f: &'a Facts<'_>, z: u8) -> impl Iterator<Item = usize> + 'a {
    zone::segment(f.order, f.zones, f.index, z)
        .iter()
        .map(|&si| usize::from(si))
}

/// Whether the store has slot `si` phased out, or has no such slot.
#[inline]
fn stored_phased_out(f: &Facts<'_>, si: usize) -> bool {
    let slot = f.slots.get(si);
    slot.is_none_or(|s| s.status & status::PHASED_OUT != 0)
}

/// The tally `id` of `seat` as the store has it.
fn stored_tally(f: &Facts<'_>, seat: usize, id: u16) -> i32 {
    f.history
        .get(seat)
        .and_then(|h| h.get(usize::from(id)))
        .map_or(0, |&t| i32::from(t))
}

/// Whether the store has a commander of `owner` in slot `si`, phased in (CR 903.3,
/// 702.26b).
fn stored_commander(f: &Facts<'_>, si: usize, owner: u8) -> bool {
    use gx_state::event::emit::commander::of;
    f.slots.get(si).is_some_and(|slot| {
        slot.status & status::PHASED_OUT == 0
            && slot.owner() == owner
            && of(slot).is_some()
            // Engine point `second-commander-ignored` (wrong, CR 702.124e):
            // only the first designated commander is "your commander".
            && (of(slot) == Some(0)
                || !gx_state::mutant::on("second-commander-ignored"))
    })
}

impl Board for Walk<'_, '_> {
    #[inline]
    fn facts(&self) -> &Facts<'_> {
        self.f
    }

    #[inline]
    fn prog(&self) -> &dyn Program {
        self.prog
    }

    #[inline]
    fn at(&self, si: usize) -> Option<ChEntry> {
        self.entry(si)
    }

    #[inline]
    fn cx(&self) -> Cx<'_, '_> {
        Cx {
            f: self.f,
            entries: self.entries(),
            prog: self.prog,
            words: self.words,
            stride: self.stride,
            chosen: &self.chosen_memo,
        }
    }
}

/// Whether the step and the active player are those of the packed `mask` (`static_cond::DURING_STEP`; CR 500.1).
fn step_holds(f: &Facts<'_>, mask: u16, ctl: u8) -> bool {
    let active = match mask >> 8 {
        0 => true,
        1 => ctl == f.active,
        2 => ctl != f.active,
        _ => false,
    };
    active && u16::from(f.step) == mask & 0xff
}
