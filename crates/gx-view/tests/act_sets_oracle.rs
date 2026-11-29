//! The per-seat activation sets (`act_sets`, kept by `sba_cand`'s refresh)
//! against a full rebuild: after every event of a seeded game (creates onto
//! the battlefield, deaths into graveyards, taps, control changes of many
//! permanents at once, an ability remover and an anthem in play, rollbacks
//! to undo marks), the incrementally pulled sets equal the sets of a zeroed
//! `derived`, and each equals the definition read off the store and `chars`
//! slot by slot (CR 602.2, 605.1a, 613.1b, 613.1f). Four and eight seats;
//! the checking allocator sees zero allocations (14 "Incremental
//! behaviour"; D4, D6, D11).

gx_alloc::install!();

use gx_prog::spell::{Ability, Spell};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::derive::Buffer;
use gx_view::{act_sets, chars, sba_cand};
use std::sync::{Mutex, MutexGuard};

const CREATURE: u16 = 1 << 3;

/// Cards: 1 a bear (no ability); 2 a lord (other creatures you control get
/// +1/+1) with one activated ability; 3 a remover (creatures its
/// controller controls lose all abilities, layer 6); 4 a mana source (one mana ability); 5 a creature
/// with an activated ability then a mana ability. Routines 100 on are
/// resolution parts: 100 a control change to the effect's controller
/// (613.1b), 101 "loses all abilities" on itself (613.1f).
struct Prog;

const LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];
const REMOVER: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg: 0,
        p,
        t: p,
        from_regs: false,
        cda: false,
        filter,
    }
}

const OTHERS_YOU: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: true,
    attached: false,
};
const YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: false,
    attached: false,
};

fn ability(mana: bool) -> Ability<'static> {
    Ability {
        cost: [0; 8],
        tap: true,
        mana,
        effect: Spell::EMPTY,
        costs: &[],
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            2 => &LORD,
            3 => &REMOVER,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) => part(layer::L7C, Op::ModPt, 1, OTHERS_YOU),
            (3, 0) => part(layer::L6, Op::RemoveAll, 0, YOURS),
            (100, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::SELF)
            },
            (101, 0) => part(layer::L6, Op::RemoveAll, 0, Filter::SELF),
            _ => return None,
        })
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (2, 0) | (5, 0) => Some(ability(false)),
            (4, 0) | (5, 1) => Some(ability(true)),
            _ => None,
        }
    }
}

