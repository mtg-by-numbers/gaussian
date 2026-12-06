//! Ward codes carry the whole cost: a compact form, else an index into the
//! program's ward table (CR 702.21a).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::trigger::keyword::{encode_ward, is_ward, ward_on_targets, ward_pips};
use gx_prog::filter::{self as pf, Atom, atom, cmp};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, PROTECTION_ARG, WARD_ARG, kw};
use gx_view::derive::Buffer;

const W: usize = 0;
const U: usize = 1;

struct Table;

fn cost(lanes: &[(usize, u8)]) -> Pips {
    let mut p = [0u8; 8];
    for &(i, n) in lanes {
        p[i] = n;
    }
    p
}

fn uu() -> Pips {
    cost(&[(U, 2)])
}

fn wu() -> Pips {
    cost(&[(W, 1), (U, 1)])
}

impl Program for Table {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn ward_costs(&self) -> &[Pips] {
        const T: [Pips; 2] = [[0, 2, 0, 0, 0, 0, 0, 0], [1, 1, 0, 0, 0, 0, 0, 0]];
        &T
    }
}

#[test]
fn every_representable_cost_round_trips() {
    let prog = Table;
    for c in [
        cost(&[(GENERIC, 2)]),
        cost(&[(U, 1)]),
        cost(&[(GENERIC, 2), (U, 1)]),
        cost(&[(GENERIC, 15)]),
        uu(),
        wu(),
    ] {
        let code = encode_ward(&prog, c).expect("representable");
        assert!(is_ward(code));
        assert_eq!(ward_pips(&prog, code), c);
    }
}

#[test]
fn a_cost_in_neither_form_is_refused() {
    let prog = Table;
    assert_eq!(encode_ward(&prog, cost(&[(GENERIC, 16)])), None);
    assert_eq!(encode_ward(&prog, cost(&[(U, 3)])), None);
    assert_eq!(
        encode_ward(&prog, cost(&[(W, 1), (U, 1), (GENERIC, 1)])),
        None
    );
}

const RED: u8 = 1 << 3;
const ELF: u16 = 1;

const PLAIN_CREATURE: u16 = 1;
const WARD2_CREATURE: u16 = 2;
const WARD3_CREATURE: u16 = 3;
const GRANT_WARD1: u16 = 10;
const GRANT_WARD2: u16 = 11;
const REMOVE_ALL_CREATURES: u16 = 12;
const REMOVE_WARD_CREATURES: u16 = 13;
const ROYAL_ROLE: u16 = 14;
const REMOVE_ALL_ENCHANTMENTS: u16 = 15;
const ELF_WARD1: u16 = 16;
const PROT_RED_AND_WARD1: u16 = 17;
const STACK_BOLT: u16 = 20;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_GRANT1: [Static; 1] = st(100);
const S_GRANT2: [Static; 1] = st(101);
const S_REM_ALL_CR: [Static; 1] = st(102);
const S_REM_WARD_CR: [Static; 1] = st(103);
const S_ROYAL: [Static; 1] = st(104);
const S_REM_ALL_ENCH: [Static; 1] = st(105);
const S_ELF_WARD1: [Static; 1] = st(106);
const S_PROT_WARD1: [Static; 1] = st(107);

struct WardProg {
    elf_filter: pf::Filter,
}

impl WardProg {
    fn new() -> Self {
        let mut f = pf::Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::SUBTYPE,
            cmp: cmp::EQ,
            value: ELF as i16,
            clauses: 0,
        };
        f.atoms_n = 1;
        Self {
            elf_filter: f.with_reads(),
        }
    }
}

impl Program for WardProg {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            PLAIN_CREATURE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            WARD2_CREATURE | WARD3_CREATURE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::WARD,
                ..Face::default()
            },
            ROYAL_ROLE => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                ..Face::default()
            },
            GRANT_WARD1
            | GRANT_WARD2
            | REMOVE_ALL_CREATURES
            | REMOVE_WARD_CREATURES
            | REMOVE_ALL_ENCHANTMENTS
            | ELF_WARD1
            | PROT_RED_AND_WARD1 => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn ward_cost(&self, card: u16, _: u8) -> Pips {
        match card {
            WARD2_CREATURE => cost(&[(GENERIC, 2)]),
            WARD3_CREATURE => cost(&[(GENERIC, 3)]),
            _ => [0; 8],
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            GRANT_WARD1 => &S_GRANT1,
            GRANT_WARD2 => &S_GRANT2,
            REMOVE_ALL_CREATURES => &S_REM_ALL_CR,
            REMOVE_WARD_CREATURES => &S_REM_WARD_CR,
            ROYAL_ROLE => &S_ROYAL,
            REMOVE_ALL_ENCHANTMENTS => &S_REM_ALL_ENCH,
            ELF_WARD1 => &S_ELF_WARD1,
            PROT_RED_AND_WARD1 => &S_PROT_WARD1,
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
        let other_enchantments = Filter {
            self_only: false,
            types_any: ENCHANTMENT,
            ctl: Rel::Any,
            other: true,
            attached: false,
        };
        Some(match routine {
            100 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::WARD | (1u64 << WARD_ARG),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: your_creatures,
            },
            101 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::WARD | (2u64 << WARD_ARG),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: your_creatures,
            },
            102 => Part {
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
            103 => Part {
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
            104 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::WARD | (1u64 << WARD_ARG),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::ATTACHED,
            },
            105 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: other_enchantments,
            },
            106 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::WARD | (1u64 << WARD_ARG),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: your_creatures,
            },
            107 => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::PROTECTION
                    | (u64::from(RED) << PROTECTION_ARG)
                    | kw::WARD
                    | (1u64 << WARD_ARG),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: your_creatures,
            },
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        (routine == 106 && part == 0).then_some(&self.elf_filter)
    }
}

