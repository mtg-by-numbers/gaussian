//! The 613 layer walk over hand-built programs: CeRecords from `CeAdd` and
//! `CeEnd`, statics as `ce` entries, the incremental walk against a full
//! recompute after every emit and after rollback, no work when nothing is
//! dirty, and no allocation (docs/hld/06-layers.md "The walk over R",
//! "Incremental behaviour", "Invariants and verify"; CR 604.3, 611.2a,
//! 611.2c, 611.3a, 613.1, 613.3, 613.4, 613.6, 613.7; D1, D4, D6, D9, D11).

gx_alloc::install!();

use gx_state::event::emit::{RECORD_WORDS, ce_flag, ce_scope, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, zone_bit};
use gx_view::derive::{self, Buffer, Pull, ViewId};
use gx_view::{ce, chars};
use std::sync::{Mutex, MutexGuard};

use gx_compile::layout::types::{ARTIFACT, CREATURE};
const FLYING: u64 = 1;

// ---------------------------------------------------------------- program

/// Cards: 1 a 2/2 bear; 2 a lord (other creatures you control get +1/+1,
/// 613.4c); 3 an ability remover with a set P/T part (creatures lose all
/// abilities and are 1/1: layers 6 and 7b, one effect, 613.6); 4 a CDA
/// creature whose P/T is 5/5 in every zone (604.3, 613.4a); 5 a 1/1 flier.
/// Routines 100 on are resolution parts: a +X/+X pump from regs (611.2d),
/// a control change to the effect's controller (613.1b), a P/T switch
/// (613.4d), and "becomes an artifact" (613.1d).
struct Prog;

const LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];
const REMOVER: [Static; 1] = [Static {
    routine: 3,
    parts: 2,
    zones: 0,
}];
const CDA: [Static; 1] = [Static {
    routine: 4,
    parts: 1,
    zones: zone_bit::ALL,
}];

const fn part(layer: u8, op: Op, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg: 0,
        p,
        t,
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
const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (p, t, kw) = match card {
            1 => (2, 2, 0),
            2 => (1, 1, 0),
            3 => (0, 4, 0),
            4 => (0, 0, 0),
            5 => (1, 1, FLYING),
            // Card 6: a 3/3 with protection from white (CR 702.16a).
            6 => {
                return Face {
                    types: CREATURE,
                    power: 3,
                    toughness: 3,
                    keywords: gx_view::chars::kw::PROTECTION,
                    protection: 1,
                    name: 6,
                    ..Face::default()
                };
            }
            // The replacement stubs (`repl_index::stub`) are 1/1 creatures here.
            0xFF00.. => (1, 1, 0),
            _ => return Face::default(),
        };
        Face {
            types: CREATURE,
            power: p,
            toughness: t,
            keywords: kw,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &LORD,
            3 => &REMOVER,
            4 => &CDA,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) => part(layer::L7C, Op::ModPt, 1, 1, OTHERS_YOU),
            (3, 0) => part(layer::L6, Op::RemoveAll, 0, 0, ALL_CREATURES),
            (3, 1) => part(layer::L7B, Op::SetPt, 1, 1, ALL_CREATURES),
            (4, 0) => Part {
                cda: true,
                ..part(layer::L7A, Op::SetPt, 5, 5, Filter::SELF)
            },
            (100, 0) => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::SELF)
            },
            (102, 0) => part(layer::L7D, Op::Switch, 0, 0, Filter::SELF),
            (103, 0) => Part {
                arg: ARTIFACT as u64,
                ..part(layer::L4, Op::AddTypes, 0, 0, Filter::SELF)
            },
            (104, 0) => part(layer::L1B, Op::SetPt, 0, 0, Filter::SELF),
            // CR 612.8: a name set, in one effect with a layer-4 part.
            (106, 0) => Part { arg: 77, ..part(layer::L3, Op::SetName, 0, 0, Filter::SELF) },
            (106, 1) => Part { arg: ARTIFACT as u64, ..part(layer::L4, Op::AddTypes, 0, 0, Filter::SELF) },
            (105, 0) => part(layer::L1A, Op::Copy, 0, 0, Filter::SELF),
            _ => return None,
        })
    }
}

