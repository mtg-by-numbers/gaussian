//! The fresh mask and every change-driven view against `verify`'s oracle:
//! after each event of a long seeded sequence (creates, zone moves, taps,
//! counters, damage, life, rollbacks to undo marks), the incrementally pulled
//! views equal a full rebuild from a zeroed `derived`, at four and eight
//! seats, and a pull with nothing bumped since is `Fresh` without work
//! (03 "Incremental behaviour", 06 "Incremental behaviour", 14 "Incremental
//! behaviour"; D4, D6, D11; CR 400.7, 613.1, 704.3).
//!
//! The cards include statics (a lord, an ability remover, a CDA that works
//! in every zone), triggered and replacement stubs, and the events add and
//! end effect records and delayed triggers, so every quiet refresh (`ce`,
//! `trig_index`, `repl_index`: 06, 07, 08 "quiet refresh") is tested on
//! both sides of its gate: a wrong "nothing to do" leaves the incremental
//! bytes different from the rebuild.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, RECORD_WORDS, TRIG_RECORD_WORDS, bytes_to_words, ce_scope, delayed_to_bytes,
    record_to_words,
};
use gx_state::event::{Event, EventKind, SEAT_NONE, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d08_triggers::Delayed;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer, zone_bit};
use gx_view::derive::{self, Buffer, Pull, ViewId};
use gx_view::{repl_index, trig_index};

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};

/// Cards: 2 a lord (other creatures you control get +1/+1, 613.4c); 3 an
/// ability remover (creatures lose all abilities, 613.1f: the indexes drop
/// their sources); 4 a CDA that is 5/5 in every zone (604.3); every other
/// card a 1/1 creature with no statics. Layered runs add 8 an Equipment
/// (+1/+0 to the equipped creature) and 9 a control Aura (its controller
/// controls the enchanted creature, 613.1b), attached, unattached and moved
/// between hosts, and control changes of their own (AUDIT-w6 W6-1, W6-2).
/// Layered runs also add 10 a counted pump (creatures you control get +1/+1
/// for each land you control, CR 604.3, 613.4c: a count input moving in one
/// batch with a non-member's status change, or a member leaving) and 11 the
/// land it counts, and +1/+1 on itself per loyalty counter (kind 3, which random events put and remove; CR 122.1, 604.3). Routine 100 is a resolution pump from regs (611.2d).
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
const ANTHEM: [Static; 1] = [Static {
    routine: 6,
    parts: 1,
    zones: 0,
}];
const TYPER: [Static; 1] = [Static {
    routine: 7,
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
const COUNT_LORD: [Static; 1] = [Static {
    routine: 10,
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

const CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            8 => {
                return Face {
                    types: ARTIFACT,
                    attach: attach::EQUIPMENT,
                    name: 8,
                    ..Face::default()
                };
            }
            9 => {
                return Face {
                    types: ENCHANTMENT,
                    attach: attach::AURA,
                    enchant: CREATURE,
                    name: 9,
                    ..Face::default()
                };
            }
            11 => {
                return Face {
                    types: LAND,
                    name: 11,
                    ..Face::default()
                };
            }
            _ => {}
        }
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &LORD,
            3 => &REMOVER,
            4 => &CDA,
            6 => &ANTHEM,
            7 => &TYPER,
            8 => &EQUIP,
            9 => &CTL_AURA,
            10 => &COUNT_LORD,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) => part(
                layer::L7C,
                Op::ModPt,
                1,
                1,
                Filter {
                    ctl: Rel::You,
                    other: true,
                    attached: false,
                    ..CREATURES
                },
            ),
            (3, 0) => part(layer::L6, Op::RemoveAll, 0, 0, CREATURES),
            (4, 0) => Part {
                cda: true,
                ..part(layer::L7A, Op::SetPt, 5, 5, Filter::SELF)
            },
            // Layered runs: an anthem (creatures you control, 613.4c), a
            // type changer (613.1d) and resolution parts: control change
            // (613.1b), switch (613.4d), "becomes an artifact".
            (6, 0) => part(
                layer::L7C,
                Op::ModPt,
                1,
                1,
                Filter {
                    ctl: Rel::You,
                    ..CREATURES
                },
            ),
            (7, 0) => Part {
                arg: 1,
                ..part(
                    layer::L4,
                    Op::AddTypes,
                    0,
                    0,
                    Filter {
                        ctl: Rel::You,
                        ..CREATURES
                    },
                )
            },
            (8, 0) => part(layer::L7C, Op::ModPt, 1, 0, Filter::ATTACHED),
            (9, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::ATTACHED)
            },
            (10, 0) => Part {
                arg: u64::from(LAND) | (1 << 16),
                ..part(
                    layer::L7C,
                    Op::ModPtCount,
                    1,
                    1,
                    Filter {
                        ctl: Rel::You,
                        ..CREATURES
                    },
                )
            },
            (10, 1) => Part {
                arg: 3,
                ext: gx_prog::count::EXT_FLAGS | gx_prog::count::EXT_COUNTERS,
                ..part(layer::L7C, Op::ModPtCount, 1, 1, Filter::SELF)
            },
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::SELF)
            },
            (102, 0) => part(layer::L7D, Op::Switch, 0, 0, Filter::SELF),
            (103, 0) => Part {
                arg: 1,
                ..part(layer::L4, Op::AddTypes, 0, 0, Filter::SELF)
            },
            (100, 0) => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
}

