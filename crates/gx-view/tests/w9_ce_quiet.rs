//! The continuous-effect view's quiet gate and `chars`' seed of R on the
//! boards real Commander decks bring: a control Aura (CR 613.1b, 303.4e), a
//! control effect from a resolution that ends (611.2b), Equipment moving
//! between hosts (301.5c), an Aura entering, an anthem entering and leaving
//! (613.4c), and a store slot whose `ctl_base` has a reserved high bit set
//! (D8). After every step the incrementally pulled `ce` and `chars` equal a
//! rebuild from a zeroed `derived` (06 "Incremental behaviour"), at four and
//! eight seats, and the header's control bit says exactly "some layer-2
//! control entry, or some slot away from its base" (`ce::controls`).
//!
//! A counting program wraps the cards: it counts the slots `ce` asks for
//! statics (a rebuild visits every slot below the mark, the quiet gate one
//! per dirty slot) and the layer parts decoded, and `chars`' pull reports
//! the slots its walk visited. The totals per board are the evidence of
//! issues #349, #350, #352, #353 and #362; run with `--nocapture` to read
//! them. The control follow of `gx-core` (the store controller follows layer
//! 2, 613.1b) is played here by the test: after some pulls, every
//! battlefield object whose `chars` controller differs from the store's gets
//! a `ControlChange`, as `control::follow::sync` emits.

gx_alloc::install!();

use core::cell::Cell;
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::derive::{self, Buffer, Pull, ViewId};

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};

/// Cards: 1 a 2/2 creature; 6 a 2/2 creature with an anthem (creatures you
/// control get +1/+1, 613.4c); 8 Equipment (+1/+0 to the equipped
/// creature); 9 a control Aura (its controller controls the enchanted
/// creature, 613.1b); 10 a pump Aura (+2/+2 to the enchanted creature).
/// Routine 101 is a resolution's control change of its one object; 100 a
/// resolution pump (611.2).
struct Prog;

const ANTHEM: [Static; 1] = [Static {
    routine: 6,
    parts: 1,
    zones: 0,
}];
const EQUIP: [Static; 1] = [Static {
    routine: 8,
    parts: 1,
    zones: 0,
}];
const CTL_AURA: [Static; 1] = [Static {
    routine: 9,
    parts: 1,
    zones: 0,
}];
const PUMP_AURA: [Static; 1] = [Static {
    routine: 10,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, t: i16, filter: Filter) -> Part {
    Part {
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

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let aura = Face {
            types: ENCHANTMENT,
            attach: attach::AURA,
            enchant: CREATURE,
            name: u32::from(card),
            ..Face::default()
        };
        match card {
            8 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: 8,
                ..Face::default()
            },
            9 | 10 => aura,
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            6 => &ANTHEM,
            8 => &EQUIP,
            9 => &CTL_AURA,
            10 => &PUMP_AURA,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (6, 0) => part(
                layer::L7C,
                Op::ModPt,
                1,
                1,
                Filter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::You,
                    other: false,
                    attached: false,
                },
            ),
            (8, 0) => part(layer::L7C, Op::ModPt, 1, 0, Filter::ATTACHED),
            (9, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::ATTACHED)
            },
            (10, 0) => part(layer::L7C, Op::ModPt, 2, 2, Filter::ATTACHED),
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::SELF)
            },
            (100, 0) => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
}

/// [`Prog`] with counters: slots `ce` asked for statics, parts decoded.
struct Counting {
    statics: Cell<u64>,
    parts: Cell<u64>,
}

impl Program for Counting {
    fn face(&self, card: u16, face: u8) -> Face {
        Prog.face(card, face)
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.statics.set(self.statics.get() + 1);
        Prog.statics(card, face)
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        self.parts.set(self.parts.get() + 1);
        Prog.part(routine, i)
    }
}

/// What a board brings besides 2/2 creatures that are tapped, untapped,
/// countered, damaged and moved to the graveyard and back.
mod board {
    /// A control Aura on an opponent's creature, moved to other hosts.
    pub const CTL_AURA: u8 = 1;
    /// A resolution's control change of one object, ended later.
    pub const CTL_RECORD: u8 = 2;
    /// An Equipment moved between hosts.
    pub const EQUIP: u8 = 4;
    /// A pump Aura entering attached, and leaving.
    pub const AURA_ENTER: u8 = 8;
    /// An anthem entering and leaving.
    pub const ANTHEM: u8 = 16;
    /// Store slots whose `ctl_base` has a reserved high bit set (D8).
    pub const HIGH_BIT: u8 = 32;
}