macro_rules! suite {
    ($m:ident) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m as lay;

            type St = lay::Store;
            type Dv = lay::Derived;
            const N: usize = lay::N;
            const S: usize = lay::S;

            static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
            fn sc() -> MutexGuard<'static, Scratch> {
                SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
            }

            fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, payload: &[u16]) -> bool {
                emit::<J, (), St>(g, d, &mut (), &ev, payload).is_ok()
            }

            fn battlefield(g: &St) -> &[u16] {
                g.zone_slots(zone::battlefield(N))
            }

            fn free_record(g: &St) -> Option<usize> {
                (0..g.ce.len()).find(|&k| g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            }

            /// A `CeAdd` of routine `routine` on `o`, run by seat `ctl`.
            fn ce_add(k: usize, o: u32, routine: u16, ctl: u8, payload: &mut [u16]) -> Event {
                let mut r = CeRecord {
                    src: o,
                    scope: o,
                    routine,
                    dur_kind: dur::END_OF_TURN,
                    ..CeRecord::ZERO
                };
                r.set_controller(ctl);
                r.set_flags(ce_flag::LOCKED);
                assert!(record_to_words(&r, payload));
                Event::new(EventKind::CeAdd, 0).with_a(0).with_c(k as u32)
            }

            /// Every slot is a battlefield permanent or empty; a third of
            /// the board is created up front so every card is in play.
            fn random_event(g: &St, rng: &mut Xoshiro256, payload: &mut [u16]) -> Option<Event> {
                let bf = battlefield(g);
                let pick = |rng: &mut Xoshiro256| {
                    bf.get(rng.below(bf.len().max(1) as u32) as usize).copied()
                };
                let seat = rng.below(N as u32);
                Some(match rng.below(10) {
                    0..=2 => {
                        let slot =
                            (0..S as u32).find(|&s| g.slots[s as usize].zone == zone::NONE)?;
                        let to = if rng.below(4) == 0 {
                            zone::graveyard(seat as usize)
                        } else {
                            zone::battlefield(N)
                        };
                        Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                            .with_b((1 + rng.below(5)) | seat << 24)
                    }
                    3 => {
                        let o = g.obj(pick(rng)?)?.to_u32();
                        let to = zone::graveyard(seat as usize);
                        Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Destroy)
                    }
                    4 => {
                        // A graveyard card returns: control of its face
                        // follows the new incarnation.
                        let gy = g.zone_slots(zone::graveyard(seat as usize));
                        let s = *gy.get(rng.below(gy.len().max(1) as u32) as usize)?;
                        let o = g.obj(s)?.to_u32();
                        let to = zone::battlefield(N);
                        Event::zone_move(0, o, pack_dest(to, Pos::Bottom), Cause::Effect)
                    }
                    5 => Event::tap(0, g.obj(pick(rng)?)?.to_u32()),
                    6 => {
                        let k = free_record(g)?;
                        let o = g.obj(pick(rng)?)?.to_u32();
                        ce_add(k, o, 100, seat as u8, payload)
                    }
                    7 => {
                        let k = free_record(g)?;
                        let o = g.obj(pick(rng)?)?.to_u32();
                        ce_add(k, o, 101, seat as u8, payload)
                    }
                    8 => {
                        let k =
                            (0..g.ce.len()).find(|&k| g.ce_free[k / 32] & (1 << (k % 32)) == 0)?;
                        Event::new(EventKind::CeEnd, 0).with_c(k as u32)
                    }
                    _ => Event::untap(0, g.obj(pick(rng)?)?.to_u32()),
                })
            }

            /// Pulls `sba_cand` current, with the checking allocator armed.
            fn pull(g: &St, d: &mut Dv) {
                let armed = gx_alloc::check::arm();
                sba_cand::pull(g, d, &Prog, &mut *sc()).expect("sba_cand builds");
                assert_eq!(armed.disarm(), 0);
            }

            /// The sets by definition, from the store and `chars` alone.
            fn defined(g: &St, d: &Dv, seat: usize, mana: bool) -> Vec<u16> {
                let v = d.view();
                (0..S)
                    .filter(|&si| {
                        let s = &g.slots[si];
                        let e = chars::get(&v, si).unwrap();
                        let abs: Vec<_> = (0..act_sets::MAX_ABILITIES)
                            .map_while(|i| Prog.ability(s.card, s.face, i))
                            .collect();
                        s.zone == zone::battlefield(N)
                            && usize::from(e.controller()) == seat
                            && e.flags & chars::ch_flag::LOST_ALL == 0
                            && if mana {
                                abs.iter().any(|a| a.mana)
                            } else {
                                !abs.is_empty()
                            }
                    })
                    .map(|si| si as u16)
                    .collect()
            }

            /// Returns the number of members checked.
            fn check(g: &St, d: &mut Dv, full: &mut Dv, what: &str) -> usize {
                pull(g, d);
                *full = Dv::ZERO;
                pull(g, full);
                let mut n = 0;
                for seat in 0..N {
                    for mana in [false, true] {
                        let got: Vec<u16> =
                            act_sets::set(&d.view(), seat, mana).members().collect();
                        let want = defined(g, d, seat, mana);
                        assert_eq!(got, want, "{what}: seat {seat} mana {mana}");
                        let fresh: Vec<u16> =
                            act_sets::set(&full.view(), seat, mana).members().collect();
                        assert_eq!(got, fresh, "{what}: rebuild, seat {seat} mana {mana}");
                        n += got.len();
                    }
                }
                assert_eq!(
                    d.mana_potential[..act_sets::bytes(N, S)],
                    full.mana_potential[..act_sets::bytes(N, S)],
                    "{what}: set bytes and word masks"
                );
                n
            }

            #[test]
            fn activation_sets_equal_a_rebuild_and_the_definition() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut payload = [0u16; RECORD_WORDS];
                let (mut members, mut moved) = (0usize, 0usize);
                for seed in 1..=3u64 {
                    *g = St::EMPTY;
                    *d = Dv::ZERO;
                    let mut rng = Xoshiro256::from_seed(seed);
                    // Every card on every seat's battlefield first, so
                    // control of many permanents is in play from the start.
                    for s in 0..(3 * N) as u32 {
                        let ev = Event::zone_move(
                            0,
                            s,
                            pack_dest(zone::battlefield(N), Pos::Bottom),
                            Cause::Create,
                        )
                        .with_b((1 + s % 4) | (s % N as u32) << 24);
                        assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                    }
                    let mut mark = None;
                    for step in 0..400u32 {
                        match (rng.below(30), mark) {
                            (0, None) => mark = open_mark::<Undo, (), St>(&mut g, &()).ok(),
                            (1, Some(h)) => {
                                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[])
                                    .expect("rollback");
                                mark = None;
                            }
                            _ => {
                                if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                                    let ok = if mark.is_some() {
                                        em::<Undo>(&mut g, &mut d, ev, &payload)
                                    } else {
                                        em::<NoJournal>(&mut g, &mut d, ev, &payload)
                                    };
                                    moved += usize::from(ok);
                                }
                            }
                        }
                        // Pull every other step, so changes gather over
                        // several events before a refresh reads them.
                        if step % 2 == 0 {
                            members +=
                                check(&g, &mut d, &mut full, &format!("seed {seed} step {step}"));
                        }
                    }
                    if let Some(h) = mark {
                        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[])
                            .expect("rollback");
                    }
                    members += check(&g, &mut d, &mut full, "after the last rollback");
                }
                assert!(moved > 300, "events applied: {moved}");
                assert!(members > 300, "members compared: {members}");
            }

            /// A fork copies the sets: the forked `derived` reads the same
            /// members, then follows the same events as the original.
            #[test]
            fn a_fork_carries_the_activation_sets() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut payload = [0u16; RECORD_WORDS];
                let mut rng = Xoshiro256::from_seed(9);
                for s in 0..(3 * N) as u32 {
                    let ev = Event::zone_move(
                        0,
                        s,
                        pack_dest(zone::battlefield(N), Pos::Bottom),
                        Cause::Create,
                    )
                    .with_b((1 + s % 4) | (s % N as u32) << 24);
                    assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                }
                pull(&g, &mut d);
                let (mut fg, mut fd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                gx_state::fork::$m::fork(&g, &d, &mut fg, &mut fd);
                for _ in 0..200 {
                    if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                        em::<NoJournal>(&mut g, &mut d, ev, &payload);
                        em::<NoJournal>(&mut fg, &mut fd, ev, &payload);
                    }
                    pull(&g, &mut d);
                    pull(&fg, &mut fd);
                    for seat in 0..N {
                        for mana in [false, true] {
                            assert!(
                                act_sets::set(&d.view(), seat, mana)
                                    .members()
                                    .eq(act_sets::set(&fd.view(), seat, mana).members()),
                                "seat {seat} mana {mana}"
                            );
                        }
                    }
                }
            }
        }
    };
}

suite!(n4);
suite!(n8);