/// The suite at one store size: every test runs at four and at eight
/// seats (D17).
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

            // ---------------------------------------------------------------- game

            fn em<J: gx_state::journal::Journal>(
                g: &mut St,
                d: &mut Dv,
                ev: Event,
                payload: &[u16],
            ) -> bool {
                emit::<J, (), St>(g, d, &mut (), &ev, payload).is_ok()
            }

            fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32, to: u8) -> bool {
                let ev = Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                    .with_b(card | owner << 24);
                em::<NoJournal>(g, d, ev, &[])
            }

            fn free_record(g: &St) -> Option<usize> {
                (0..g.ce.len()).find(|&k| g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            }

            /// A `CeAdd` row and its staged payload: routine `routine` part 0, scope
            /// one locked object (611.2c), regs (611.2d), controller `ctl`.
            fn ce_add(
                k: usize,
                src: u32,
                target: u32,
                routine: u16,
                regs: [i16; 3],
                ctl: u8,
                payload: &mut [u16],
            ) -> Event {
                let mut r = CeRecord {
                    src,
                    scope: target,
                    routine,
                    regs,
                    dur_kind: dur::END_OF_TURN,
                    ..CeRecord::ZERO
                };
                r.set_controller(ctl);
                r.set_flags(ce_flag::LOCKED);
                assert!(record_to_words(&r, payload));
                Event::new(EventKind::CeAdd, 0).with_a(0).with_c(k as u32)
            }

            fn battlefield(g: &St) -> &[u16] {
                g.zone_slots(zone::battlefield(N))
            }

            /// Four seats, each with a bear, a lord or a CDA creature on the battlefield.
            fn game() -> (Box<St>, Box<Dv>, Box<Dv>) {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let fresh = Box::new(Dv::ZERO);
                for s in 0..N as u32 {
                    assert!(create(&mut g, &mut d, 2 * s, 1, s, zone::battlefield(N)));
                    assert!(create(
                        &mut g,
                        &mut d,
                        2 * s + 1,
                        2 + s % 3 * 2 % 4,
                        s,
                        zone::battlefield(N)
                    ));
                }
                (g, d, fresh)
            }

            /// The chars fields of every slot, gen and changed masked (they count
            /// refreshes, which differ between the incremental and the full path).
            fn same_chars(a: &Dv, b: &Dv) -> Result<(), usize> {
                let (va, vb) = (a.view(), b.view());
                for s in 0..S {
                    let mask = |e: Option<ChEntry>| {
                        e.map(|e| ChEntry {
                            r#gen: 0,
                            changed: 0,
                            ..e
                        })
                    };
                    if mask(chars::get(&va, s)) != mask(chars::get(&vb, s)) {
                        return Err(s);
                    }
                }
                Ok(())
            }

            fn full_equals(g: &St, d: &mut Dv, fresh: &mut Dv) {
                chars::pull(g, d, &Prog, &mut *sc()).expect("chars builds");
                *fresh = Dv::ZERO;
                chars::pull(g, fresh, &Prog, &mut *sc()).expect("chars builds");
                assert_eq!(same_chars(d, fresh), Ok(()));
            }

            fn random_event(g: &St, rng: &mut Xoshiro256, payload: &mut [u16]) -> Option<Event> {
                let bf = battlefield(g);
                let pick = |rng: &mut Xoshiro256| {
                    bf.get(rng.below(bf.len().max(1) as u32) as usize).copied()
                };
                Some(match rng.below(8) {
                    0 => {
                        let k = free_record(g)?;
                        let o = g.obj(pick(rng)?)?.to_u32();
                        let routine = 100 + rng.below(4) as u16;
                        let x = rng.below(5) as i16 - 2;
                        ce_add(
                            k,
                            o,
                            o,
                            routine,
                            [x, x, 0],
                            rng.below(N as u32) as u8,
                            payload,
                        )
                    }
                    1 => {
                        let k =
                            (0..g.ce.len()).find(|&k| g.ce_free[k / 32] & (1 << (k % 32)) == 0)?;
                        Event::new(EventKind::CeEnd, 0).with_c(k as u32)
                    }
                    2 => {
                        let o = g.obj(pick(rng)?)?.to_u32();
                        let to = zone::graveyard(rng.below(N as u32) as usize);
                        Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Destroy)
                    }
                    3 => {
                        let slot =
                            (0..S as u32).find(|&s| g.slots[s as usize].zone == zone::NONE)?;
                        let card = 1 + rng.below(5);
                        let ev = Event::zone_move(
                            0,
                            slot,
                            pack_dest(zone::battlefield(N), Pos::Bottom),
                            Cause::Create,
                        );
                        ev.with_b(card | rng.below(N as u32) << 24)
                    }
                    4 => Event::tap(0, g.obj(pick(rng)?)?.to_u32()),
                    _ => Event::untap(0, g.obj(pick(rng)?)?.to_u32()),
                })
            }

            // ---------------------------------------------------------------- tests

            /// After every emit of seeded random CE adds and ends, creates, deaths and
            /// taps, the incremental `chars` equals a full recompute from the store
            /// (06 "Invariants and verify"); nothing allocates.
            #[test]
            fn incremental_walk_equals_full_recompute() {
                for seed in 1..4u64 {
                    let (mut g, mut d, mut fresh) = game();
                    let mut rng = Xoshiro256::from_seed(seed);
                    let mut payload = [0u16; RECORD_WORDS];
                    let armed = gx_alloc::check::arm();
                    full_equals(&g, &mut d, &mut fresh);
                    for _ in 0..300 {
                        if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                            em::<NoJournal>(&mut g, &mut d, ev, &payload);
                        }
                        if rng.below(2) == 0 {
                            full_equals(&g, &mut d, &mut fresh);
                        }
                    }
                    full_equals(&g, &mut d, &mut fresh);
                    assert_eq!(armed.disarm(), 0);
                }
            }

            /// A rollback to an undo mark restores `CeRecord`s, their free mask and the
            /// stamp counter; the next pull equals a full recompute and the state at the
            /// mark (D6; 03 "Undo marks").
            #[test]
            fn rollback_restores_effects_and_chars() {
                for seed in 7..10u64 {
                    let (mut g, mut d, mut fresh) = game();
                    let mut rng = Xoshiro256::from_seed(seed);
                    let mut payload = [0u16; RECORD_WORDS];
                    let mut at_mark = Box::new(Dv::ZERO);
                    let armed = gx_alloc::check::arm();
                    for round in 0..20 {
                        full_equals(&g, &mut d, &mut fresh);
                        *at_mark = *fresh;
                        let before = (g.ce, g.ce_free, g.header.next_ts);
                        let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                        for i in 0..8 {
                            if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                                em::<Undo>(&mut g, &mut d, ev, &payload);
                            }
                            if i % 3 == 0 {
                                full_equals(&g, &mut d, &mut fresh);
                            }
                        }
                        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
                        assert_eq!(
                            (g.ce, g.ce_free, g.header.next_ts),
                            before,
                            "seed {seed} round {round}"
                        );
                        full_equals(&g, &mut d, &mut fresh);
                        assert_eq!(same_chars(&d, &at_mark), Ok(()));
                        for _ in 0..3 {
                            if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                                em::<NoJournal>(&mut g, &mut d, ev, &payload);
                            }
                        }
                    }
                    assert_eq!(armed.disarm(), 0);
                }
            }

            /// A pull with nothing dirty does no work: one stamp compare per view. A
            /// tap re-walks one slot (R = 1), and a `CeAdd` refreshes `ce` and then
            /// `chars` (F1: a refreshed `ce` makes `chars` stale).
            #[test]
            fn pull_with_nothing_dirty_does_no_work() {
                let (mut g, mut d, _) = game();
                let mut payload = [0u16; RECORD_WORDS];
                let armed = gx_alloc::check::arm();
                let first = chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert!(matches!(first, Pull::Refreshed { views: 3, .. }));
                let g0 = derive::view_generation(&*d, ViewId::Chars);
                for _ in 0..50 {
                    assert_eq!(
                        chars::pull(&*g, &mut *d, &Prog, &mut *sc()),
                        Ok(Pull::Fresh)
                    );
                }
                assert_eq!(derive::view_generation(&*d, ViewId::Chars), g0);
                let bear = g.obj(battlefield(&g)[0]).unwrap().to_u32();
                assert!(em::<NoJournal>(&mut g, &mut d, Event::tap(0, bear), &[]));
                assert_eq!(
                    chars::pull(&*g, &mut *d, &Prog, &mut *sc()),
                    Ok(Pull::Refreshed {
                        views: ViewId::Chars.bit(),
                        entries: 1
                    })
                );
                // F1: ce refreshed on its own still leaves chars stale.
                let ev = ce_add(0, bear, bear, 100, [3, 3, 0], 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                assert!(matches!(
                    ce::pull(&*g, &mut *d, &Prog, &mut *sc()),
                    Ok(Pull::Refreshed { views: 1, .. })
                ));
                assert!(matches!(
                    chars::pull(&*g, &mut *d, &Prog, &mut *sc()),
                    Ok(Pull::Refreshed { views: 2, .. })
                ));
                let v = d.view();
                assert_eq!(
                    chars::power(&v, battlefield(&g)[0] as usize),
                    Some(6),
                    "2/2, +1/+1 from its lord, +3/+3"
                );
                assert_eq!(armed.disarm(), 0);
            }

            /// 613.4: CDA (7a) then set (7b) then modify (7c) then switch (7d); 613.1b
            /// control; 613.1d types; 611.2c a locked pump stays with its object only.
            #[test]
            fn layers_apply_in_order() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut payload = [0u16; RECORD_WORDS];
                assert!(create(&mut g, &mut d, 0, 4, 0, zone::battlefield(N))); // CDA 5/5
                assert!(create(&mut g, &mut d, 1, 1, 0, zone::battlefield(N))); // bear 2/2
                let cda = g.obj(0).unwrap().to_u32();
                let bear = g.obj(1).unwrap().to_u32();
                let armed = gx_alloc::check::arm();
                for (k, (o, routine, x)) in
                    [(cda, 102, 0), (cda, 100, 1), (bear, 101, 0), (bear, 103, 0)]
                        .into_iter()
                        .enumerate()
                {
                    let ev = ce_add(k, o, o, routine, [x, 2 * x, 0], 2, &mut payload);
                    assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                }
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let v = d.view();
                // 5/5 (7a), +1/+2 (7c) = 6/7, then switched (7d) = 7/6, though the switch is older.
                assert_eq!(
                    (chars::power(&v, 0), chars::toughness(&v, 0)),
                    (Some(7), Some(6))
                );
                let b = chars::get(&v, 1).unwrap();
                assert_eq!(b.controller(), 2);
                assert_eq!(chars::types(&b), CREATURE | ARTIFACT);
                // A new bear is not pumped by an effect locked to the first (611.2c).
                assert!(create(&mut g, &mut d, 2, 1, 0, zone::battlefield(N)));
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert_eq!(chars::power(&d.view(), 2), Some(2));
                assert_eq!(armed.disarm(), 0);
            }

            /// 611.3a, 613.4c: a lord pumps other creatures its controller controls,
            /// including one that enters after it, and not an opponent's. 604.3: the
            /// CDA defines P/T in the graveyard and in hand too.
            #[test]
            fn statics_follow_the_board() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                assert!(create(&mut g, &mut d, 0, 2, 0, zone::battlefield(N)));
                assert!(create(&mut g, &mut d, 1, 1, 0, zone::battlefield(N)));
                assert!(create(&mut g, &mut d, 2, 1, 1, zone::battlefield(N)));
                assert!(create(&mut g, &mut d, 3, 4, 1, zone::graveyard(1)));
                assert!(create(&mut g, &mut d, 4, 4, 1, zone::hand(1)));
                let armed = gx_alloc::check::arm();
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let v = d.view();
                assert_eq!(
                    chars::power(&v, 0),
                    Some(1),
                    "the lord does not pump itself"
                );
                assert_eq!(chars::power(&v, 1), Some(3));
                assert_eq!(chars::power(&v, 2), Some(2), "an opponent's bear");
                assert_eq!(chars::power(&v, 3), Some(5), "CDA in the graveyard");
                assert_eq!(chars::power(&v, 4), Some(5), "CDA in hand");
                assert!(create(&mut g, &mut d, 5, 1, 0, zone::battlefield(N)));
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert_eq!(
                    chars::power(&d.view(), 5),
                    Some(3),
                    "entered after the lord"
                );
                // The lord dies: its static goes with it (604.7, 611.3b, no LKI).
                let lord = g.obj(0).unwrap().to_u32();
                let ev = Event::zone_move(
                    0,
                    lord,
                    pack_dest(zone::graveyard(0), Pos::Top),
                    Cause::Destroy,
                );
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert_eq!(chars::power(&d.view(), 5), Some(2));
                assert_eq!(armed.disarm(), 0);
            }

            /// 613.1f, 614.4: a permanent that lost all its abilities offers no
            /// replacement effect.
            #[test]
            fn lost_abilities_offer_no_replacement() {
                use gx_view::repl_index::{self, stub};
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let card = stub::DRAW_TWO as u32;
                assert!(create(&mut g, &mut d, 0, card, 0, zone::battlefield(N)));
                let armed = gx_alloc::check::arm();
                let n = repl_index::count(
                    &repl_index::pull(&*g, &mut *d, &Prog, &mut *sc())
                        .unwrap()
                        .live(),
                );
                assert!(n > 0);
                assert!(create(&mut g, &mut d, 1, 3, 1, zone::battlefield(N))); // remover
                let n = repl_index::count(
                    &repl_index::pull(&*g, &mut *d, &Prog, &mut *sc())
                        .unwrap()
                        .live(),
                );
                assert_eq!(n, 0, "the stub lost its abilities");
                assert_eq!(armed.disarm(), 0);
            }

            /// 708.2a: a face-down permanent has no printed abilities, so a face-down
            /// lord's static does not apply.
            #[test]
            fn face_down_statics_do_not_apply() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                assert!(create(&mut g, &mut d, 0, 2, 0, zone::battlefield(N))); // lord
                assert!(create(&mut g, &mut d, 1, 1, 0, zone::battlefield(N))); // bear
                g.slots[0].status |= gx_state::zone::status::FACE_DOWN;
                let armed = gx_alloc::check::arm();
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert_eq!(armed.disarm(), 0);
                assert_eq!(chars::power(&d.view(), 1), Some(2), "no lord bonus");
            }

            /// 406.3a, 708.2a: face down on the battlefield is a 2/2 creature; face down in
            /// exile is a card with no characteristics.
            #[test]
            fn face_down_in_exile_has_no_characteristics() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                assert!(create(&mut g, &mut d, 0, 1, 0, zone::battlefield(N))); // bear
                assert!(create(&mut g, &mut d, 1, 1, 0, zone::exile(N))); // bear
                for s in 0..2 {
                    g.slots[s].status |= gx_state::zone::status::FACE_DOWN;
                }
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let v = d.view();
                let of = |s| chars::get(&v, s).map(|e| (chars::types(&e), e.power, e.toughness));
                assert_eq!(of(0), Some((CREATURE, 2, 2)));
                assert_eq!(of(1), Some((0, 0, 0)));
            }

            /// 613.6 and 613.1f: an ability remover with a set-P/T part makes every
            /// creature 1/1 and keyword-less; a lord whose ability is removed in layer 6
            /// before its layer-7c part is dormant, while the remover's own 7b part,
            /// started in layer 6, still applies to the remover though it lost its
            /// abilities.
            #[test]
            fn ability_removal_and_started_effects() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                assert!(create(&mut g, &mut d, 0, 2, 0, zone::battlefield(N))); // lord
                assert!(create(&mut g, &mut d, 1, 5, 0, zone::battlefield(N))); // flier
                assert!(create(&mut g, &mut d, 2, 3, 1, zone::battlefield(N))); // remover
                let armed = gx_alloc::check::arm();
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let v = d.view();
                for s in 0..3 {
                    let e = chars::get(&v, s).unwrap();
                    assert_eq!((e.power, e.toughness), (1, 1), "slot {s}");
                    assert_eq!(chars::keywords(&e), 0);
                    assert_ne!(e.flags & chars::ch_flag::LOST_ALL, 0);
                }
                assert_eq!(armed.disarm(), 0);
            }

            /// A CE whose layer is not built (1b) makes `chars` report so instead
            /// of a wrong answer.
            #[test]
            fn unbuilt_layers_report_not_built() {
                let (mut g, mut d, _) = game();
                let mut payload = [0u16; RECORD_WORDS];
                let bear = g.obj(battlefield(&g)[0]).unwrap().to_u32();
                let armed = gx_alloc::check::arm();
                let ev = ce_add(0, bear, bear, 104, [0; 3], 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                assert_eq!(
                    chars::pull(&*g, &mut *d, &Prog, &mut *sc()),
                    Err(derive::DeriveError::NotBuilt(ViewId::Chars))
                );
                assert!(ce::needs_unbuilt(&d.view()));
                assert_eq!(armed.disarm(), 0);
            }

            /// 612.8, 613.1c, 707.2: a set name takes the place of the printed one and of a copied one,
            /// whichever effect is newer; without the effect the copied name is back.
            #[test]
            fn a_name_set_in_layer_3() {
                let (mut g, mut d, _) = game();
                let bear = g.obj(battlefield(&g)[0]).unwrap().to_u32();
                let si = gx_state::store::ObjRef::from_u32(bear).slot as usize;
                let mut payload = [0u16; RECORD_WORDS];
                let pull = |g: &St, d: &mut Dv| {
                    chars::pull(g, d, &Prog, &mut *sc()).unwrap();
                    let e = chars::get(&d.view(), si).unwrap();
                    (e.name, chars::types(&e) & ARTIFACT != 0)
                };
                let printed = pull(&g, &mut d);
                assert_ne!(printed, (77, false));
                let ev = ce_add(0, bear, bear, 106, [0; 3], 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                assert_eq!(pull(&g, &mut d), (77, true));
                assert!(!ce::needs_unbuilt(&d.view()));
                let v = gx_view::ce::part::copy_val::pack(3, 0, 0);
                let regs = gx_view::ce::part::copy_val::to_regs(v);
                let ev = ce_add(1, bear, bear, 105, regs, 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                assert_eq!(pull(&g, &mut d), (77, true));
                let end = Event::new(gx_state::event::EventKind::CeEnd, 0).with_c(0);
                assert!(em::<NoJournal>(&mut g, &mut d, end, &[]));
                assert_eq!(pull(&g, &mut d), (3, false));
            }

            /// 707.2, 613.2a: a copy effect in sublayer 1a gives the bear the
            /// copiable values of card 3 (0/4); the 7c pump and lord still apply
            /// (613.1); `CHARS_COPY` names card 3. 708.10: on a face-down
            /// member the profile stays until it is turned face up.
            #[test]
            fn copy_effect_in_sublayer_1a() {
                use gx_view::ce::part::copy_val;
                let (mut g, mut d, _) = game();
                let bear = g.obj(battlefield(&g)[0]).unwrap().to_u32();
                let si = gx_state::store::ObjRef::from_u32(bear).slot as usize;
                let mut payload = [0u16; RECORD_WORDS];
                let v = copy_val::pack(3, 0, 0);
                let ev = ce_add(0, bear, bear, 105, copy_val::to_regs(v), 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                let ev = ce_add(1, bear, bear, 100, [1, 1, 0], 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                let armed = gx_alloc::check::arm();
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert_eq!(armed.disarm(), 0);
                let e = chars::get(&d.view(), si).unwrap();
                // The copy has card 3's static ability (CR 707.2): it sets every creature
                // to 1/1 (7b), and the +1/+1 pump (7c) makes it 2/2.
                assert_eq!((e.power, e.toughness, e.copy), (2, 2, v));
                let down = Event::new(gx_state::event::EventKind::TurnFaceDown, 0).with_a(bear);
                assert!(em::<NoJournal>(&mut g, &mut d, down, &[]));
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let e = chars::get(&d.view(), si).unwrap();
                assert_eq!((e.power, e.toughness), (4, 4), "a 2/2 profile, pumped");
                assert_ne!(copy_val::face(e.copy) & copy_val::PROFILE, 0);
            }

            /// CR 707.2, 702.16a (AUDIT-w5 W5-12): a
            /// copy in sublayer 1a copies the protection quality with the
            /// keyword; a copy of a creature with protection from white has it.
            #[test]
            fn copy_effect_copies_protection() {
                use gx_view::ce::part::copy_val;
                let (mut g, mut d, _) = game();
                let bear = g.obj(battlefield(&g)[0]).unwrap().to_u32();
                let si = gx_state::store::ObjRef::from_u32(bear).slot as usize;
                let mut payload = [0u16; RECORD_WORDS];
                let v = copy_val::pack(6, 0, 0);
                let ev = ce_add(0, bear, bear, 105, copy_val::to_regs(v), 0, &mut payload);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &payload));
                let armed = gx_alloc::check::arm();
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                assert_eq!(armed.disarm(), 0);
                let e = chars::get(&d.view(), si).unwrap();
                assert_eq!(chars::protection(&e), 1, "protection from white, copied");
            }

            /// A locked set scope (611.2c): the members fixed at resolution, and a new
            /// object in a member's slot is not one (400.7).
            #[test]
            fn locked_set_scope() {
                let (mut g, mut d, _) = game();
                let bf: Vec<u16> = battlefield(&g).to_vec();
                let mut payload = [0u16; RECORD_WORDS + 2 * S / 32];
                let mut r = CeRecord {
                    src: g.obj(bf[0]).unwrap().to_u32(),
                    scope: ce_scope::SET + 3,
                    routine: 100,
                    regs: [2, 2, 0],
                    ..CeRecord::ZERO
                };
                r.set_flags(ce_flag::LOCKED);
                assert!(record_to_words(&r, &mut payload));
                for s in [bf[0], bf[2]] {
                    let w = s as usize / 32;
                    let word = 1u32 << (s % 32);
                    payload[RECORD_WORDS + 2 * w] |= word as u16;
                    payload[RECORD_WORDS + 2 * w + 1] |= (word >> 16) as u16;
                }
                let armed = gx_alloc::check::arm();
                let before = [bf[0], bf[1], bf[2]].map(|s| {
                    chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                    chars::power(&d.view(), s as usize).unwrap()
                });
                assert!(em::<NoJournal>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeAdd, 0).with_c(5),
                    &payload
                ));
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let v = d.view();
                assert_eq!(chars::power(&v, bf[0] as usize), Some(before[0] + 2));
                assert_eq!(chars::power(&v, bf[1] as usize), Some(before[1]));
                assert_eq!(chars::power(&v, bf[2] as usize), Some(before[2] + 2));
                assert_eq!(g.locked_free[0] & (1 << 3), 0);
                // bf[0] leaves and a new creature takes its slot: not a member (400.7).
                let gone = g.obj(bf[0]).unwrap().to_u32();
                let ev =
                    Event::zone_move(0, gone, pack_dest(zone::exile(N), Pos::Top), Cause::Destroy);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                let back = g.obj(bf[0]).unwrap().to_u32();
                assert_ne!(back, gone);
                let ev = Event::zone_move(
                    0,
                    back,
                    pack_dest(zone::battlefield(N), Pos::Bottom),
                    Cause::Destroy,
                );
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
                let v = d.view();
                assert_eq!(
                    chars::power(&v, bf[0] as usize),
                    Some(before[0]),
                    "a new object"
                );
                assert_eq!(chars::power(&v, bf[2] as usize), Some(before[2] + 2));
                assert!(em::<NoJournal>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeEnd, 0).with_c(5),
                    &[]
                ));
                assert_ne!(g.locked_free[0] & (1 << 3), 0);
                assert_eq!(armed.disarm(), 0);
            }
        }
    };
}

suite!(n4);
suite!(n8);
