//! The fresh mask and every change-driven view against `verify`'s oracle:
//! after each event of a long seeded sequence (creates, zone moves, taps,
//! counters, damage, life, rollbacks to undo marks), the incrementally pulled
//! views equal a full rebuild from a zeroed `derived`, at four and eight
//! seats, and a pull with nothing bumped since is `Fresh` without work
//! (03 "Incremental behaviour", 06 "Incremental behaviour", 14 "Incremental
//! behaviour"; D4, D6, D11; CR 400.7, 613.1, 704.3).

gx_alloc::install!();

use gx_state::event::{Event, EventKind, SEAT_NONE, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{self, Buffer, NoProgram, Pull, ViewId};

/// The views a pull of these three reaches: `ce`, `chars`, both indexes and
/// `sba_cand` (D4 order).
const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

macro_rules! oracle {
    ($m:ident, $name:ident, $seeds:expr, $steps:expr) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

            fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> bool {
                emit::<J, (), St>(g, d, &mut (), &ev, &[]).is_ok()
            }

            fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) -> u8 {
                let mut views = 0u8;
                for v in TOP {
                    match derive::pull(g, d, &NoProgram, w, v).expect("built") {
                        Pull::Fresh => {}
                        Pull::Refreshed { views: m, .. } => views |= m,
                    }
                }
                views
            }

            /// Every view's bytes, `chars`' per-slot `gen` and `changed`
            /// aside (they count this buffer's history, 06 "Data").
            fn same(a: &Dv, b: &Dv) -> bool {
                let (va, vb) = (a.view(), b.view());
                let chars = (0..S).all(|s| {
                    let mut x = gx_view::chars::get(&va, s)
                        .unwrap_or(gx_state::store::d06_layers::ChEntry::ZERO);
                    let mut y = gx_view::chars::get(&vb, s)
                        .unwrap_or(gx_state::store::d06_layers::ChEntry::ZERO);
                    (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
                    x == y
                });
                chars
                    && a.ce_entries == b.ce_entries
                    && a.ce_orders == b.ce_orders
                    && a.trig_index == b.trig_index
                    && a.repl_index == b.repl_index
                    && a.sba_cand == b.sba_cand
            }

            /// The dirty summary names every slot whose mask holds a facet
            /// some view reads (03 "Incremental behaviour").
            fn summary_covers(d: &mut Dv) -> bool {
                let r = gx_state::event::EmitDerived::regions(d);
                (0..S).all(|si| {
                    r.dirty_slot(si) & gx_state::event::emit::ANY_READ == 0
                        || r.summary_word(si / 64) & (1 << (si % 64)) != 0
                })
            }

            fn random_event(g: &St, rng: &mut Xoshiro256, next: &mut u32) -> Option<Event> {
                let seat = rng.below(N as u32) as u8;
                let bf = g.zone_slots(zone::battlefield(N));
                let pick = |rng: &mut Xoshiro256, z: &[u16]| -> Option<u32> {
                    let s = *z.get(rng.below(z.len().max(1) as u32) as usize)?;
                    g.obj(s).map(|o| o.to_u32())
                };
                Some(match rng.below(12) {
                    0 if (*next as usize) < S / 2 => {
                        let to = if rng.below(2) == 0 {
                            zone::battlefield(N)
                        } else {
                            zone::library(seat as usize)
                        };
                        let ev =
                            Event::zone_move(0, *next, pack_dest(to, Pos::Bottom), Cause::Create)
                                .with_b(*next | u32::from(seat) << 24);
                        *next += 1;
                        ev
                    }
                    1 => {
                        let o = pick(rng, bf)?;
                        let to = match rng.below(3) {
                            0 => zone::graveyard(seat as usize),
                            1 => zone::hand(seat as usize),
                            _ => zone::library(seat as usize),
                        };
                        Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Effect)
                    }
                    2 => {
                        let o = pick(rng, g.zone_slots(zone::hand(seat as usize)))?;
                        Event::zone_move(
                            0,
                            o,
                            pack_dest(zone::battlefield(N), Pos::Bottom),
                            Cause::Effect,
                        )
                    }
                    3 => {
                        let o = pick(rng, g.zone_slots(zone::library(seat as usize)))?;
                        Event::draw(0, seat, o)
                    }
                    4 | 5 => {
                        let o = pick(rng, bf)?;
                        if rng.below(2) == 0 {
                            Event::tap(0, o)
                        } else {
                            Event::untap(0, o)
                        }
                    }
                    6 | 7 => {
                        let o = pick(rng, bf)?;
                        let k = if rng.below(2) == 0 {
                            EventKind::AddCounters
                        } else {
                            EventKind::RemoveCounters
                        };
                        Event::new(k, 0)
                            .with_seat(SEAT_NONE)
                            .with_a(o)
                            .with_c(1 + rng.below(3) | (1 + rng.below(2)) << 8)
                    }
                    8 => {
                        let o = pick(rng, bf)?;
                        Event::new(EventKind::MarkDamage, 0)
                            .with_a(o)
                            .with_c(1 + rng.below(3))
                    }
                    9 => Event::new(EventKind::ClearDamage, 0).with_a(pick(rng, bf)?),
                    10 => Event::lose_life(0, seat, rng.below(6), 0),
                    _ => Event::gain_life(0, seat, rng.below(6), 0),
                })
            }

            /// The incremental views equal a rebuild from zero after every
            /// event and every rollback; a repeat pull is `Fresh`.
            #[test]
            fn $name() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut w = Box::new(Scratch::ZERO);
                let (mut fresh_hits, mut refreshes, mut steps) = (0u32, 0u32, 0u32);
                let mut full_steps = 0u32;
                for seed in $seeds {
                    *g = St::EMPTY;
                    *d = Dv::ZERO;
                    let mut rng = Xoshiro256::from_seed(seed);
                    let mut next = 0u32;
                    for _ in 0..(6 * N) {
                        if let Some(ev) = random_event(&g, &mut rng, &mut next) {
                            em::<NoJournal>(&mut g, &mut d, ev);
                        }
                    }
                    let armed = gx_alloc::check::arm();
                    let mut mark = None;
                    for step in 0..$steps {
                        steps += 1;
                        match (rng.below(40), mark) {
                            (0, None) => mark = open_mark::<Undo, (), St>(&mut g, &()).ok(),
                            (1, Some(h)) => {
                                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[])
                                    .expect("rollback");
                                mark = None;
                            }
                            _ => {
                                if let Some(ev) = random_event(&g, &mut rng, &mut next) {
                                    if mark.is_some() {
                                        em::<Undo>(&mut g, &mut d, ev);
                                    } else {
                                        em::<NoJournal>(&mut g, &mut d, ev);
                                    }
                                }
                            }
                        }
                        assert!(summary_covers(&mut d), "seed {seed} step {step}: summary");
                        // Every third step pulls `chars` alone, so the `chars`
                        // moves gather over several refreshes before
                        // `sba_cand` reads them (09 "Incremental behaviour").
                        if step % 3 == 1 {
                            derive::pull(&*g, &mut *d, &NoProgram, &mut *w, ViewId::Chars)
                                .expect("chars");
                            continue;
                        }
                        full_steps += 1;
                        if pull_all(&g, &mut d, &mut w) != 0 {
                            refreshes += 1;
                        }
                        // Nothing bumped since: one load and a test (P3).
                        if pull_all(&g, &mut d, &mut w) == 0 {
                            fresh_hits += 1;
                        }
                        assert!(summary_covers(&mut d), "seed {seed} step {step}: summary");
                        *full = Dv::ZERO;
                        pull_all(&g, &mut full, &mut w);
                        assert!(same(&d, &full), "seed {seed} step {step}");
                    }
                    if let Some(h) = mark {
                        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[])
                            .expect("rollback");
                    }
                    assert_eq!(armed.disarm(), 0);
                }
                assert!(refreshes > 0);
                assert!(full_steps > 0 && full_steps < steps);
                assert_eq!(fresh_hits, full_steps, "a repeat pull is Fresh");
            }
        }
    };
}

oracle!(
    n4,
    incremental_views_equal_a_rebuild_at_four_seats,
    1..=3u64,
    700
);
oracle!(
    n8,
    incremental_views_equal_a_rebuild_at_eight_seats,
    1..=2u64,
    500
);
