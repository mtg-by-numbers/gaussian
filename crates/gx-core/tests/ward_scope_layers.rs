//! Ward replay scope (CR 613, 702.21a): a layer-6 static's program filter
//! reads the object as the layers stand at layer 6, before layer 7 (CR 613.1,
//! 613.4), and a static is only ever applied to battlefield objects
//! (CR 611.3a, 110.1; #1577, #1578).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::trigger::keyword::{is_ward, ward_on_targets, ward_pips};
use gx_prog::filter as pf;
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, zone_bit};
use gx_view::chars::kw;
use gx_view::derive::Buffer;

fn ward(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

const WARD2_CREATURE: u16 = 2;
/// Creature card with no printed keyword.
const PLAIN_CREATURE: u16 = 3;
/// Enchantment: creatures its controller controls with power 2 or less have
/// ward {1}.
const SMALL_GRANT: u16 = 10;
/// Enchantment: creatures its controller controls with power 3 or more have
/// ward {1}.
const BIG_GRANT: u16 = 11;
/// Enchantment: creatures get +2/+2 (layer 7c).
const PUMP: u16 = 12;
/// Creature card whose graveyard static makes creatures lose all abilities.
const GRAVE_STRIPPER: u16 = 13;
/// Enchantment: creatures its controller controls without flying have ward {2}.
const NO_FLY_WARD: u16 = 14;
/// Enchantment: creatures its controller controls have flying (layer 6).
const FLY_GRANT: u16 = 15;
const STACK_BOLT: u16 = 20;

const R_SMALL: u16 = 200;
const R_BIG: u16 = 201;
const R_PUMP: u16 = 202;
const R_STRIP: u16 = 203;
const R_NO_FLY: u16 = 204;
const R_FLY: u16 = 205;

const fn st(routine: u16, zones: u8) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones,
    }]
}

const S_SMALL: [Static; 1] = st(R_SMALL, 0);
const S_BIG: [Static; 1] = st(R_BIG, 0);
const S_PUMP: [Static; 1] = st(R_PUMP, 0);
const S_STRIP: [Static; 1] = st(R_STRIP, zone_bit::GRAVEYARD);
const S_NO_FLY: [Static; 1] = st(R_NO_FLY, 0);
const S_FLY: [Static; 1] = st(R_FLY, 0);

