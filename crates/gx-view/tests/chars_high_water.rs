//! #356: `chars` member loops (`seed_walk`, `keyword_counters`, `counter_pt`)
//! stop at `derived`'s slot high-water mark (`high().div_ceil(32)`), not `S/32`
//! (06 "Incremental behaviour").
//!
//! Covers:
//! - (a) incremental refresh output equals a full rebuild for high-water marks
//!   1, 31, 32, 33, 40, 64 and `S`, with a dirty slot at the mark boundary
//!   (`mark - 1`), a control effect, a +1/+1 counter pump and a keyword counter.
//! - (b) at mark 40 (`high().div_ceil(32) == 2`), one incremental refresh visits
//!   at most `high().div_ceil(32)` slot-set words per pass (not `S/32 = 20`).
//! - (c) locked sets (`set > 0`) and multi-part fixed sets (`k > 1`) keep their
//!   `S/32` stride when `high().div_ceil(32) < S/32`.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, counter, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::{self, Buffer, ViewId};
use gx_view::sba_cand::counter::PLUS_ONE;
#[cfg(debug_assertions)]
use std::sync::RwLock;

#[cfg(debug_assertions)]
static PROBE_LOCK: RwLock<()> = RwLock::new(());

/// Card 1: 2/2 creature; Card 14: static control Aura (layer 2);
/// Card 15: multi-part static (+1/+0 and flying to your creatures, 2 parts).
/// Card 16: your creatures lose flying.
/// Routine 101: layer-2 control CeRecord; Routine 102: 2-part CeRecord
/// (+1/+1 and vigilance) for locked-set stride testing.
struct Prog;

const CTL_AURA: [Static; 1] = [Static {
    routine: 14,
    parts: 1,
    zones: 0,
}];

const MULTI_STATIC: [Static; 1] = [Static {
    routine: 15,
    parts: 2,
    zones: 0,
}];

const GROUND_STATIC: [Static; 1] = [Static {
    routine: 16,
    parts: 1,
    zones: 0,
}];

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            14 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            15 | 16 => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            14 => &CTL_AURA,
            15 => &MULTI_STATIC,
            16 => &GROUND_STATIC,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let base = |l: u8, op: Op, filter: Filter| Part {
            ext: 0,
            layer: l,
            op,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter,
        };
        Some(match (routine, i) {
            (14, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..base(layer::L2, Op::Control, Filter::ATTACHED)
            },
            (15, 0) => Part {
                arg: kw::FLYING,
                ..base(
                    layer::L6,
                    Op::AddKeywords,
                    Filter {
                        types_any: CREATURE,
                        ctl: Rel::You,
                        ..Filter::default()
                    },
                )
            },
            (15, 1) => Part {
                p: 1,
                t: 0,
                ..base(
                    layer::L7C,
                    Op::ModPt,
                    Filter {
                        types_any: CREATURE,
                        ctl: Rel::You,
                        ..Filter::default()
                    },
                )
            },
            (16, 0) => Part {
                arg: kw::FLYING,
                ..base(
                    layer::L6,
                    Op::RemoveKeywords,
                    Filter {
                        types_any: CREATURE,
                        ctl: Rel::You,
                        ..Filter::default()
                    },
                )
            },
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..base(layer::L2, Op::Control, Filter::SELF)
            },
            (102, 0) => Part {
                arg: kw::VIGILANCE,
                ..base(layer::L6, Op::AddKeywords, Filter::SELF)
            },
            (102, 1) => Part {
                p: 1,
                t: 1,
                ..base(layer::L7C, Op::ModPt, Filter::SELF)
            },
            _ => return None,
        })
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> u32 {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
        .expect("emit")
        .to_u32()
}

fn create(g: &mut St, d: &mut Dv, slot: usize, card: u32, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot as u32,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(card | u32::from(seat) << 24);
    em(g, d, ev, &[])
}

fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) {
    let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
    em(g, d, ev, &[]);
}

fn add_ce_record(g: &mut St, d: &mut Dv, idx: u32, rec: &CeRecord) {
    let mut p = [0u16; 192];
    assert!(record_to_words(rec, &mut p));
    em(
        g,
        d,
        Event::new(K::CeAdd, 0).with_c(idx),
        &p[..RECORD_WORDS],
    );
}

fn add_locked_ce_record(g: &mut St, d: &mut Dv, idx: u32, rec: &CeRecord, slots: &[usize]) {
    let mut p = [0u16; RECORD_WORDS + 2 * S / 32];
    assert!(record_to_words(rec, &mut p));
    for &si in slots {
        let w = si / 32;
        let word = 1u32 << (si % 32);
        p[RECORD_WORDS + 2 * w] |= word as u16;
        p[RECORD_WORDS + 2 * w + 1] |= (word >> 16) as u16;
    }
    em(g, d, Event::new(K::CeAdd, 0).with_c(idx), &p);
}

fn add_counter(g: &mut St, d: &mut Dv, obj: u32, kind: u8, n: u32) {
    let ev = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj)
        .with_c(u32::from(kind) | (n << 8));
    em(g, d, ev, &[]);
}