struct WardWorld {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    prog: WardProg,
    next_slot: u32,
}

impl WardWorld {
    fn new() -> Self {
        Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            prog: WardProg::new(),
            next_slot: 0,
        }
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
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
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::Attach, b)
                .with_a(aura.to_u32())
                .with_b(host.to_u32());
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn trigger_ward_on(&mut self, target: ObjRef) -> Vec<Pips> {
        let slot = self.next_slot;
        self.next_slot += 1;
        let bolt = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::stack(4), Pos::Top);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(STACK_BOLT));
            let o = cx.emit_with(&ev, &[]).unwrap();
            let tw = Event::new(K::StackWord, b)
                .with_a(o.to_u32())
                .with_b(target.to_u32())
                .with_c(stack_word::c(stack_word::TARGETS, 0, 1));
            cx.emit_with(&tw, &[]).unwrap();
            ward_on_targets(cx, o, 1).unwrap();
            o
        });
        let _ = bolt;
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| {
                let ab = self.g.pending[i].ability;
                assert!(is_ward(ab), "expected ward trigger, got {ab:#x}");
                ward_pips(&self.prog, ab)
            })
            .collect()
    }
}

#[test]
fn layer6_timestamps_strip_earlier_ward_before_later_grant() {
    // Ward {1} (TS 1) -> RemoveAll (TS 2) -> Ward {2} (TS 3): only Ward {2}.
    let mut w = WardWorld::new();
    let cat = w.put_bf(PLAIN_CREATURE, 0);
    w.put_bf(GRANT_WARD1, 0);
    w.put_bf(REMOVE_ALL_CREATURES, 0);
    w.put_bf(GRANT_WARD2, 0);
    assert_eq!(w.trigger_ward_on(cat), vec![cost(&[(GENERIC, 2)])]);

    // Printed Ward {3} -> RemoveKeywords(WARD) (TS 1) -> Ward {1} (TS 2): only Ward {1}.
    let mut w2 = WardWorld::new();
    let warden = w2.put_bf(WARD3_CREATURE, 0);
    w2.put_bf(REMOVE_WARD_CREATURES, 0);
    w2.put_bf(GRANT_WARD1, 0);
    assert_eq!(w2.trigger_ward_on(warden), vec![cost(&[(GENERIC, 1)])]);
}

#[test]
fn role_ward_suppressed_by_later_remove_all_on_role_under_613_8a() {
    // CR 613.8a: a newer RemoveAll on the Role removes the Role's static before
    // it grants ward {1}, leaving a plain creature with no ward trigger and a
    // printed-ward creature with only its own printed ward {2}.
    let mut w = WardWorld::new();
    let cat = w.put_bf(PLAIN_CREATURE, 0);
    let role = w.put_bf(ROYAL_ROLE, 0);
    w.attach(role, cat);
    w.put_bf(REMOVE_ALL_ENCHANTMENTS, 0);
    assert_eq!(w.trigger_ward_on(cat), Vec::<Pips>::new());

    let mut w2 = WardWorld::new();
    let warden = w2.put_bf(WARD2_CREATURE, 0);
    let role2 = w2.put_bf(ROYAL_ROLE, 0);
    w2.attach(role2, warden);
    w2.put_bf(REMOVE_ALL_ENCHANTMENTS, 0);
    assert_eq!(w2.trigger_ward_on(warden), vec![cost(&[(GENERIC, 2)])]);
}

#[test]
fn part_filter_excludes_non_matching_permanent_with_printed_ward() {
    let mut w = WardWorld::new();
    let non_elf = w.put_bf(WARD2_CREATURE, 0);
    w.put_bf(ELF_WARD1, 0);
    assert_eq!(w.trigger_ward_on(non_elf), vec![cost(&[(GENERIC, 2)])]);
}

#[test]
fn protection_and_ward_in_same_add_keywords_do_not_collide() {
    let mut w = WardWorld::new();
    let cat = w.put_bf(PLAIN_CREATURE, 0);
    w.put_bf(PROT_RED_AND_WARD1, 0);
    let wards = w.trigger_ward_on(cat);
    let v = w.d.view();
    let e = chars::get(&v, usize::from(cat.slot)).expect("chars entry");
    assert_eq!(chars::protection(&e), RED);
    assert_eq!(wards, vec![cost(&[(GENERIC, 1)])]);
}