fn lacks(bit: u64) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.clauses[0] = pf::Clause {
        mask: u128::from(bit) << pf::sig::KEYWORDS,
        want: 0,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

fn power_is(cmp: u8, value: i16) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = pf::Atom {
        kind: pf::atom::POWER,
        cmp,
        value,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Book {
    small: pf::Filter,
    big: pf::Filter,
    no_fly: pf::Filter,
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            WARD2_CREATURE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::WARD,
                ..Face::default()
            },
            GRAVE_STRIPPER => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
            PLAIN_CREATURE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            SMALL_GRANT | BIG_GRANT | PUMP | NO_FLY_WARD | FLY_GRANT => Face {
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
            SMALL_GRANT => &S_SMALL,
            BIG_GRANT => &S_BIG,
            PUMP => &S_PUMP,
            GRAVE_STRIPPER => &S_STRIP,
            NO_FLY_WARD => &S_NO_FLY,
            FLY_GRANT => &S_FLY,
            _ => &[],
        }
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, _: u8) -> Option<&pf::Filter> {
        match routine {
            R_SMALL => Some(&self.small),
            R_BIG => Some(&self.big),
            R_NO_FLY => Some(&self.no_fly),
            _ => None,
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let creatures = |ctl| Filter {
            self_only: false,
            types_any: CREATURE,
            ctl,
            other: false,
            attached: false,
        };
        let part = |layer, op, arg, p, ctl| Part {
            ext: 0,
            layer,
            op,
            arg,
            p,
            t: p,
            from_regs: false,
            cda: false,
            filter: creatures(ctl),
        };
        let grant = kw::WARD | (1u64 << gx_view::chars::WARD_ARG);
        let grant2 = kw::WARD | (2u64 << gx_view::chars::WARD_ARG);
        Some(match routine {
            R_SMALL | R_BIG => part(layer::L6, Op::AddKeywords, grant, 0, Rel::You),
            R_PUMP => part(layer::L7C, Op::ModPt, 0, 2, Rel::Any),
            R_STRIP => part(layer::L6, Op::RemoveAll, 0, 0, Rel::Any),
            R_NO_FLY => part(layer::L6, Op::AddKeywords, grant2, 0, Rel::You),
            R_FLY => part(layer::L6, Op::AddKeywords, kw::FLYING, 0, Rel::You),
            _ => return None,
        })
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
            book: Book {
                small: power_is(pf::cmp::LE, 2),
                big: power_is(pf::cmp::GE, 3),
                no_fly: lacks(kw::FLYING),
            },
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

    fn put_yard(&mut self, card: u16, seat: u8) {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn has_ward(&mut self, target: ObjRef) -> bool {
        self.with(|cx| {
            cx.pull(gx_view::derive::ViewId::Chars).unwrap();
            let v = cx.d.view();
            let e = gx_view::chars::get(&v, usize::from(target.slot)).unwrap();
            gx_view::chars::has(&e, kw::WARD)
        })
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

/// CR 613.1, 613.4: layer 6 precedes layer 7, so a layer-6 filter on power
/// sees the object before a layer-7c +2/+2 (#1577). The 2/2 is still 2 power
/// at layer 6, so "power 2 or less" grants ward {1}.
#[test]
fn a_layer_six_power_filter_ignores_a_layer_seven_pump() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(SMALL_GRANT, 1);
    w.put_bf(PUMP, 1);
    assert_eq!(w.trigger_ward_on(cat, 0), vec![ward(2), ward(1)]);
}

/// CR 613.1, 613.4 (#1577): the converse; "power 3 or more" does not hold at
/// layer 6, so the pumped 4/4 gets no ward {1}.
#[test]
fn a_layer_six_power_filter_does_not_see_the_pump_grant() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(BIG_GRANT, 1);
    w.put_bf(PUMP, 1);
    assert_eq!(w.trigger_ward_on(cat, 0), vec![ward(2)]);
}

/// CR 611.3a, 613.1f, 613.7 (#1578): a graveyard static that strips creatures
/// reaches battlefield creatures only, never the graveyard card that holds it,
/// so it still applies. The printed ward goes, the later grant stays.
#[test]
fn a_graveyard_stripper_is_not_stripped_by_its_own_filter() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_yard(GRAVE_STRIPPER, 1);
    w.put_bf(SMALL_GRANT, 1);
    assert!(w.has_ward(cat), "the layer walk keeps the later grant");
    assert_eq!(w.trigger_ward_on(cat, 0), vec![ward(1)]);
}

/// CR 613.8a, 613.8b (M1K-1, was #1577): the "without flying" ward grant
/// depends on the later flying grant, since applying the flying grant changes
/// which creatures the ward grant reaches (both are layer 6, CR 613.1f). A
/// dependent effect applies after the one it depends on whatever the
/// timestamps (CR 613.8b, over 613.7), so the creature has flying when the
/// filter is read and gets no ward.
#[test]
fn a_layer_six_filter_waits_for_a_later_flying_grant() {
    let mut w = World::new();
    let cat = w.put_bf(PLAIN_CREATURE, 1);
    w.put_bf(NO_FLY_WARD, 1);
    w.put_bf(FLY_GRANT, 1);
    assert!(
        !w.has_ward(cat),
        "the filter waits for the flying grant, so no ward"
    );
    let none: Vec<Pips> = Vec::new();
    assert_eq!(w.trigger_ward_on(cat, 0), none);
}

/// CR 613.1f, 613.8a (#1577): the converse; the creature already has flying
/// when the "without flying" grant would apply, so it never does.
#[test]
fn a_layer_six_filter_sees_an_earlier_flying_grant() {
    let mut w = World::new();
    let cat = w.put_bf(PLAIN_CREATURE, 1);
    w.put_bf(FLY_GRANT, 1);
    w.put_bf(NO_FLY_WARD, 1);
    assert!(!w.has_ward(cat), "flying is already there, so no ward");
    let none: Vec<Pips> = Vec::new();
    assert_eq!(w.trigger_ward_on(cat, 0), none);
}
