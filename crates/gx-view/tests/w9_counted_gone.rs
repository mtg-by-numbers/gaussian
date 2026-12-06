//! Counted statics that come and go at random (CR 604.3, 613.4a, 613.4c): a
//! counted characteristic-defining creature and a counted lord are made in any
//! zone, moved, phased out and in (702.26b), given to another seat (613.1b)
//! and redealt inside a library, among taps and plain creatures. After every
//! event the incrementally pulled `ce` and `chars` equal a rebuild from a
//! zeroed `derived` (06 "Incremental behaviour"), at four and eight seats.
//!
//! A removed counted characteristic-defining static diffs narrowly
//! (`ce::delta`), so this walk is the oracle of that path: `w9_ce_quiet` holds
//! its fixed cases. Run with `--nocapture` to read the slots `chars` visited.

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, EventKind, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, zone_bit};
use gx_view::derive::{self, Buffer, Pull, ViewId};

use gx_compile::layout::types::CREATURE;

/// Cards: 1 a 2/2 creature; 11 a creature whose size is the number of
/// creatures its controller controls, in every zone (604.3); 12 a creature
/// that gives creatures you control +1/+1 for each of them (613.4c).
struct Prog;

const COUNTED: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: zone_bit::ALL,
}];
const COUNT_LORD: [Static; 1] = [Static {
    routine: 12,
    parts: 1,
    zones: 0,
}];

/// A counted part over creatures you control: the type mask and relation 1.
const fn counted(layer: u8, op: Op, cda: bool, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg: CREATURE as u64 | 1 << 16,
        p: 1,
        t: 1,
        from_regs: false,
        cda,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            11 => &COUNTED,
            12 => &COUNT_LORD,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let yours = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::You,
            other: false,
            attached: false,
        };
        match (routine, i) {
            (11, 0) => Some(counted(layer::L7A, Op::SetPtCount, true, Filter::SELF)),
            (12, 0) => Some(counted(layer::L7C, Op::ModPtCount, false, yours)),
            _ => None,
        }
    }
}