/// The card a create names: mostly plain, some with statics, some with
/// triggered or replacement abilities.
fn card_of(rng: &mut Xoshiro256, next: u32, layered: bool) -> u32 {
    if layered && rng.below(4) == 0 {
        return 6 + rng.below(4);
    }
    if layered && rng.below(8) == 0 {
        return 10 + rng.below(2);
    }
    match rng.below(16) {
        0 => 2,
        1 => 3,
        2 => 4,
        3 => u32::from(trig_index::stub::DEATH_WATCH),
        4 => u32::from(trig_index::stub::ENTER_WATCH),
        5 => u32::from(trig_index::stub::NO_CREATURES),
        6 => u32::from(repl_index::stub::DRAW_TWO),
        7 => u32::from(repl_index::stub::PREVENT_SELF),
        // Plain cards: ids past the ones above.
        _ => 16 + next,
    }
}

/// The views a pull of these three reaches: `ce`, `chars`, both indexes and
/// `sba_cand` (D4 order).
const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

/// Payload words for `emit` and how many are used.
#[derive(Clone, Copy)]
struct Payload([u16; 192], usize);

macro_rules! oracle {
    ($m:ident, $name:ident, $seeds:expr, $steps:expr) => {
        oracle!($m, $m, $name, $seeds, $steps, false);
    };
    ($m:ident, $modname:ident, $name:ident, $seeds:expr, $steps:expr, $layered:expr) => {
        mod $modname {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

            /// The layered run: anthems, type changers, control changes and
            /// objects moved through graveyards and exile as well.
            const LAYERED: bool = $layered;

            fn em<J: Journal>(g: &mut St, d: &mut Dv, (ev, p): (Event, Payload)) -> bool {
                emit::<J, (), St>(g, d, &mut (), &ev, &p.0[..p.1]).is_ok()
            }

            fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) -> u8 {
                let mut views = 0u8;
                for v in TOP {
                    match derive::pull(g, d, &Prog, w, v).expect("built") {
                        Pull::Fresh => {}
                        Pull::Refreshed { views: m, .. } => views |= m,
                    }
                }
                assert!(repl_index::numbering_in_order(g, d, &Prog));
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

            /// Every slot-indexed byte at or past a mark is as `ZERO` left it:
            /// the store's slots past its mark, `derived`'s `chars` entries,
            /// slot dirty masks and slot summaries past its own; and
            /// `derived`'s mark covers the store's (01 "Slot high-water
            /// mark"). The fork copies up to the marks on this ground.
            fn past_marks_pristine(g: &St, d: &mut Dv) -> bool {
                let hs = usize::from(g.header.slot_high);
                let store = (hs..S).all(|i| g.slots[i] == St::EMPTY.slots[i]);
                let hd = gx_state::event::EmitDerived::regions(d).high();
                let bit = |b: &[u8], i: usize| b[i / 8] & (1 << (i % 8)) != 0;
                let derived = d.chars[gx_state::store::d06_layers::ChEntry::SIZE * hd..]
                    .iter()
                    .all(|&b| b == 0)
                    && d.dirty[8 * hd..8 * S].iter().all(|&b| b == 0)
                    && (hd..S).all(|i| !bit(&d.slot_marks, i) && !bit(&d.slot_marks, S + i));
                store && derived && hd >= hs
            }

            /// The dirty summary names every slot whose mask holds a facet
            /// some view reads (03 "Incremental behaviour"), and `chars`'
            /// own summary every slot whose mask holds a facet it reads (06
            /// "Incremental behaviour"): `chars`' seed loop and its full-R
            /// take walk that set, so a slot it misses is a slot it never
            /// refreshes.
            fn summary_covers(d: &mut Dv) -> bool {
                let r = gx_state::event::EmitDerived::regions(d);
                let chars_reads = gx_state::event::emit::CHARS_READS;
                (0..S).all(|si| {
                    let f = r.dirty_slot(si);
                    let b = r.summary_word(si / 64) & (1 << (si % 64)) != 0;
                    let c = r.chars_summary_word(si / 64) & (1 << (si % 64)) != 0;
                    (f & gx_state::event::emit::ANY_READ == 0 || b) && (f & chars_reads == 0 || c)
                })
            }

            /// After a `chars` refresh (which takes every facet it reads from
            /// the slots it walks), a slot holds a `chars` bit exactly when
            /// its mask still holds a facet `chars` reads: the bits it could
            /// not take are held back for another view, and nothing else.
            fn chars_summary_exact(d: &mut Dv) -> bool {
                let r = gx_state::event::EmitDerived::regions(d);
                let chars_reads = gx_state::event::emit::CHARS_READS;
                let hi = r.high();
                (0..hi).all(|si| {
                    (r.chars_summary_word(si / 64) & (1 << (si % 64)) != 0)
                        == (r.dirty_slot(si) & chars_reads != 0)
                })
            }

            /// A random event and its payload words.
            fn random_event(
                g: &St,
                rng: &mut Xoshiro256,
                next: &mut u32,
            ) -> Option<(Event, Payload)> {
                let mut p = Payload([0; 192], 0);
                if rng.below(8) == 0 {
                    return record_event(g, rng, &mut p).map(|e| (e, p));
                }
                Some((plain_event(g, rng, next)?, p))
            }

            /// An effect record or a delayed trigger added or ended: the
            /// store-wide inputs of `ce` and the indexes.
            fn record_event(g: &St, rng: &mut Xoshiro256, p: &mut Payload) -> Option<Event> {
                let bf = g.zone_slots(zone::battlefield(N));
                let k = rng.below(4);
                Some(match rng.below(4) {
                    0 => {
                        let o = g.obj(*bf.get(rng.below(bf.len().max(1) as u32) as usize)?)?;
                        // Half the records lock their members at resolution
                        // (CR 611.2c): set `k` holds the battlefield now, so a
                        // zone move takes a member out of it.
                        let locked = rng.below(2) == 0;
                        let r = CeRecord {
                            src: o.to_u32(),
                            scope: if locked {
                                ce_scope::SET + k
                            } else {
                                o.to_u32()
                            },
                            routine: if LAYERED {
                                100 + rng.below(4) as u16
                            } else {
                                100
                            },
                            regs: [1 + rng.below(2) as i16, 1, 0],
                            ..CeRecord::ZERO
                        };
                        let mut r = r;
                        if LAYERED {
                            r.set_controller(rng.below(N as u32) as u8);
                        }
                        assert!(record_to_words(&r, &mut p.0));
                        p.1 = RECORD_WORDS;
                        if locked {
                            for &si in bf {
                                let w = RECORD_WORDS + 2 * (si as usize / 32);
                                let half = (si as usize % 32) / 16;
                                p.0[w + half] |= 1 << (si % 16);
                            }
                            p.1 = RECORD_WORDS + 2 * (S / 32);
                        }
                        Event::new(EventKind::CeAdd, 0).with_c(k)
                    }
                    1 => Event::new(EventKind::CeEnd, 0).with_c(k),
                    2 => {
                        let rec = Delayed {
                            named_lki: NO_LKI,
                            kind: EventKind::ZoneMove as u8,
                            ..Delayed::ZERO
                        };
                        assert!(bytes_to_words(&delayed_to_bytes(&rec), &mut p.0));
                        p.1 = TRIG_RECORD_WORDS;
                        Event::new(EventKind::DelayedAdd, 0)
                    }
                    _ => Event::new(EventKind::DelayedEnd, 0).with_c(k),
                })
            }

            /// Layered runs: an attachment edit or a control change of a
            /// permanent (CR 701.3, 613.1b), the events whose rollback must
            /// set the host dirty as `emit` did (W6-1).
            fn attach_event(
                rng: &mut Xoshiro256,
                seat: u8,
                pick: &dyn Fn(&mut Xoshiro256, &[u16]) -> Option<u32>,
                bf: &[u16],
            ) -> Option<Event> {
                Some(match rng.below(4) {
                    0 | 1 => Event::new(EventKind::Attach, 0)
                        .with_a(pick(rng, bf)?)
                        .with_b(pick(rng, bf)?),
                    2 => Event::new(EventKind::Unattach, 0).with_a(pick(rng, bf)?),
                    _ => Event::new(EventKind::ControlChange, 0)
                        .with_a(pick(rng, bf)?)
                        .with_seat(seat),
                })
            }

            fn plain_event(g: &St, rng: &mut Xoshiro256, next: &mut u32) -> Option<Event> {
                let seat = rng.below(N as u32) as u8;
                let bf = g.zone_slots(zone::battlefield(N));
                let pick = |rng: &mut Xoshiro256, z: &[u16]| -> Option<u32> {
                    let s = *z.get(rng.below(z.len().max(1) as u32) as usize)?;
                    g.obj(s).map(|o| o.to_u32())
                };
                if LAYERED && rng.below(5) == 0 {
                    return attach_event(rng, seat, &pick, bf);
                }
                Some(match rng.below(if LAYERED { 16 } else { 14 }) {
                    0 if (*next as usize) < S / 2 => {
                        let to = if rng.below(2) == 0 {
                            zone::battlefield(N)
                        } else if LAYERED && rng.below(2) == 0 {
                            [zone::graveyard(seat as usize), zone::exile(N)][rng.below(2) as usize]
                        } else {
                            zone::library(seat as usize)
                        };
                        let ev =
                            Event::zone_move(0, *next, pack_dest(to, Pos::Bottom), Cause::Create)
                                .with_b(card_of(rng, *next, LAYERED) | u32::from(seat) << 24);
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
                    11 => Event::gain_life(0, seat, rng.below(6), 0),
                    // A slot freed (CR 111.7) and the lowest free slot
                    // reused, below the high-water mark (01 "Slot
                    // high-water mark").
                    12 => {
                        let z = if rng.below(2) == 0 {
                            bf
                        } else {
                            g.zone_slots(zone::graveyard(seat as usize))
                        };
                        let o = pick(rng, z)?;
                        Event::zone_move(0, o, pack_dest(zone::NONE, Pos::Top), Cause::Cease)
                    }
                    13 => {
                        let slot = g.alloc_slot()?;
                        Event::zone_move(
                            0,
                            u32::from(slot),
                            pack_dest(zone::battlefield(N), Pos::Bottom),
                            Cause::Create,
                        )
                        .with_b(card_of(rng, u32::from(slot), LAYERED) | u32::from(seat) << 24)
                    }
                    // Layered runs only: a permanent to exile, and one back
                    // from a graveyard or exile.
                    14 => Event::zone_move(
                        0,
                        pick(rng, bf)?,
                        pack_dest(zone::exile(N), Pos::Top),
                        Cause::Effect,
                    ),
                    _ => {
                        let z = if rng.below(2) == 0 {
                            zone::graveyard(seat as usize)
                        } else {
                            zone::exile(N)
                        };
                        Event::zone_move(
                            0,
                            pick(rng, g.zone_slots(z))?,
                            pack_dest(zone::battlefield(N), Pos::Bottom),
                            Cause::Effect,
                        )
                    }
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
                    // A counted size and two lands it counts sit on the board
                    // from the start (CR 604.3, 613.4c), so every run has the
                    // battlefield reach and a count input that moves.
                    for card in [10u32, 11, 11] {
                        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                        let ev = Event::zone_move(0, next, to, Cause::Create).with_b(card);
                        em::<NoJournal>(&mut g, &mut d, (ev, Payload([0; 192], 0)));
                        next += 1;
                    }
                    for _ in 0..(6 * N) {
                        if let Some(ev) = random_event(&g, &mut rng, &mut next) {
                            em::<NoJournal>(&mut g, &mut d, ev);
                        }
                    }
                    // One batch that moves a counted size's input (a land
                    // enters) beside a non-member's status change (a tap,
                    // CR 604.3, 613.4c), so the narrow counted reach is
                    // exercised before the random steps.
                    if let Some(&si) = g.zone_slots(zone::battlefield(N)).first()
                        && let Some(o) = g.obj(si)
                    {
                        em::<NoJournal>(
                            &mut g,
                            &mut d,
                            (Event::tap(0, o.to_u32()), Payload([0; 192], 0)),
                        );
                    }
                    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                    let ev = Event::zone_move(0, next, to, Cause::Create).with_b(11);
                    em::<NoJournal>(&mut g, &mut d, (ev, Payload([0; 192], 0)));
                    next += 1;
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
                            derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars)
                                .expect("chars");
                            assert!(
                                chars_summary_exact(&mut d),
                                "seed {seed} step {step}: chars summary exact"
                            );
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
                        assert!(
                            past_marks_pristine(&g, &mut d),
                            "seed {seed} step {step}: marks"
                        );
                        assert!(
                            past_marks_pristine(&g, &mut full),
                            "seed {seed} step {step}: full"
                        );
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
    n2,
    incremental_views_equal_a_rebuild_at_two_seats,
    1..=2u64,
    500
);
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

oracle!(
    n2,
    layered2,
    layered_views_equal_a_rebuild_at_two_seats,
    1..=6u64,
    600,
    true
);
oracle!(
    n4,
    layered4,
    layered_views_equal_a_rebuild_at_four_seats,
    1..=12u64,
    900,
    true
);
oracle!(
    n8,
    layered8,
    layered_views_equal_a_rebuild_at_eight_seats,
    1..=6u64,
    600,
    true
);

#[path = "incremental_oracle/keyword_dep.rs"]
mod keyword_dep;