/// The boards, by name: each special alone, two control effects, and all.
const BOARDS: [(&str, u8); 9] = [
    ("plain", 0),
    ("ctl_aura", board::CTL_AURA),
    ("ctl_record", board::CTL_RECORD),
    ("two_control", board::CTL_AURA | board::CTL_RECORD),
    ("equip_move", board::EQUIP),
    ("aura_enter", board::AURA_ENTER),
    ("anthem", board::ANTHEM),
    ("high_bit", board::HIGH_BIT),
    ("all", 63),
];

/// Per-board totals over the incremental pulls.
#[derive(Clone, Copy, Default, Debug)]
struct Visits {
    /// Pulls of `chars` that refreshed.
    refreshes: u64,
    /// Slots `chars` visited (|R| plus status patches).
    chars: u64,
    /// Slots `ce` asked for statics.
    ce_slots: u64,
    /// Layer parts decoded.
    parts: u64,
}

macro_rules! walk {
    ($m:ident, $name:ident, $seeds:expr, $steps:expr) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

            fn em(g: &mut St, d: &mut Dv, ev: &Event, p: &[u16]) -> bool {
                emit::<NoJournal, (), St>(g, d, &mut (), ev, p).is_ok()
            }

            fn create(g: &mut St, d: &mut Dv, card: u32, seat: u8) -> Option<u16> {
                let slot = g.alloc_slot()?;
                let ev = Event::zone_move(
                    0,
                    u32::from(slot),
                    pack_dest(zone::battlefield(N), Pos::Bottom),
                    Cause::Create,
                )
                .with_b(card | u32::from(seat) << 24);
                em(g, d, &ev, &[]).then_some(slot)
            }

            fn obj(g: &St, slot: u16) -> u32 {
                g.obj(slot).map_or(u32::MAX, |o| o.to_u32())
            }

            /// A random battlefield creature (card 1 or 6).
            fn creature(g: &St, rng: &mut Xoshiro256) -> Option<u16> {
                let bf = g.zone_slots(zone::battlefield(N));
                for _ in 0..8 {
                    let s = *bf.get(rng.below(bf.len().max(1) as u32) as usize)?;
                    if matches!(g.slots[s as usize].card, 1 | 6) {
                        return Some(s);
                    }
                }
                None
            }

            fn slot_of_card(g: &St, card: u16) -> Option<u16> {
                g.zone_slots(zone::battlefield(N))
                    .iter()
                    .copied()
                    .find(|&s| g.slots[s as usize].card == card)
            }

            /// The board's opening: ten creatures a seat and its specials.
            fn open(g: &mut St, d: &mut Dv, rng: &mut Xoshiro256, b: u8) {
                for seat in 0..N as u8 {
                    for _ in 0..10 {
                        create(g, d, 1, seat);
                    }
                }
                if b & board::ANTHEM != 0 {
                    create(g, d, 6, 1);
                }
                if b & board::CTL_AURA != 0
                    && let Some(a) = create(g, d, 9, 0)
                    && let Some(h) = creature(g, rng)
                {
                    let ev = Event::new(EventKind::Attach, 0)
                        .with_a(obj(g, a))
                        .with_b(obj(g, h));
                    em(g, d, &ev, &[]);
                }
                if b & board::EQUIP != 0 {
                    create(g, d, 8, 2 % N as u8);
                }
                if b & board::HIGH_BIT != 0 {
                    // A reserved bit (D8) no fold writes yet: what a later
                    // use of the nibble leaves in the byte.
                    for s in g.zone_slots(zone::battlefield(N)).to_vec() {
                        if s % 3 == 0 {
                            g.slots[s as usize].ctl_base |= 0x10 << (s % 4);
                        }
                    }
                }
            }

            /// One event of the board's specials, or `None` to play noise.
            fn special(
                g: &mut St,
                d: &mut Dv,
                rng: &mut Xoshiro256,
                b: u8,
                recs: &mut u32,
            ) -> Option<bool> {
                let which = rng.below(6) as u8;
                if b & (1 << which) == 0 || rng.below(3) != 0 {
                    return None;
                }
                let seat = rng.below(N as u32) as u8;
                Some(match 1u8 << which {
                    board::CTL_AURA | board::EQUIP => {
                        let card = if which == 0 { 9 } else { 8 };
                        let (Some(a), Some(h)) = (slot_of_card(g, card), creature(g, rng)) else {
                            return Some(false);
                        };
                        let ev = Event::new(EventKind::Attach, 0)
                            .with_a(obj(g, a))
                            .with_b(obj(g, h));
                        em(g, d, &ev, &[])
                    }
                    board::CTL_RECORD => {
                        let k = rng.below(2);
                        if *recs & (1 << k) != 0 {
                            *recs &= !(1 << k);
                            return Some(em(g, d, &Event::new(EventKind::CeEnd, 0).with_c(k), &[]));
                        }
                        let Some(o) = creature(g, rng).or_else(|| slot_of_card(g, 9)) else {
                            return Some(false);
                        };
                        let mut r = CeRecord {
                            src: obj(g, o),
                            scope: obj(g, o),
                            routine: 101,
                            ..CeRecord::ZERO
                        };
                        r.set_controller(seat);
                        let mut p = [0u16; RECORD_WORDS];
                        assert!(record_to_words(&r, &mut p));
                        let ok = em(g, d, &Event::new(EventKind::CeAdd, 0).with_c(k), &p);
                        if ok {
                            *recs |= 1 << k;
                        }
                        ok
                    }
                    board::AURA_ENTER => match slot_of_card(g, 10) {
                        Some(a) => {
                            let to = pack_dest(zone::graveyard(seat as usize), Pos::Top);
                            em(g, d, &Event::zone_move(0, obj(g, a), to, Cause::Effect), &[])
                        }
                        None => {
                            let Some(a) = create(g, d, 10, seat) else {
                                return Some(false);
                            };
                            let Some(h) = creature(g, rng) else {
                                return Some(true);
                            };
                            let ev = Event::new(EventKind::Attach, 0)
                                .with_a(obj(g, a))
                                .with_b(obj(g, h));
                            em(g, d, &ev, &[])
                        }
                    },
                    board::ANTHEM => match slot_of_card(g, 6) {
                        Some(a) if rng.below(2) == 0 => {
                            let to = pack_dest(zone::graveyard(seat as usize), Pos::Top);
                            em(g, d, &Event::zone_move(0, obj(g, a), to, Cause::Effect), &[])
                        }
                        _ => create(g, d, 6, seat).is_some(),
                    },
                    _ => {
                        // A direct control change (no effect holds it): the
                        // store moves, `ctl_base` keeps the base (613.1b).
                        let Some(o) = creature(g, rng) else {
                            return Some(false);
                        };
                        let ev = Event::new(EventKind::ControlChange, 0)
                            .with_a(obj(g, o))
                            .with_seat(seat);
                        em(g, d, &ev, &[])
                    }
                })
            }

            /// Taps, counters, damage, a creature to the graveyard and back.
            fn noise(g: &mut St, d: &mut Dv, rng: &mut Xoshiro256) -> bool {
                let Some(o) = creature(g, rng) else {
                    return false;
                };
                let o = obj(g, o);
                let seat = rng.below(N as u32) as u8;
                let ev = match rng.below(10) {
                    0..=2 => Event::tap(0, o),
                    3..=4 => Event::untap(0, o),
                    5 => Event::new(EventKind::AddCounters, 0)
                        .with_seat(SEAT_NONE)
                        .with_a(o)
                        .with_c(1 | 1 << 8),
                    6 => Event::new(EventKind::MarkDamage, 0).with_a(o).with_c(1),
                    7 => Event::new(EventKind::ClearDamage, 0).with_a(o),
                    8 => {
                        let to = pack_dest(zone::graveyard(seat as usize), Pos::Top);
                        Event::zone_move(0, o, to, Cause::Effect)
                    }
                    _ => {
                        let gy = g.zone_slots(zone::graveyard(seat as usize));
                        let Some(&s) = gy.get(rng.below(gy.len().max(1) as u32) as usize) else {
                            return false;
                        };
                        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                        Event::zone_move(0, obj(g, s), to, Cause::Effect)
                    }
                };
                em(g, d, &ev, &[])
            }

            /// Pulls `ce`, then `chars`, adding what they visited.
            fn pull(g: &St, d: &mut Dv, p: &Counting, w: &mut Scratch, v: &mut Visits) {
                let (s0, p0) = (p.statics.get(), p.parts.get());
                derive::pull(g, d, p, w, ViewId::Ce).expect("ce");
                if let Pull::Refreshed { entries, .. } =
                    derive::pull(g, d, p, w, ViewId::Chars).expect("chars")
                {
                    v.refreshes += 1;
                    v.chars += u64::from(entries);
                }
                v.ce_slots += p.statics.get() - s0;
                v.parts += p.parts.get() - p0;
            }

            /// `gx-core`'s control follow: the store controller of every
            /// battlefield object follows its `chars` controller (613.1b).
            fn follow(g: &mut St, d: &mut Dv) {
                if !gx_view::ce::controls(&d.view()) {
                    return;
                }
                for s in 0..S {
                    let x = &g.slots[s];
                    if x.zone != zone::battlefield(N) {
                        continue;
                    }
                    let ctl = gx_view::chars::get(&d.view(), s).map(|e| e.controller());
                    if let Some(c) = ctl.filter(|&c| c != x.controller()) {
                        let ev = Event::new(EventKind::ControlChange, 0)
                            .with_a(obj(g, s as u16))
                            .with_seat(c);
                        em(g, d, &ev, &[]);
                    }
                }
            }

            /// Every `chars` entry (its `gen` and `changed` aside: they count
            /// this buffer's history) and every `ce` byte.
            fn same(a: &Dv, b: &Dv) -> bool {
                let (va, vb) = (a.view(), b.view());
                (0..S).all(|s| {
                    let z = gx_state::store::d06_layers::ChEntry::ZERO;
                    let mut x = gx_view::chars::get(&va, s).unwrap_or(z);
                    let mut y = gx_view::chars::get(&vb, s).unwrap_or(z);
                    (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
                    x == y
                }) && a.ce_entries == b.ce_entries
                    && a.ce_orders == b.ce_orders
            }

            /// The control bit's meaning (06 "Control follow"): some layer-2
            /// control entry, or some slot's base nibble set.
            fn controls_now(g: &St, d: &Dv) -> bool {
                let v = d.view();
                let entry = gx_view::ce::entries(&v).any(|e| {
                    e.layer == layer::L2
                        && Prog.part(e.routine, e.part).map(|p| p.op) == Some(Op::Control)
                });
                let hi = usize::from(g.header.slot_high);
                entry || g.slots[..hi].iter().any(|s| s.ctl_base & 0xF != 0)
            }

            fn run(b: u8, seeds: core::ops::RangeInclusive<u64>, steps: u32) -> Visits {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut w = Box::new(Scratch::ZERO);
                let p = Counting {
                    statics: Cell::new(0),
                    parts: Cell::new(0),
                };
                let mut v = Visits::default();
                for seed in seeds {
                    *g = St::EMPTY;
                    *d = Dv::ZERO;
                    let mut rng = Xoshiro256::from_seed(seed);
                    open(&mut g, &mut d, &mut rng, b);
                    let mut recs = 0u32;
                    let armed = gx_alloc::check::arm();
                    for step in 0..steps {
                        if special(&mut g, &mut d, &mut rng, b, &mut recs).is_none() {
                            noise(&mut g, &mut d, &mut rng);
                        }
                        pull(&g, &mut d, &p, &mut w, &mut v);
                        // The follow runs at some pulls, not all: between
                        // them the store controller lags layer 2.
                        if rng.below(2) == 0 {
                            follow(&mut g, &mut d);
                            pull(&g, &mut d, &p, &mut w, &mut v);
                        }
                        *full = Dv::ZERO;
                        derive::pull(&*g, &mut *full, &Prog, &mut *w, ViewId::Chars)
                            .expect("full");
                        assert!(same(&d, &full), "board {b} seed {seed} step {step}");
                        let want = controls_now(&g, &full);
                        assert_eq!(
                            gx_view::ce::controls(&full.view()),
                            want,
                            "board {b} seed {seed} step {step}: rebuilt control bit"
                        );
                        assert_eq!(
                            gx_view::ce::controls(&d.view()),
                            want,
                            "board {b} seed {seed} step {step}: control bit"
                        );
                    }
                    assert_eq!(armed.disarm(), 0);
                }
                v
            }

            /// Incremental `ce` and `chars` equal a rebuild after every step
            /// on every board; the visit totals print per board.
            #[test]
            fn $name() {
                for (name, b) in BOARDS {
                    let v = run(b, $seeds, $steps);
                    assert!(v.refreshes > 0, "{name}");
                    eprintln!(
                        "w9_ce_quiet n={} board={name} refreshes={} chars_visits={} ce_slots={} parts={}",
                        N, v.refreshes, v.chars, v.ce_slots, v.parts
                    );
                }
            }
        }
    };
}

walk!(
    n4,
    ce_and_chars_equal_a_rebuild_at_four_seats,
    1..=3u64,
    300
);
walk!(
    n8,
    ce_and_chars_equal_a_rebuild_at_eight_seats,
    1..=2u64,
    200
);
