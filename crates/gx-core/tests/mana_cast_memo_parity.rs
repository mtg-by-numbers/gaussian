//! Bit-exact parity and soundness tests for `gx-view::mana_potential`
//! (`SeatSupply` in `derived.mana_potential`) and `gx-view::cast_cand`
//! (`ListingMemo` in `derived.cast_cand`), covering cells/flex/multi/coupled
//! supplies, sorcery timing, combat windows, upkeep abilities, combat phase
//! exit, `Sink::nth`, `fork` buffer reuse, rollback, and zero-alloc hits.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, LAND, SORCERY};
use gx_core::control::activate::potential;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, Sink, class, class_of};
use gx_prog::casting::{Casting, combat_window, flag as cf};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{Event, mana as unit, open_mark, rollback};
use gx_state::fork::n4 as fk4;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::Buffer;

const BASIC_G: u16 = 1;
const DUAL_UG: u16 = 2;
const MULTI_RR_GG: u16 = 3;
const FILTER_1_TO_UB: u16 = 4;
const CARD_MANA_SLOW: u16 = 5;
const CARD_FAST_1G: u16 = 6;
const CARD_SLOW_2G: u16 = 7;
const CARD_COMBAT_TRICK: u16 = 8;
const CARD_UPKEEP_BODY: u16 = 9;

const W_U: [u32; 1] = [unit::word(unit::key(0, 1, unit::GENERIC), 1)];
const W_B: [u32; 1] = [unit::word(unit::key(0, 2, unit::GENERIC), 1)];
const W_G: [u32; 1] = [unit::word(unit::key(0, 4, unit::GENERIC), 1)];
const W_RR: [u32; 1] = [unit::word(unit::key(0, 3, unit::GENERIC), 2)];
const W_GG: [u32; 1] = [unit::word(unit::key(0, 4, unit::GENERIC), 2)];
const W_UB: [u32; 2] = [W_U[0], W_B[0]];

const COMBAT_CAST: [Casting; 1] = [Casting {
    flags: cf::COMBAT_WINDOW,
    pips: [0, 0, 0, 0, 0, 0, 0, combat_window::DURING_COMBAT],
    ..Casting::NONE
}];

const UPKEEP_LEG: [Leg; 1] = [Leg {
    kind: leg::REQUIRES_CONTROL,
    n: leg::YOUR_TURN | leg::YOUR_UPKEEP,
    filter: Filter::ANY,
}];

struct Book {
    add1: [Op; 2],
    add2: [Op; 3],
    noop: [Op; 1],
}

