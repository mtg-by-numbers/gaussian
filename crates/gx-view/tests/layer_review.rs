//! The REVIEW-230 fixes to the layer work, each reproduced first: `CeAdd`
//! keeps to its write-set (F1, 613.7b), `chars` reads `CONTROL_SINCE` (F2),
//! an entry's members are decided before it applies (F3, 613.6), signature
//! status and colour summary bits (F5, F6; 105.2, 113.1, 707.10a), the
//! multi-part capacity stall (F7), `is_fresh` over the closure (F8), the
//! copy flag (F9), `other` against the source's incarnation (F10, 400.7),
//! the `ce` checksum over records (F12), full refreshes from zero (F13),
//! locked-set rollback (F14, 611.2c, D6) and phasing (F16, 702.26b).
//! Every test arms the checking allocator and asserts 0 allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    CE_ADD_KEEP_TS, RECORD_WORDS, ce_flag, ce_scope, dur, record_to_words,
};
use gx_state::event::facet;
use gx_state::event::verify::StoreFacets;
use gx_state::event::{EmitDerived, Event, EventKind, WRITES, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, sig};
use gx_view::derive::{self, Buffer, DeriveError, ViewId};
use std::sync::{Mutex, MutexGuard};

use gx_compile::layout::types::CREATURE;

// ---------------------------------------------------------------- program

/// Cards: 1 a colourless 2/2; 2 a "lord" (+1/+1 to creatures its controller
/// controls, others only); 3 a usurper (layer 2: creatures its controller
/// controls become seat 1's; it changes its own controller too); 4 a
/// two-part self static (layers 4 and 7c); 5 a red-green 1/1.
/// Routines 100 on are resolution parts: a +X/+X pump from regs (611.2d),
/// "other creatures get +1/+1", "becomes blue" (layer 5), "loses all
/// abilities" (layer 6), and a layer-6 characteristic-defining keyword grant.
struct Prog;

const LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];
const USURPER: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];
const TWO: [Static; 1] = [Static {
    routine: 4,
    parts: 2,
    zones: 0,
}];

const fn part(layer: u8, op: Op, arg: u64, p: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg,
        p,
        t: p,
        from_regs: false,
        cda: false,
        filter,
    }
}

const YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: false,
    attached: false,
};
const OTHERS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: true,
    attached: false,
};

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let colours = if card == 5 { 0b11000 } else { 0 };
        Face {
            types: CREATURE,
            colours,
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            2 => &LORD,
            3 => &USURPER,
            4 => &TWO,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) => Part {
                filter: Filter {
                    other: true,
                    attached: false,
                    ..YOURS
                },
                ..part(layer::L7C, Op::ModPt, 0, 1, YOURS)
            },
            (3, 0) => part(layer::L2, Op::Control, 1, 0, YOURS),
            (4, 0) => part(layer::L4, Op::AddTypes, 1, 0, Filter::SELF),
            (4, 1) => part(layer::L7C, Op::ModPt, 0, 1, Filter::SELF),
            (100, 0) => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            (101, 0) => part(layer::L7C, Op::ModPt, 0, 1, OTHERS),
            (102, 0) => part(layer::L5, Op::AddColors, 0b10, 0, Filter::SELF),
            (103, 0) => part(layer::L6, Op::RemoveAll, 0, 0, Filter::SELF),
            (105, 0) => part(layer::L2, Op::Control, 1, 0, OTHERS),
            (104, 0) => Part {
                cda: true,
                ..part(layer::L6, Op::AddKeywords, 1 << 5, 0, Filter::SELF)
            },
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

            fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32) -> u32 {
                let ev = Event::zone_move(
                    0,
                    slot,
                    pack_dest(zone::battlefield(N), Pos::Bottom),
                    Cause::Create,
                )
                .with_b(card | owner << 24);
                assert!(em::<NoJournal>(g, d, ev, &[]));
                g.obj(slot as u16).unwrap().to_u32()
            }

            fn move_to(g: &mut St, d: &mut Dv, obj: u32, to: u8) -> u32 {
                let ev = Event::zone_move(0, obj, pack_dest(to, Pos::Top), Cause::Destroy);
                assert!(em::<NoJournal>(g, d, ev, &[]));
                g.obj(obj as u16).unwrap().to_u32()
            }

            fn record(src: u32, scope: u32, routine: u16, regs: [i16; 3], flags: u8) -> CeRecord {
                let mut r = CeRecord {
                    src,
                    scope,
                    routine,
                    regs,
                    dur_kind: dur::INDEFINITE,
                    ..CeRecord::ZERO
                };
                r.set_flags(flags);
                r
            }

            fn add(g: &mut St, d: &mut Dv, k: u32, r: &CeRecord, row_flags: u8) -> bool {
                let mut p = [0u16; RECORD_WORDS];
                assert!(record_to_words(r, &mut p));
                let ev = Event::new(EventKind::CeAdd, 0)
                    .with_c(k)
                    .with_flags(row_flags);
                em::<NoJournal>(g, d, ev, &p)
            }

            /// A write outside `emit` (as scenario setup does): the slot's facets that
            /// changed are set dirty and bumped.
            fn write_status(g: &mut St, d: &mut Dv, slot: usize, f: impl FnOnce(&mut u16)) {
                let before = g.slots[slot];
                f(&mut g.slots[slot].status);
                let t = gx_state::event::verify::slot_facets(&before, &g.slots[slot]);
                let mut r = EmitDerived::regions(d);
                r.set_dirty_slot(slot, t);
                r.bump(t);
            }

            fn pull(g: &St, d: &mut Dv) -> Result<(), DeriveError> {
                chars::pull(g, d, &Prog, &mut *sc()).map(|_| ())
            }

            fn masked(e: Option<ChEntry>) -> Option<ChEntry> {
                e.map(|e| ChEntry {
                    r#gen: 0,
                    changed: 0,
                    ..e
                })
            }

            /// A buffer for full recomputes, so no test allocates while armed.
            static FRESH: Mutex<Dv> = Mutex::new(Dv::ZERO);

            /// The incremental `chars` equals a full recompute from the store.
            fn full_equals(g: &St, d: &mut Dv) {
                pull(g, d).expect("chars builds");
                let mut fresh = FRESH.lock().unwrap_or_else(|e| e.into_inner());
                *fresh = Dv::ZERO;
                pull(g, &mut fresh).expect("chars builds");
                let (a, b) = (d.view(), fresh.view());
                for s in 0..S {
                    assert_eq!(
                        masked(chars::get(&a, s)),
                        masked(chars::get(&b, s)),
                        "slot {s}"
                    );
                }
            }

            fn status_of(e: &ChEntry) -> u16 {
                (u128::from_le_bytes(e.signature) >> sig::STATUS) as u16
            }

            // ---------------------------------------------------------------- tests

            /// F1, 613.7b: `CeAdd` stamps from the header's counter, and `TIMESTAMP`
            /// is in its write-set, so the fold touches only `WRITES[CeAdd]`; `CeEnd`
            /// touches only `WRITES[CeEnd]` (03 "Invariants and verify").
            #[test]
            fn ce_add_and_end_keep_to_their_write_sets() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                assert_ne!(WRITES[EventKind::CeAdd as usize] & facet::TIMESTAMP, 0);
                let armed = gx_alloc::check::arm();
                for (row, set) in [(0u8, ce_scope::NONE), (CE_ADD_KEEP_TS, a)] {
                    let before = *g;
                    assert!(add(&mut g, &mut d, 2, &record(a, set, 100, [1; 3], 0), row));
                    let t = before.touched(&g);
                    assert_eq!(
                        t & !WRITES[EventKind::CeAdd as usize],
                        0,
                        "CeAdd wrote {t:#x}"
                    );
                    let before = *g;
                    assert!(em::<NoJournal>(
                        &mut g,
                        &mut d,
                        Event::new(EventKind::CeEnd, 0).with_c(2),
                        &[]
                    ));
                    let t = before.touched(&g);
                    assert_eq!(
                        t & !WRITES[EventKind::CeEnd as usize],
                        0,
                        "CeEnd wrote {t:#x}"
                    );
                }
                assert_eq!(armed.disarm(), 0);
            }

            /// F9: the record's `copy` flag (06-ce-record.toml bit 3) survives `CeAdd`;
            /// the keep-stamp request is the row's flag and keeps the staged `ts`.
            #[test]
            fn copy_flag_survives_and_keep_ts_is_a_row_flag() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                let armed = gx_alloc::check::arm();
                let t0 = g.header.next_ts;
                let mut r = record(a, a, 100, [0; 3], ce_flag::COPY | ce_flag::LOCKED);
                assert!(add(&mut g, &mut d, 0, &r, 0));
                assert_eq!(g.ce[0].flags(), ce_flag::COPY | ce_flag::LOCKED);
                assert_eq!((g.ce[0].ts, g.header.next_ts), (t0, t0 + 1));
                r.ts = 3;
                assert!(add(&mut g, &mut d, 1, &r, CE_ADD_KEEP_TS));
                assert_eq!((g.ce[1].ts, g.header.next_ts), (3, t0 + 1));
                assert_eq!(g.ce[1].flags(), ce_flag::COPY | ce_flag::LOCKED);
                assert_eq!(armed.disarm(), 0);
            }

            /// F2: summoning sickness (`status::SICK`, owned by `CONTROL_SINCE`) is a
            /// signature status bit; an incremental refresh after it toggles equals a
            /// full recompute.
            #[test]
            fn sickness_toggle_refreshes_chars() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                create(&mut g, &mut d, 0, 1, 0);
                create(&mut g, &mut d, 1, 2, 0);
                let armed = gx_alloc::check::arm();
                full_equals(&g, &mut d);
                write_status(&mut g, &mut d, 0, |s| *s |= status::SICK);
                full_equals(&g, &mut d);
                assert_ne!(status_of(&chars::get(&d.view(), 0).unwrap()) & 1 << 10, 0);
                write_status(&mut g, &mut d, 0, |s| *s &= !status::SICK);
                full_equals(&g, &mut d);
                assert_eq!(armed.disarm(), 0);
            }

            /// F3, 613.6: a layer-2 static that also changes its own source's
            /// controller decides its members first: every creature its controller
            /// controlled, before and after the source's slot, changes control.
            #[test]
            fn members_are_decided_before_the_entry_applies() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                create(&mut g, &mut d, 0, 1, 0);
                create(&mut g, &mut d, 1, 3, 0);
                create(&mut g, &mut d, 2, 1, 0);
                create(&mut g, &mut d, 3, 1, 2);
                let armed = gx_alloc::check::arm();
                pull(&g, &mut d).unwrap();
                let v = d.view();
                let ctl = [0, 1, 2, 3].map(|s| chars::get(&v, s).unwrap().controller());
                assert_eq!(
                    ctl,
                    [1, 1, 1, 2],
                    "slot order does not matter; seat 2's is not"
                );
                assert_eq!(armed.disarm(), 0);
            }

            /// F5: an ability on the stack is an ability, not a spell or a card
            /// (113.1, 112.1); a creature on the battlefield is a card on the
            /// battlefield (02-signature `status` bits 11 to 14).
            #[test]
            fn stack_abilities_are_abilities() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                let ev = Event::new(EventKind::PushAbility, 0)
                    .with_seat(0)
                    .with_a(1)
                    .with_b(a);
                assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                let armed = gx_alloc::check::arm();
                pull(&g, &mut d).unwrap();
                let v = d.view();
                let ab = status_of(&chars::get(&v, 1).unwrap());
                assert_eq!(
                    ab >> 11 & 0b1111,
                    0b0010,
                    "ability: not spell, card or permanent"
                );
                let bear = status_of(&chars::get(&v, 0).unwrap());
                assert_eq!(bear >> 11 & 0b1111, 0b1100, "card on the battlefield");
                assert_eq!(armed.disarm(), 0);
            }

            /// F6, 105.2: the colourless and multicoloured summary bits follow the
            /// colours: a colourless object made blue is mono-blue, a red-green object
            /// made blue too is multicoloured.
            #[test]
            fn colour_summary_bits_follow_colour_changes() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                let b = create(&mut g, &mut d, 1, 5, 0);
                let armed = gx_alloc::check::arm();
                pull(&g, &mut d).unwrap();
                let v = d.view();
                assert_eq!(chars::colours(&chars::get(&v, 0).unwrap()), 1 << 5);
                assert_eq!(
                    chars::colours(&chars::get(&v, 1).unwrap()),
                    0b100_1000 | 0b1_0000
                );
                assert!(add(
                    &mut g,
                    &mut d,
                    0,
                    &record(a, a, 102, [0; 3], ce_flag::LOCKED),
                    0
                ));
                assert!(add(
                    &mut g,
                    &mut d,
                    1,
                    &record(b, b, 102, [0; 3], ce_flag::LOCKED),
                    0
                ));
                pull(&g, &mut d).unwrap();
                let v = d.view();
                assert_eq!(chars::colours(&chars::get(&v, 0).unwrap()), 0b10);
                assert_eq!(chars::colours(&chars::get(&v, 1).unwrap()), 0b101_1010);
                assert_eq!(armed.disarm(), 0);
            }

            /// F7: 63 started multi-part effects fit the walk's member sets; a 64th is
            /// a declared capacity stall, never a silent fallback (06 "Cost and allocation").
            #[test]
            fn too_many_multi_part_effects_stall() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                for s in 0..63 {
                    create(&mut g, &mut d, s, 4, 0);
                }
                let armed = gx_alloc::check::arm();
                assert_eq!(pull(&g, &mut d), Ok(()));
                assert_eq!(chars::power(&d.view(), 62), Some(3));
                assert_eq!(armed.disarm(), 0);
                create(&mut g, &mut d, 63, 4, 0);
                let armed = gx_alloc::check::arm();
                assert_eq!(pull(&g, &mut d), Err(DeriveError::Capacity(ViewId::Chars)));
                assert_eq!(armed.disarm(), 0);
            }

            /// F8: `is_fresh` of a view is false while a view it depends on is stale,
            /// agreeing with what `pull` would do.
            #[test]
            fn is_fresh_agrees_with_pull() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                let armed = gx_alloc::check::arm();
                derive::pull(&*g, &mut *d, &Prog, &mut *sc(), ViewId::ReplIndex).unwrap();
                assert!(derive::is_fresh(&d.parts().dr, ViewId::ReplIndex));
                assert!(em::<NoJournal>(&mut g, &mut d, Event::tap(0, a), &[]));
                assert!(!derive::is_fresh(&d.parts().dr, ViewId::Chars));
                assert!(!derive::is_fresh(&d.parts().dr, ViewId::ReplIndex));
                derive::pull(&*g, &mut *d, &Prog, &mut *sc(), ViewId::ReplIndex).unwrap();
                assert!(derive::is_fresh(&d.parts().dr, ViewId::ReplIndex));
                assert_eq!(armed.disarm(), 0);
            }

            /// F10, 400.7: "other creatures get +1/+1" from an effect whose source left:
            /// a new object in the source's slot is another creature, and is pumped.
            #[test]
            fn other_compares_incarnations() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                create(&mut g, &mut d, 1, 1, 0);
                let armed = gx_alloc::check::arm();
                assert!(add(
                    &mut g,
                    &mut d,
                    0,
                    &record(a, ce_scope::NONE, 101, [0; 3], 0),
                    0
                ));
                pull(&g, &mut d).unwrap();
                assert_eq!(chars::power(&d.view(), 0), Some(2), "the source itself");
                assert_eq!(chars::power(&d.view(), 1), Some(3));
                let a2 = move_to(&mut g, &mut d, a, zone::graveyard(0));
                move_to(&mut g, &mut d, a2, zone::battlefield(N));
                full_equals(&g, &mut d);
                assert_eq!(chars::power(&d.view(), 0), Some(3), "a new object (400.7)");
                assert_eq!(armed.disarm(), 0);
            }

            /// F12: replacing a record in the same row with the same stamp and new regs
            /// (a keep re-emit) reaches `chars`, though the record's source is not the
            /// affected object.
            #[test]
            fn same_row_replacement_refreshes_chars() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                let b = create(&mut g, &mut d, 1, 1, 0);
                let armed = gx_alloc::check::arm();
                let mut r = record(a, b, 100, [1, 1, 0], ce_flag::LOCKED);
                r.ts = 9;
                assert!(add(&mut g, &mut d, 0, &r, CE_ADD_KEEP_TS));
                full_equals(&g, &mut d);
                assert_eq!(chars::power(&d.view(), 1), Some(3));
                assert!(em::<NoJournal>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeEnd, 0).with_c(0),
                    &[]
                ));
                r.regs = [4, 4, 0];
                assert!(add(&mut g, &mut d, 0, &r, CE_ADD_KEEP_TS));
                full_equals(&g, &mut d);
                assert_eq!(chars::power(&d.view(), 1), Some(6));
                assert_eq!(armed.disarm(), 0);
            }

            /// F13, D11: a full refresh (a new epoch: every view generation 0) over
            /// stale `derived` bytes rebuilds from zero: the result equals a fresh
            /// buffer's, each entry's `gen` restarts, and no stale `ce` entry remains.
            #[test]
            fn full_refresh_rebuilds_from_zero() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                create(&mut g, &mut d, 0, 2, 0);
                create(&mut g, &mut d, 1, 1, 0);
                let armed = gx_alloc::check::arm();
                pull(&g, &mut d).unwrap();
                d.ce_entries.fill(0xA5);
                d.ce_orders.fill(0xFF);
                // Stale entries below the slot high-water mark (two slots):
                // a slot past it was never built, so its bytes are ZERO's (01
                // "Slot high-water mark").
                for b in d
                    .chars
                    .iter_mut()
                    .take(2 * gx_state::store::d06_layers::ChEntry::SIZE)
                    .skip(16)
                {
                    *b = 0xFE;
                }
                d.generations.fill(0);
                d.dirty.fill(0);
                pull(&g, &mut d).unwrap();
                let mut fresh = FRESH.lock().unwrap_or_else(|e| e.into_inner());
                *fresh = Dv::ZERO;
                pull(&g, &mut fresh).unwrap();
                assert_eq!(d.chars, fresh.chars);
                assert_eq!(d.ce_entries, fresh.ce_entries);
                assert_eq!(gx_view::ce::count(&d.view()), 1);
                assert_eq!(armed.disarm(), 0);
            }

            /// F14, 611.2c, D6: a rollback over a locked-set `CeAdd` and its `CeEnd`
            /// restores the record, the set words and both free masks, and `chars`
            /// equals a full recompute at each step.
            #[test]
            fn locked_set_add_and_end_roll_back() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                create(&mut g, &mut d, 1, 1, 0);
                create(&mut g, &mut d, 2, 1, 1);
                let mut p = [0u16; RECORD_WORDS + 2 * S / 32];
                let r = record(a, ce_scope::SET + 2, 100, [2, 2, 0], ce_flag::LOCKED);
                assert!(record_to_words(&r, &mut p));
                p[RECORD_WORDS] = 0b101;
                let armed = gx_alloc::check::arm();
                full_equals(&g, &mut d);
                let before = (g.ce, g.ce_free, g.locked, g.locked_free, g.header.next_ts);
                let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                assert!(em::<Undo>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeAdd, 0).with_c(4),
                    &p
                ));
                full_equals(&g, &mut d);
                assert_eq!(
                    [0, 1, 2].map(|s| chars::power(&d.view(), s)),
                    [Some(4), Some(2), Some(4)]
                );
                let mid = (g.ce, g.ce_free, g.locked, g.locked_free, g.header.next_ts);
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
                assert_eq!(
                    (g.ce, g.ce_free, g.locked, g.locked_free, g.header.next_ts),
                    before
                );
                full_equals(&g, &mut d);
                assert_eq!(chars::power(&d.view(), 0), Some(2));
                assert!(em::<NoJournal>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeAdd, 0).with_c(4),
                    &p
                ));
                assert_eq!(
                    (g.ce, g.ce_free, g.locked, g.locked_free, g.header.next_ts),
                    mid
                );
                let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                assert!(em::<Undo>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeEnd, 0).with_c(4),
                    &[]
                ));
                full_equals(&g, &mut d);
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
                assert_eq!(
                    (g.ce, g.ce_free, g.locked, g.locked_free, g.header.next_ts),
                    mid
                );
                full_equals(&g, &mut d);
                assert_eq!(chars::power(&d.view(), 2), Some(4));
                assert_eq!(armed.disarm(), 0);
            }

            /// REVIEW-main F13 (CR 611.2c, 613.1b): a locked-set control effect
            /// widens R to every slot when one of its members has a dirty input,
            /// and a dirty slot whose index equals the set id does not. Failed
            /// before: the set id was read as a slot index.
            #[test]
            fn locked_set_control_widens_on_its_members() {
                use gx_view::derive::Pull;
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let objs = [0, 1, 2, 3, 4].map(|s| create(&mut g, &mut d, s, 1, 0));
                let mut p = [0u16; RECORD_WORDS + 2 * S / 32];
                // Set 2 (scope id 3): slots 0 and 2 become seat 1's.
                let r = record(objs[4], ce_scope::SET + 2, 105, [0; 3], ce_flag::LOCKED);
                assert!(record_to_words(&r, &mut p));
                p[RECORD_WORDS] = 0b101;
                assert!(em::<NoJournal>(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::CeAdd, 0).with_c(4),
                    &p
                ));
                let armed = gx_alloc::check::arm();
                full_equals(&g, &mut d);
                assert_eq!(chars::get(&d.view(), 2).unwrap().controller(), 1);
                let tapped = |g: &mut St, d: &mut Dv, o: u32| {
                    assert!(em::<NoJournal>(g, d, Event::tap(0, o), &[]));
                    match chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap() {
                        Pull::Refreshed { entries, .. } => entries,
                        Pull::Fresh => 0,
                    }
                };
                assert_eq!(tapped(&mut g, &mut d, objs[3]), 1, "slot 3 is no member");
                // Every slot below the slot high-water mark (five created; 01).
                assert_eq!(tapped(&mut g, &mut d, objs[2]), 5, "a member");
                full_equals(&g, &mut d);
                assert_eq!(armed.disarm(), 0);
            }

            /// REVIEW-main F14 (CR 613.3, 613.7c): a keyword counter placed after a
            /// "loses all abilities" effect still grants its keyword, though a
            /// layer-6 characteristic-defining ability with a later timestamp sorts
            /// first; a counter stamped `u32::MAX` counts too. Failed before: the CDA
            /// advanced the counters' window past the removal; a stamp of `u32::MAX`
            /// was outside every window.
            #[test]
            fn keyword_counters_order_past_a_cda() {
                use gx_state::event::{SEAT_NONE, counter::KEYWORD_FROM};
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let a = create(&mut g, &mut d, 0, 1, 0);
                let armed = gx_alloc::check::arm();
                let lock = ce_flag::LOCKED;
                assert!(add(&mut g, &mut d, 0, &record(a, a, 103, [0; 3], lock), 0));
                let kw = Event::new(EventKind::AddCounters, 0)
                    .with_seat(SEAT_NONE)
                    .with_a(a)
                    .with_c(u32::from(KEYWORD_FROM) + 1 | 1 << 8);
                assert!(em::<NoJournal>(&mut g, &mut d, kw, &[]));
                assert!(add(&mut g, &mut d, 1, &record(a, a, 104, [0; 3], lock), 0));
                full_equals(&g, &mut d);
                let e = chars::get(&d.view(), 0).unwrap();
                assert_eq!(chars::keywords(&e) & 0b10, 0b10, "the counter's keyword");
                // The CDA applied first, so the later removal takes its keyword.
                assert_eq!(chars::keywords(&e) & 1 << 5, 0, "the CDA's keyword");
                let cell = usize::from(g.slots[0].spill);
                g.counter_spill[cell].stamp = u32::MAX;
                let mut r = EmitDerived::regions(&mut *d);
                r.set_dirty_slot(0, facet::COUNTERS);
                r.bump(facet::COUNTERS);
                full_equals(&g, &mut d);
                let e = chars::get(&d.view(), 0).unwrap();
                assert_eq!(chars::keywords(&e) & 0b10, 0b10, "stamp u32::MAX");
                assert_eq!(armed.disarm(), 0);
            }

            /// F16, 702.26b: a phased-out lord's static does not function, and a
            /// phased-out creature is not affected by a lord's battlefield effect.
            #[test]
            fn phased_out_permanents_are_left_out() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                create(&mut g, &mut d, 0, 2, 0);
                create(&mut g, &mut d, 1, 1, 0);
                create(&mut g, &mut d, 2, 1, 0);
                let armed = gx_alloc::check::arm();
                full_equals(&g, &mut d);
                assert_eq!(chars::power(&d.view(), 1), Some(3));
                write_status(&mut g, &mut d, 1, |s| *s |= status::PHASED_OUT);
                full_equals(&g, &mut d);
                assert_eq!(
                    [1, 2].map(|s| chars::power(&d.view(), s)),
                    [Some(2), Some(3)]
                );
                write_status(&mut g, &mut d, 1, |s| *s &= !status::PHASED_OUT);
                write_status(&mut g, &mut d, 0, |s| *s |= status::PHASED_OUT);
                full_equals(&g, &mut d);
                assert_eq!(
                    [1, 2].map(|s| chars::power(&d.view(), s)),
                    [Some(2), Some(2)]
                );
                assert_eq!(armed.disarm(), 0);
            }
        }
    };
}

suite!(n4);
suite!(n8);
