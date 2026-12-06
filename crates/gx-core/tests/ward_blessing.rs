//! A Ward replay against a `CITYS_BLESSING` static (CR 702.21a, 702.131c):
//! the static functions only while its Layer-2 controller holds the city's
//! blessing, so a dormant one neither grants nor strips a ward (#1375 item 20).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::trigger::keyword::{is_ward, ward_on_targets, ward_pips};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K, designation};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond};
use gx_view::chars::kw;

fn ward(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

const PLAIN: u16 = 1;
const WARD2_CREATURE: u16 = 2;
/// Enchantment: while its controller holds the city's blessing, creatures
/// that player controls have ward {1} (CR 702.131c, 702.21a).
const BLESSED_GRANT1: u16 = 10;
/// Enchantment: while its controller holds the city's blessing, creatures
/// lose all abilities (CR 702.131c, 613.1f).
const BLESSED_REMOVE_ALL: u16 = 11;
/// Enchantment: while its controller holds the city's blessing, creatures
/// lose ward (CR 702.131c, 613.1f).
const BLESSED_REMOVE_WARD: u16 = 12;
const STACK_BOLT: u16 = 20;

const R_GRANT1: u16 = 200;
const R_REMOVE_ALL: u16 = 201;
const R_REMOVE_WARD: u16 = 202;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_GRANT1: [Static; 1] = st(R_GRANT1);
const S_REMOVE_ALL: [Static; 1] = st(R_REMOVE_ALL);
const S_REMOVE_WARD: [Static; 1] = st(R_REMOVE_WARD);

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            PLAIN => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            WARD2_CREATURE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::WARD,
                ..Face::default()
            },
            BLESSED_GRANT1 | BLESSED_REMOVE_ALL | BLESSED_REMOVE_WARD => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn ward_cost(&self, card: u16, _: u8) -> Pips {
        if card == WARD2_CREATURE {
            ward(2)
        } else {
            [0; 8]
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            BLESSED_GRANT1 => &S_GRANT1,
            BLESSED_REMOVE_ALL => &S_REMOVE_ALL,
            BLESSED_REMOVE_WARD => &S_REMOVE_WARD,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let your_creatures = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::You,
            other: false,
            attached: false,
        };
        let all_creatures = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::Any,
            other: false,
            attached: false,
        };
        Some(match routine {
            R_GRANT1 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::WARD | (1u64 << gx_view::chars::WARD_ARG),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: your_creatures,
            },
            R_REMOVE_ALL => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: all_creatures,
            },
            R_REMOVE_WARD => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveKeywords,
                arg: kw::WARD,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: all_creatures,
            },
            _ => return None,
        })
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, _: u8, i: u8) -> u8 {
        match card {
            BLESSED_GRANT1 | BLESSED_REMOVE_ALL | BLESSED_REMOVE_WARD if i == 0 => {
                static_cond::CITYS_BLESSING
            }
            _ => static_cond::NONE,
        }
    }
}

struct World {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book,
            next_slot: 0,
        }
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<NoJournal, (), n4::Store, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        f(&mut cx)
    }

    fn put_bf(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn bless(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::Designate, b)
                .with_seat(seat)
                .with_c(u32::from(designation::CITYS_BLESSING));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    /// Pends Ward triggers for `target` as `caster`'s targeting spell, and
    /// returns each trigger's cost, in order.
    fn trigger_ward_on(&mut self, target: ObjRef, caster: u8) -> Vec<Pips> {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::stack(4), Pos::Top);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(STACK_BOLT));
            let o = cx.emit_with(&ev, &[]).unwrap();
            let tw = Event::new(K::StackWord, b)
                .with_a(o.to_u32())
                .with_b(target.to_u32())
                .with_c(stack_word::c(stack_word::TARGETS, 0, 1));
            cx.emit_with(&tw, &[]).unwrap();
            ward_on_targets(cx, o, caster).unwrap();
        });
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| {
                let ab = self.g.pending[i].ability;
                assert!(is_ward(ab), "expected ward trigger, got {ab:#x}");
                ward_pips(&self.book, ab)
            })
            .collect()
    }
}

/// CR 702.131c, 702.21a (#1375 item 20): a `CITYS_BLESSING` grant whose
/// controller lacks the blessing does not add a second ward trigger. On
/// `origin/main` the replay ignored `reserve` and granted ward {1} too.
#[test]
fn an_unblessed_controller_gets_no_blessing_ward() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(BLESSED_GRANT1, 1);
    assert_eq!(w.trigger_ward_on(cat, 0), vec![ward(2)]);
}

/// CR 702.131c, 613.1f (#1375 item 20): a dormant `CITYS_BLESSING` removal
/// does not strip the printed ward. On `origin/main` the replay ran the
/// removal anyway and no trigger was pended.
#[test]
fn a_dormant_blessing_removal_keeps_the_printed_ward() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(BLESSED_REMOVE_ALL, 1);
    assert_eq!(w.trigger_ward_on(cat, 0), vec![ward(2)]);

    let mut w2 = World::new();
    let warden = w2.put_bf(WARD2_CREATURE, 1);
    w2.put_bf(BLESSED_REMOVE_WARD, 1);
    assert_eq!(w2.trigger_ward_on(warden, 0), vec![ward(2)]);
}

/// CR 702.131c, 702.21a: guard — a blessed controller's grant does apply.
#[test]
fn a_blessed_controller_gets_the_blessing_ward() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(BLESSED_GRANT1, 1);
    w.bless(1);
    assert_eq!(w.trigger_ward_on(cat, 0), vec![ward(2), ward(1)]);
}

/// CR 702.131c, 613.1f: guard — a blessed controller's removal does apply.
#[test]
fn a_blessed_controller_loses_the_ward_to_the_blessing_removal() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(BLESSED_REMOVE_ALL, 1);
    w.bless(1);
    assert_eq!(w.trigger_ward_on(cat, 0), Vec::<Pips>::new());
}