fn entry_norm(d: &Dv, si: usize) -> gx_state::store::d06_layers::ChEntry {
    let mut e = chars::get(&d.view(), si).expect("chars entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

fn assert_eq_rebuild(g: &St, d: &Dv, w: &mut Scratch, label: &str) {
    let mut full = Box::new(Dv::ZERO);
    derive::pull(g, &mut *full, &Prog, w, ViewId::Chars).expect("full pull");
    for si in 0..S {
        assert_eq!(
            entry_norm(d, si),
            entry_norm(&full, si),
            "{label}: slot {si} differs from full rebuild"
        );
    }
}

/// (a) Output equals a full rebuild for high-water marks 1, 31, 32, 33, 40, 64
/// and S, with a dirty creature at `mark - 1`, a control effect, a +1/+1
/// counter pump and a keyword counter. Bounding by `high() - 1` would drop
/// `mark - 1` at 1, 33 and other word boundaries and fail here.
#[test]
fn high_water_matches_full_rebuild_at_boundary_marks() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _g = PROBE_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut w = Box::new(Scratch::ZERO);
    for mark in [1usize, 31, 32, 33, 40, 64, S] {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let last = mark - 1;
        let target = create(&mut g, &mut d, last, 1, 0);
        if mark >= 2 {
            // Static control Aura at slot 0 attached to `target` (slot `mark - 1`)
            // plus a CeRecord giving seat 2 control of slot 0 (exercises layer-2
            // sources and dependency order).
            let aura = create(&mut g, &mut d, 0, 14, 1);
            attach_to(&mut g, &mut d, aura, target);
            let mut rec = CeRecord {
                src: aura,
                scope: aura,
                routine: 101,
                ..CeRecord::ZERO
            };
            rec.set_controller(2);
            add_ce_record(&mut g, &mut d, 0, &rec);
        } else {
            // Mark 1: single slot 0 with a CeRecord giving seat 2 control.
            let mut rec = CeRecord {
                src: target,
                scope: target,
                routine: 101,
                ..CeRecord::ZERO
            };
            rec.set_controller(2);
            add_ce_record(&mut g, &mut d, 0, &rec);
        }
        assert_eq!(d.parts().dr.high(), mark, "mark {mark} setup");

        let armed = gx_alloc::check::arm();
        derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("initial pull");

        // Dirty `last` (slot `mark - 1`) with a +1/+1 counter and a keyword counter.
        add_counter(&mut g, &mut d, target, PLUS_ONE, 1);
        add_counter(&mut g, &mut d, target, counter::KEYWORD_FROM, 1);
        assert_eq!(d.parts().dr.high(), mark, "mark {mark} unchanged");

        derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("incremental pull");
        assert_eq!(armed.disarm(), 0);

        let e = entry_norm(&d, last);
        assert_eq!(e.controller(), 2, "mark {mark}: control effect applied");
        assert_eq!(
            (e.power, e.toughness),
            (3, 3),
            "mark {mark}: +1/+1 counter applied at slot {last}"
        );
        assert!(
            chars::has(&e, 1u64),
            "mark {mark}: keyword counter bit 0 applied at slot {last}"
        );
        assert_eq_rebuild(&g, &d, &mut w, &format!("mark {mark}"));
    }
}

/// (b) Four-seat world with slot mark at 40, one dirty slot, a control effect
/// and a counter pump: words visited per pass (`seed_walk`, `keyword_counters`,
/// `counter_pt`) is `<= high().div_ceil(32)` (2, not `S/32 = 20`).
#[test]
fn words_visited_bounded_by_high_water_mark_40() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _g = PROBE_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let target = create(&mut g, &mut d, 39, 1, 0);
    let aura = create(&mut g, &mut d, 0, 14, 1);
    attach_to(&mut g, &mut d, aura, target);
    assert_eq!(d.parts().dr.high(), 40);

    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("initial pull");

    // One dirty slot (counter pump on `target`), mark stays 40.
    add_counter(&mut g, &mut d, target, PLUS_ONE, 2);
    assert_eq!(d.parts().dr.high(), 40);

    let armed = gx_alloc::check::arm();
    #[cfg(debug_assertions)]
    let before = chars::words_visited();
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("incremental pull");
    #[cfg(debug_assertions)]
    let visited = chars::words_visited() - before;
    assert_eq!(armed.disarm(), 0);

    let e = entry_norm(&d, 39);
    assert_eq!(e.controller(), 1, "control Aura gives slot 39 to seat 1");
    assert_eq!((e.power, e.toughness), (4, 4), "two +1/+1 counters");
    assert_eq_rebuild(&g, &d, &mut w, "mark 40");

    #[cfg(debug_assertions)]
    {
        // Three member passes ran: `seed_walk`, `keyword_counters`, `counter_pt`.
        const PASSES: usize = 3;
        let max_per_pass = 40usize.div_ceil(32);
        assert!(visited > 0, "expected the walk to visit at least one word");
        assert_eq!(
            visited % PASSES,
            0,
            "expected {PASSES} equal-sized passes, got {visited} total words"
        );
        let per_pass = visited / PASSES;
        assert!(
            per_pass <= max_per_pass,
            "visited {per_pass} words per pass ({visited} total across {PASSES} passes), \
             exceeds high().div_ceil(32) = {max_per_pass}"
        );
    }
}