impl Book {
    fn new() -> Self {
        let mut add1 = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add1).unwrap();
        let mut add2 = [Op::ZERO; 3];
        assemble(
            "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET",
            &mut add2,
        )
        .unwrap();
        let mut noop = [Op::ZERO; 1];
        assemble("RET", &mut noop).unwrap();
        Self { add1, add2, noop }
    }

    fn mana_ab(&self, consts: &'static [u32], timing: Timing, cost: [u8; 8]) -> Ability<'_> {
        Ability {
            any_player: false,
            cost,
            tap: true,
            mana: true,
            effect: Spell {
                ops: if consts.len() == 2 {
                    &self.add2
                } else {
                    &self.add1
                },
                consts,
                regs: 1,
                timing,
                routine: 100,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let (types, p, t) = match c {
            BASIC_G | DUAL_UG | MULTI_RR_GG | FILTER_1_TO_UB | CARD_MANA_SLOW => (LAND, 0, 0),
            CARD_FAST_1G | CARD_COMBAT_TRICK => (INSTANT, 0, 0),
            CARD_SLOW_2G => (SORCERY, 0, 0),
            CARD_UPKEEP_BODY => (CREATURE, 2, 2),
            _ => (LAND, 0, 0),
        };
        Face {
            types,
            power: p,
            toughness: t,
            sorcery_timed: types == SORCERY || types == CREATURE,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, f: u8) -> &[Casting] {
        if f == 0 && c == CARD_COMBAT_TRICK {
            &COMBAT_CAST
        } else {
            &[]
        }
    }
    fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
        if f != 0 {
            return None;
        }
        match c {
            CARD_FAST_1G => Some(Spell {
                cost: [0, 0, 0, 0, 1, 0, 0, 1],
                ops: &self.noop,
                timing: Timing::Instant,
                routine: c,
                ..Spell::EMPTY
            }),
            CARD_SLOW_2G => Some(Spell {
                cost: [0, 0, 0, 0, 1, 0, 0, 2],
                ops: &self.noop,
                timing: Timing::Sorcery,
                routine: c,
                ..Spell::EMPTY
            }),
            CARD_COMBAT_TRICK => Some(Spell {
                cost: [0, 0, 0, 0, 1, 0, 0, 0],
                ops: &self.noop,
                timing: Timing::Instant,
                routine: c,
                ..Spell::EMPTY
            }),
            CARD_UPKEEP_BODY => Some(Spell {
                cost: [0, 0, 0, 0, 1, 0, 0, 1],
                ops: &self.noop,
                timing: Timing::Sorcery,
                routine: c,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }
    fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> {
        if f != 0 {
            return None;
        }
        match (c, i) {
            (BASIC_G, 0) => Some(self.mana_ab(&W_G, Timing::Instant, [0; 8])),
            (DUAL_UG, 0) => Some(self.mana_ab(&W_U, Timing::Instant, [0; 8])),
            (DUAL_UG, 1) => Some(self.mana_ab(&W_G, Timing::Instant, [0; 8])),
            (MULTI_RR_GG, 0) => Some(self.mana_ab(&W_RR, Timing::Instant, [0; 8])),
            (MULTI_RR_GG, 1) => Some(self.mana_ab(&W_GG, Timing::Instant, [0; 8])),
            (FILTER_1_TO_UB, 0) => {
                Some(self.mana_ab(&W_UB, Timing::Instant, [0, 0, 0, 0, 0, 0, 0, 1]))
            }
            (CARD_MANA_SLOW, 0) => Some(self.mana_ab(&W_G, Timing::Sorcery, [0; 8])),
            (CARD_UPKEEP_BODY, 0) => Some(Ability {
                any_player: false,
                cost: [0, 0, 0, 0, 1, 0, 0, 0],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.noop,
                    timing: Timing::Instant,
                    routine: 201,
                    ..Spell::EMPTY
                },
                costs: &UPKEEP_LEG,
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            100 => self.ability(BASIC_G, 0, 0),
            201 => self.ability(CARD_UPKEEP_BODY, 0, 0),
            _ => None,
        }
    }
}

fn enumerate_fresh(g: &Store, book: &Book, d: Decision) -> Vec<u32> {
    let mut g2 = Box::new(*g);
    let mut d2 = Box::new(Derived::ZERO);
    let mut x2 = Box::new(Scratch::ZERO);
    let mut src = StoreRng;
    let mut log = ();
    let mut env = Env::new(&mut src, book, &mut *x2);
    let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g2, &mut d2, &mut log, &mut env);
    let f = cx.frame(d.frame).expect("frame");
    let mut buf = [0u32; 256];
    let n = {
        let mut sink = Sink::all(&mut buf);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        sink.count() as usize
    };
    buf[..n].to_vec()
}

fn potential_fresh(g: &Store, book: &Book, seat: u8) -> gx_core::mana::Supply {
    let mut g2 = Box::new(*g);
    let mut d2 = Box::new(Derived::ZERO);
    let mut x2 = Box::new(Scratch::ZERO);
    let mut src = StoreRng;
    let mut log = ();
    let mut env = Env::new(&mut src, book, &mut *x2);
    let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g2, &mut d2, &mut log, &mut env);
    potential(&mut cx, seat)
}

fn start_game(book: &Book, decks: &[&[u16]], seed: u64) -> (Box<Store>, Box<Derived>, Box<Scratch>) {
    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(Derived::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut src = StoreRng;
    let mut log = ();
    let mut env = Env::new(&mut src, book, &mut *x);
    let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let setup = Setup {
        decks,
        life: 20,
        format: 0,
    };
    game::start_with(&mut cx, &setup, Options { autopay: false }).expect("start");
    (g, d, x)
}

fn create_perm(
    g: &mut Store,
    d: &mut Derived,
    x: &mut Scratch,
    book: &Book,
    seat: u8,
    card: u16,
    slot_hint: u32,
) -> u16 {
    let mut src = StoreRng;
    let mut log = ();
    let mut env = Env::new(&mut src, book, x);
    let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(g, d, &mut log, &mut env);
    let b = cx.batch().unwrap();
    let ev = Event::zone_move(
        b,
        slot_hint,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | (u32::from(seat) << 24));
    let o = cx.emit_with(&ev, &[]).unwrap();
    let sl = &mut cx.g.slots[usize::from(o.slot)];
    sl.set_controller(seat);
    sl.status &= !status::SICK;
    gx_state::event::EmitDerived::regions(cx.d)
        .bump(gx_state::event::facet::CONTROLLER | gx_state::event::facet::CONTROL_SINCE);
    o.slot
}

#[test]
fn seat_supply_cache_roundtrips_cells_flex_multi_and_invalidates_on_fork_and_rollback() {
    let book = Book::new();
    let deck = [BASIC_G; 20];
    let (mut g, mut d, mut x) = start_game(&book, &[&deck[..]; 2], 7);
    // Advance to first Priority decision (after mulligans).
    let mut src = StoreRng;
    let mut log = ();
    let dec = loop {
        let mut env = Env::new(&mut src, &book, &mut *x);
        match step::<Undo, (), Store, StoreRng>(&mut g, &mut d, &mut log, &mut env).unwrap() {
            Outcome::Decision(dec) if dec.kind == DecisionKind::Priority => break dec,
            Outcome::Decision(dec) => {
                let mut env = Env::new(&mut src, &book, &mut *x);
                let _ = apply::<Undo, (), Store, StoreRng>(
                    &mut g, &mut d, &mut log, &mut env, dec.tag, 0,
                )
                .unwrap();
            }
            _ => panic!("ended early"),
        }
    };
    let seat = dec.seat;

    // 1. Cells + flex + multi round-trip through SeatSupply.
    let s1 = create_perm(&mut g, &mut d, &mut x, &book, seat, BASIC_G, 200);
    let _s2 = create_perm(&mut g, &mut d, &mut x, &book, seat, DUAL_UG, 201);
    let _s3 = create_perm(&mut g, &mut d, &mut x, &book, seat, MULTI_RR_GG, 202);
    let want = potential_fresh(&g, &book, seat);
    assert_eq!(want.flex.len, 1);
    assert_eq!(want.multi.len, 1);

    let got_miss = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(got_miss, want, "first walk matches fresh");
    let hdr = gx_view::mana_potential::header(&d.view(), usize::from(seat)).expect("header");
    assert_ne!(hdr.key, 0, "SeatSupply populated");
    assert_eq!((hdr.flex_len, hdr.multi_len), (1, 1));

    // Second call must hit cache with 0 allocations and exact equality.
    let armed = gx_alloc::check::arm();
    let got_hit = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(got_hit, want, "cached hit matches fresh");

    // 2. Rollback invalidates SeatSupply cleanly.
    let h = open_mark::<Undo, (), Store>(&mut g, &()).unwrap();
    {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let obj = cx.g.obj(s1).unwrap().to_u32();
        cx.emit_with(&Event::tap(b, obj), &[]).unwrap();
        let tapped_pot = potential(&mut cx, seat);
        assert_ne!(tapped_pot, want, "tapping basic reduces supply");
    }
    rollback::<Undo, (), Store>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
    let after_rb = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(after_rb, want, "rollback restores full supply");

    // 3. Fork into a dirty buffer holding a DIFFERENT supply with the SAME key
    //    must clear key words and never read stale bytes.
    let mut dg = Box::new(Store::EMPTY);
    let mut dd = Box::new(Derived::ZERO);
    // Pre-populate dd with a bogus supply stamped with the current key.
    let stamp = gx_view::mana_potential::stamp(&d.view());
    assert_ne!(stamp, 0);
    gx_view::mana_potential::write_cells(
        &mut dd.parts(),
        usize::from(seat),
        stamp,
        gx_view::mana_potential::FLAG_EXACT,
        &[0; 12],
    );
    fk4::fork(&g, &d, &mut dg, &mut dd);
    let forked_hdr =
        gx_view::mana_potential::header(&dd.view(), usize::from(seat)).expect("fork header");
    assert_eq!(forked_hdr.key, 0, "fork clears SeatSupply key words");
    let forked_pot = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut dg, &mut dd, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(forked_pot, want, "forked buffer computes fresh supply");

    // 4. A sorcery-timed mana ability pays for no cost, in any phase (CR 602.5d, 605.3a).
    let _s4 = create_perm(&mut g, &mut d, &mut x, &book, seat, CARD_MANA_SLOW, 203);
    g.turn_plan.cursor = gx_core::control::step::id::UPKEEP;
    let pot_upkeep = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(pot_upkeep, potential_fresh(&g, &book, seat));
    g.turn_plan.cursor = gx_core::control::step::id::MAIN1;
    let pot_main1 = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(pot_main1, potential_fresh(&g, &book, seat));
    assert_eq!(pot_upkeep, pot_main1, "sorcery mana pays for no cost");

    // 5. Coupled mana source bypasses SeatSupply and stays exact.
    let _s5 = create_perm(&mut g, &mut d, &mut x, &book, seat, FILTER_1_TO_UB, 204);
    let coupled_want = potential_fresh(&g, &book, seat);
    assert_eq!(coupled_want.coupled.len, 1);
    let coupled_got = {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        potential(&mut cx, seat)
    };
    assert_eq!(coupled_got, coupled_want);
}

#[test]
fn listing_memo_parity_across_steps_combat_windows_fork_and_rollback() {
    let book = Book::new();
    let deck0 = [
        BASIC_G,
        DUAL_UG,
        CARD_FAST_1G,
        CARD_SLOW_2G,
        CARD_COMBAT_TRICK,
        CARD_UPKEEP_BODY,
        BASIC_G,
        DUAL_UG,
        CARD_FAST_1G,
        CARD_SLOW_2G,
        CARD_COMBAT_TRICK,
        CARD_UPKEEP_BODY,
        BASIC_G,
        DUAL_UG,
        MULTI_RR_GG,
        CARD_FAST_1G,
        CARD_SLOW_2G,
        CARD_COMBAT_TRICK,
        CARD_UPKEEP_BODY,
        BASIC_G,
    ];
    let deck1 = [
        BASIC_G,
        DUAL_UG,
        CARD_FAST_1G,
        CARD_COMBAT_TRICK,
        CARD_UPKEEP_BODY,
        BASIC_G,
        DUAL_UG,
        CARD_FAST_1G,
        CARD_SLOW_2G,
        CARD_COMBAT_TRICK,
        BASIC_G,
        DUAL_UG,
        CARD_FAST_1G,
        CARD_SLOW_2G,
        CARD_COMBAT_TRICK,
        BASIC_G,
        DUAL_UG,
        CARD_FAST_1G,
        CARD_UPKEEP_BODY,
        BASIC_G,
    ];
    let (mut g, mut d, mut x) = start_game(&book, &[&deck0[..], &deck1[..]], 42);
    let mut src = StoreRng;
    let mut log = ();
    let mut priority_passes = 0u32;
    let mut memo_hits = 0u32;
    let mut fork_g = Box::new(Store::EMPTY);
    let mut fork_d = Box::new(Derived::ZERO);

    for turn_step in 0..160u32 {
        let out = {
            let mut env = Env::new(&mut src, &book, &mut *x);
            step::<Undo, (), Store, StoreRng>(&mut g, &mut d, &mut log, &mut env).unwrap()
        };
        let Outcome::Decision(dec) = out else {
            break;
        };
        if dec.kind == DecisionKind::Priority {
            priority_passes += 1;
            // Fresh uncached oracle listing from Derived::ZERO.
            let oracle = enumerate_fresh(&g, &book, dec);
            // Current listing using ListingMemo & SeatSupply.
            let mut cached_buf = [0u32; 256];
            let cached_len = {
                let mut env = Env::new(&mut src, &book, &mut *x);
                let mut cx =
                    Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
                let f = cx.frame(dec.frame).unwrap();
                let mut sink = Sink::all(&mut cached_buf);
                legal::enumerate(&mut cx, f, dec.kind, &mut sink);
                sink.count() as usize
            };
            assert_eq!(
                &cached_buf[..cached_len],
                oracle.as_slice(),
                "step {turn_step} seat {} cursor {}: cached listing differs from oracle",
                dec.seat,
                g.turn_plan.cursor
            );

            // Check that Sink::nth matches every index (and out-of-bounds) on the warm memo.
            let armed = gx_alloc::check::arm();
            for (idx, &want_code) in oracle.iter().enumerate() {
                let mut env = Env::new(&mut src, &book, &mut *x);
                let mut cx =
                    Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
                let f = cx.frame(dec.frame).unwrap();
                let got = legal::nth(&mut cx, f, dec.kind, idx as u32);
                assert_eq!(got, Some(want_code), "nth({idx}) mismatch");
            }
            {
                let mut env = Env::new(&mut src, &book, &mut *x);
                let mut cx =
                    Ctx::<Undo, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
                let f = cx.frame(dec.frame).unwrap();
                assert_eq!(legal::nth(&mut cx, f, dec.kind, oracle.len() as u32), None);
            }
            assert_eq!(armed.disarm(), 0, "memo hit allocated");

            // Check if memo key is populated for this seat.
            if let Some(e) = gx_view::cast_cand::entry(&d.view(), usize::from(dec.seat))
                && u32::from_le_bytes(e[0..4].try_into().unwrap()) != 0
            {
                memo_hits += 1;
            }

            // Periodically fork into reused dirty buffer and verify zero stale hits.
            if turn_step % 11 == 0 {
                fk4::fork(&g, &d, &mut fork_g, &mut fork_d);
                let mut fbuf = [0u32; 256];
                let flen = {
                    let mut env = Env::new(&mut src, &book, &mut *x);
                    let mut cx = Ctx::<Undo, (), Store, StoreRng>::new(
                        &mut fork_g,
                        &mut fork_d,
                        &mut log,
                        &mut env,
                    );
                    let f = cx.frame(dec.frame).unwrap();
                    let mut sink = Sink::all(&mut fbuf);
                    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
                    sink.count() as usize
                };
                assert_eq!(
                    &fbuf[..flen],
                    oracle.as_slice(),
                    "step {turn_step}: forked listing differs from oracle"
                );
            }

            // Pick a mix of plays: land play, creature/instant cast, or pass.
            let pick = oracle
                .iter()
                .position(|&c| class_of(c) == class::SPECIAL)
                .or_else(|| {
                    (turn_step % 5 == 0)
                        .then(|| oracle.iter().position(|&c| class_of(c) == class::CAST))
                        .flatten()
                })
                .unwrap_or(0) as u16;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let _ = apply::<Undo, (), Store, StoreRng>(
                &mut g, &mut d, &mut log, &mut env, dec.tag, pick,
            )
            .unwrap();
        } else {
            // Keep opening hand, declare attackers when available, pick option 0 otherwise.
            let pick = if dec.kind == DecisionKind::DeclareAttackers && dec.count > 1 {
                1
            } else {
                0
            };
            let mut env = Env::new(&mut src, &book, &mut *x);
            let _ = apply::<Undo, (), Store, StoreRng>(
                &mut g, &mut d, &mut log, &mut env, dec.tag, pick,
            )
            .unwrap();
        }
    }
    assert!(
        priority_passes >= 40,
        "expected >= 40 priority passes, got {priority_passes}"
    );
    assert!(
        memo_hits >= 20,
        "expected >= 20 populated listing memos, got {memo_hits}"
    );
}