macro_rules! stir {
    ($m:ident, $name:ident, $seeds:expr, $steps:expr) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

            fn em(g: &mut St, d: &mut Dv, ev: &Event) -> bool {
                emit::<NoJournal, (), St>(g, d, &mut (), ev, &[]).is_ok()
            }

            fn create(g: &mut St, d: &mut Dv, card: u32, seat: usize, to: u8) {
                let Some(slot) = g.alloc_slot() else {
                    return;
                };
                let to = pack_dest(to, Pos::Bottom);
                let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create)
                    .with_b(card | (seat as u32) << 24);
                em(g, d, &ev);
            }

            fn obj(g: &St, slot: u16) -> u32 {
                g.obj(slot).map_or(u32::MAX, |o| o.to_u32())
            }

            /// A redeal's write of `slot` (`gx-search::determinise`): a new
            /// card in place, and the slot dirty in `CHARS_BASE`.
            fn redeal(g: &mut St, d: &mut Dv, slot: u16, card: u16) {
                g.slots[usize::from(slot)].card = card;
                let mut dr = d.regions();
                dr.set_dirty_slot(usize::from(slot), facet::CHARS_BASE);
                dr.bump(facet::CHARS_BASE);
            }

            /// A random slot of `from`, if any.
            fn any(rng: &mut Xoshiro256, from: &[u16]) -> Option<u16> {
                from.get(rng.below(from.len().max(1) as u32) as usize)
                    .copied()
            }

            /// One random event on a counted card (11 or 12), or noise.
            fn stir(g: &mut St, d: &mut Dv, rng: &mut Xoshiro256) {
                let field = zone::battlefield(N);
                let live: Vec<u16> = (0..g.header.slot_high)
                    .filter(|&s| {
                        let x = &g.slots[usize::from(s)];
                        x.zone != zone::NONE && matches!(x.card, 11 | 12)
                    })
                    .collect();
                let pick = any(rng, &live);
                let seat = match pick {
                    Some(s) => usize::from(g.slots[usize::from(s)].owner()),
                    None => rng.below(N as u32) as usize,
                };
                let zones = [
                    field,
                    zone::library(seat),
                    zone::hand(seat),
                    zone::graveyard(seat),
                ];
                let to = zones[rng.below(4) as usize];
                let on = |g: &St, s: u16| g.slots[usize::from(s)].zone == field;
                let out = |g: &St, s: u16| g.slots[usize::from(s)].status & status::PHASED_OUT != 0;
                let ev = match (rng.below(9), pick) {
                    (0, _) if live.len() < 6 => return create(g, d, 11 + rng.below(2), seat, to),
                    (1 | 2, Some(s)) if !out(g, s) => {
                        Event::zone_move(0, obj(g, s), pack_dest(to, Pos::Top), Cause::Effect)
                    }
                    (3, Some(s)) if on(g, s) => {
                        let kinds = [EventKind::PhaseOut, EventKind::PhaseIn];
                        Event::new(kinds[usize::from(out(g, s))], 0).with_a(obj(g, s))
                    }
                    (4, Some(s)) if on(g, s) && !out(g, s) => {
                        Event::new(EventKind::ControlChange, 0)
                            .with_a(obj(g, s))
                            .with_seat(rng.below(N as u32) as u8)
                    }
                    (5, _) => {
                        // Two library slots swap cards, as a redeal deals them.
                        let lib = g.zone_slots(zone::library(seat)).to_vec();
                        let (Some(a), Some(b)) = (any(rng, &lib), any(rng, &lib)) else {
                            return;
                        };
                        let (ca, cb) = (g.slots[usize::from(a)].card, g.slots[usize::from(b)].card);
                        redeal(g, d, a, cb);
                        return redeal(g, d, b, ca);
                    }
                    (6, _) => return create(g, d, 1, seat, to),
                    _ => {
                        // A plain creature taps or dies.
                        let bf = g.zone_slots(field).to_vec();
                        let Some(s) = any(rng, &bf).filter(|&s| g.slots[usize::from(s)].card == 1)
                        else {
                            return;
                        };
                        let yard = pack_dest(zone::graveyard(seat), Pos::Top);
                        match rng.below(3) {
                            0 => Event::zone_move(0, obj(g, s), yard, Cause::Effect),
                            _ => Event::tap(0, obj(g, s)),
                        }
                    }
                };
                em(g, d, &ev);
            }

            /// Every `chars` entry (its `gen` and `changed` aside) and every
            /// `ce` byte.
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

            /// Incremental `ce` and `chars` equal a rebuild after every event.
            #[test]
            fn $name() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut w = Box::new(Scratch::ZERO);
                for seed in $seeds {
                    (*g, *d) = (St::EMPTY, Dv::ZERO);
                    let mut rng = Xoshiro256::from_seed(seed);
                    // A seat opens with four creatures on the battlefield, six
                    // library cards and three hand cards.
                    for k in 0..13 * N {
                        let seat = k % N;
                        let to = match k / N {
                            0..=3 => zone::battlefield(N),
                            4..=9 => zone::library(seat),
                            _ => zone::hand(seat),
                        };
                        create(&mut g, &mut d, 1, seat, to);
                    }
                    let (mut visits, mut gone) = (0u64, 0u32);
                    for step in 0..$steps {
                        let before = gx_view::ce::count(&d.view());
                        stir(&mut g, &mut d, &mut rng);
                        let armed = gx_alloc::check::arm();
                        derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Ce).expect("ce");
                        let pulled = derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars);
                        if let Pull::Refreshed { entries, .. } = pulled.expect("chars") {
                            visits += u64::from(entries);
                        }
                        assert_eq!(armed.disarm(), 0);
                        gone += u32::from(gx_view::ce::count(&d.view()) < before);
                        *full = Dv::ZERO;
                        derive::pull(&*g, &mut *full, &Prog, &mut *w, ViewId::Chars).expect("full");
                        assert!(same(&d, &full), "seed {seed} step {step}");
                    }
                    assert!(gone > 0, "seed {seed}: no counted static left the list");
                    eprintln!("w9_counted_gone n={N} seed={seed} visits={visits} gone={gone}");
                }
            }
        }
    };
}

stir!(
    n4,
    stirred_counted_statics_equal_a_rebuild_at_four_seats,
    1..=6u64,
    2000
);
stir!(
    n8,
    stirred_counted_statics_equal_a_rebuild_at_eight_seats,
    1..=4u64,
    1500
);