/// CR 122.1b: with no keyword counter on a walked object, the later layer-6
/// entries' windows are not scanned: a walk costs the same three passes under
/// one such entry and under six.
#[cfg(debug_assertions)]
#[test]
fn a_walk_without_keyword_counters_scans_for_them_once() {
    gx_alloc::alone!();
    let _g = PROBE_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let words = |statics: usize| {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let mut w = Box::new(Scratch::ZERO);
        let target = create(&mut g, &mut d, 0, 1, 0);
        for s in 1..=statics {
            create(&mut g, &mut d, s, 15, 0);
        }
        derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("initial pull");
        add_counter(&mut g, &mut d, target, PLUS_ONE, 1);
        let before = chars::words_visited();
        derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("pull");
        let n = chars::words_visited() - before;
        assert!(chars::has(&entry_norm(&d, 0), kw::FLYING));
        assert_eq_rebuild(&g, &d, &mut w, "no keyword counter");
        n
    };
    assert_eq!((words(1), words(6)), (3, 3));
}

/// CR 122.1b, 613.1f, 613.7c: a keyword counter applies at its own timestamp
/// among the layer-6 effects, also when the windows before it hold none.
#[test]
fn a_keyword_counter_applies_between_two_removals() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _g = PROBE_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let flying = counter::KEYWORD_FROM + kw::FLYING.trailing_zeros() as u8;
    let one = create(&mut g, &mut d, 0, 1, 0);
    create(&mut g, &mut d, 1, 1, 0);
    create(&mut g, &mut d, 2, 15, 0);
    create(&mut g, &mut d, 3, 16, 0);
    let mut flies = |g: &St, d: &mut Dv, label: &str| {
        derive::pull(g, d, &Prog, &mut *w, ViewId::Chars).expect("pull");
        assert_eq_rebuild(g, d, &mut w, label);
        [0, 1].map(|s| chars::has(&entry_norm(d, s), kw::FLYING))
    };
    assert_eq!(flies(&g, &mut d, "grant, removal"), [false, false]);
    add_counter(&mut g, &mut d, one, flying, 1);
    assert_eq!(flies(&g, &mut d, "then a counter"), [true, false]);
    create(&mut g, &mut d, 4, 16, 0);
    assert_eq!(flies(&g, &mut d, "then a removal"), [false, false]);
    create(&mut g, &mut d, 5, 15, 0);
    assert_eq!(flies(&g, &mut d, "then a grant"), [true, true]);
}

/// (c) Locked sets (`set > 0`) and multi-part fixed sets (`k > 1`) keep their
/// `S/32` stride when `high().div_ceil(32) < S/32`.
#[test]
fn locked_and_fixed_sets_keep_full_stride_below_high_water() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _g = PROBE_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let c0 = create(&mut g, &mut d, 5, 1, 0);
    let c1 = create(&mut g, &mut d, 39, 1, 0);
    let _ench1 = create(&mut g, &mut d, 1, 15, 0);
    let _ench2 = create(&mut g, &mut d, 2, 15, 0);
    assert_eq!(d.parts().dr.high(), 40);

    // Locked set 0 (slot 5) and locked set 1 (slot 39) at full S/32 stride.
    let mut r0 = CeRecord {
        src: c0,
        scope: ce_scope::SET,
        routine: 102,
        ..CeRecord::ZERO
    };
    r0.set_flags(ce_flag::LOCKED);
    r0.set_controller(0);
    add_locked_ce_record(&mut g, &mut d, 0, &r0, &[5]);

    let mut r1 = CeRecord {
        src: c1,
        scope: ce_scope::SET + 1,
        routine: 102,
        ..CeRecord::ZERO
    };
    r1.set_flags(ce_flag::LOCKED);
    r1.set_controller(0);
    add_locked_ce_record(&mut g, &mut d, 1, &r1, &[39]);

    let armed = gx_alloc::check::arm();
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("initial pull");
    add_counter(&mut g, &mut d, c1, PLUS_ONE, 1);
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("incremental pull");
    assert_eq!(armed.disarm(), 0);

    let e5 = entry_norm(&d, 5);
    let e39 = entry_norm(&d, 39);
    // Both creatures get two multi-part statics (+2/+0, flying) + one locked
    // multi-part record (+1/+1, vigilance); slot 39 also has one +1/+1 counter.
    assert_eq!((e5.power, e5.toughness), (5, 3));
    assert!(chars::has(&e5, kw::FLYING | kw::VIGILANCE));
    assert_eq!((e39.power, e39.toughness), (6, 4));
    assert!(chars::has(&e39, kw::FLYING | kw::VIGILANCE));
    assert_eq_rebuild(&g, &d, &mut w, "locked + fixed sets");
}
