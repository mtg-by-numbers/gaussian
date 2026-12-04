//! Class card-frame layout (CR 717.1, 717.2a, 717.2b, 717.2d, 717.3, 400.7;
//! issue #845). Every engine call runs armed with zero allocations.

gx_alloc::install!();
#[path = "class_layout/level_trigger.rs"]
mod level_trigger;

use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, On, Spell, Timing, Trigger};
use gx_state::event::emit::{class_level, face_change};
use gx_state::event::{Event, EventKind as K, close_mark, emit, mana, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, layout, zone_bit};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const FOREST: u16 = 2;
const BEAR: u16 = 10;
const CLASS_CARD: u16 = 20;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};

const DECK: [u16; 30] = [FILL; 30];
const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

// Static routine ids for the 3 Class levels.
const RT_ST_L1: u16 = 100;
const RT_ST_L2: u16 = 101;
const RT_ST_L3: u16 = 102;

// Activated ability routine ids:
//   CLASS_CARD index 0: level 1 ability ({0}: gain 1 life)
//   CLASS_CARD index 1: Level 2 bar ({1}: Level 2)
//   CLASS_CARD index 2: level 2 ability ({0}: gain 2 life)
//   CLASS_CARD index 3: Level 3 bar ({2}: Level 3)
//   FOREST index 0: {T}: add {G}
const RT_AB_L1: u16 = 200;
const RT_BAR_L2: u16 = 201;
const RT_AB_L2: u16 = 202;
const RT_BAR_L3: u16 = 203;
const RT_FOREST: u16 = 210;

// Trigger routine ids on CLASS_CARD:
//   index 0: level 1 upkeep trigger (gain 1 life)
//   index 1: level 3 upkeep trigger (gain 3 life)
const RT_TR_L1: u16 = 300;
const RT_TR_L3: u16 = 301;
const RT_CL_L2: u16 = 302; // "becomes level 2" (gain 2); L3 is gain 3
const RT_CL_L3: u16 = 303;

const STATICS: [Static; 3] = [
    Static {
        routine: RT_ST_L1,
        parts: 1,
        zones: zone_bit::BATTLEFIELD,
    },
    Static {
        routine: RT_ST_L2,
        parts: 1,
        zones: zone_bit::BATTLEFIELD,
    },
    Static {
        routine: RT_ST_L3,
        parts: 1,
        zones: zone_bit::BATTLEFIELD,
    },
];

struct Book {
    ret: [Instr; 2],
    add_g: [Instr; 3],
    gain1: [Instr; 3],
    gain2: [Instr; 3],
    gain3: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_g = [Instr::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        let mut gain1 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let mut gain2 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #2\nRET", &mut gain2).unwrap();
        let mut gain3 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #3\nRET", &mut gain3).unwrap();
        Self {
            ret,
            add_g,
            gain1,
            gain2,
            gain3,
        }
    }

    fn forest_mana(&self) -> Ability<'_> {
        Ability {
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add_g,
                consts: &KG,
                regs: 1,
                routine: RT_FOREST,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }

    fn ab(&self, i: u8) -> Option<Ability<'_>> {
        Some(match i {
            0 => Ability {
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.gain1,
                    regs: 1,
                    routine: RT_AB_L1,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            },
            1 => Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.ret,
                    regs: 1,
                    routine: RT_BAR_L2,
                    timing: Timing::Sorcery,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            },
            2 => Ability {
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.gain2,
                    regs: 1,
                    routine: RT_AB_L2,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            },
            3 => Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 2],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.ret,
                    regs: 1,
                    routine: RT_BAR_L3,
                    timing: Timing::Sorcery,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            },
            _ => return None,
        })
    }

    fn tr(&self, i: u8) -> Option<Trigger<'_>> {
        match i {
            0 => Some(Trigger {
                on: On::Step(id::UPKEEP),
                seat: gx_prog::spell::seat::YOU,
                this: 0,
                filter: gx_prog::filter::Filter::ANY,
                effect: Spell {
                    ops: &self.gain1,
                    regs: 1,
                    routine: RT_TR_L1,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
            }),
            1 => Some(Trigger {
                on: On::Step(id::UPKEEP),
                seat: gx_prog::spell::seat::YOU,
                this: 0,
                filter: gx_prog::filter::Filter::ANY,
                effect: Spell {
                    ops: &self.gain3,
                    regs: 1,
                    routine: RT_TR_L3,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
            }),
            2 | 3 => Some(Trigger {
                on: On::ClassLevel,
                seat: gx_prog::spell::seat::ANY,
                this: gx_prog::spell::this::SOURCE,
                filter: gx_prog::filter::Filter::ANY,
                effect: Spell {
                    ops: if i == 2 { &self.gain2 } else { &self.gain3 },
                    regs: 1,
                    routine: RT_CL_L2 + u16::from(i - 2),
                    ..Spell::EMPTY
                },
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (FOREST, 0) => Face {
                types: LAND,
                name: 2,
                ..Face::default()
            },
            (BEAR, 0) => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 10,
                ..Face::default()
            },
            (CLASS_CARD, 0) => Face {
                types: ENCHANTMENT,
                name: 20,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == CLASS_CARD && face == 0 {
            &STATICS
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let your_creatures = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::You,
            other: false,
            attached: false,
        };
        let (p, t) = match routine {
            RT_ST_L1 => (1, 0),
            RT_ST_L2 => (0, 2),
            RT_ST_L3 => (2, 2),
            _ => return None,
        };
        Some(Part {
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p,
            t,
            from_regs: false,
            cda: false,
            filter: your_creatures,
        })
    }

    fn layout(&self, card: u16) -> u8 {
        if card == CLASS_CARD {
            layout::CLASS
        } else {
            layout::NORMAL
        }
    }

    fn has_faces(&self) -> bool {
        true
    }

    fn has_triggers(&self) -> bool {
        true
    }

    fn has_class_levels(&self) -> bool {
        true
    }

    fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == CLASS_CARD && face == 0 {
            match i {
                0 => 1,
                1 => 2,
                2 => 3,
                _ => 0,
            }
        } else {
            0
        }
    }

    fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == CLASS_CARD && face == 0 {
            match i {
                0 => 1,
                1 => 3,
                2 => 2,
                3 => 3,
                _ => 0,
            }
        } else {
            0
        }
    }

    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        match routine {
            RT_AB_L1 => (1, 0),
            RT_BAR_L2 => (0, 2),
            RT_AB_L2 => (2, 0),
            RT_BAR_L3 => (0, 3),
            _ => (0, 0),
        }
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, face) {
            (CLASS_CARD, 0) => self.ab(i),
            (FOREST, 0) if i == 0 => Some(self.forest_mana()),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            RT_AB_L1 => self.ab(0),
            RT_BAR_L2 => self.ab(1),
            RT_AB_L2 => self.ab(2),
            RT_BAR_L3 => self.ab(3),
            RT_FOREST => Some(self.forest_mana()),
            _ => None,
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        if card == CLASS_CARD && face == 0 {
            self.tr(i)
        } else {
            None
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_TR_L1 => self.tr(0),
            RT_TR_L3 => self.tr(1),
            RT_CL_L2 => self.tr(2),
            RT_CL_L3 => self.tr(3),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new();
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, book }
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(
            b,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn move_obj(&mut self, obj: ObjRef, to: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, obj.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn legal(&self, dec: &Decision) -> &[u32] {
        &self.x.legal[..usize::from(dec.count)]
    }

    fn drive_to(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach stop condition");
    }

    fn take(&mut self, dec: Decision, action: u32) -> Decision {
        let idx = self
            .legal(&dec)
            .iter()
            .position(|&a| a == action)
            .expect("action must be legal") as u16;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let Outcome::Decision(next) =
            apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, idx)
                .unwrap()
        else {
            panic!("expected decision");
        };
        next
    }

    fn resolve_stack(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..64 {
            let stack_len = zone::segment(
                &self.g.order,
                &self.g.zones,
                &n4::ZONE_HEADER_IDX,
                zone::stack(4),
            )
            .len();
            if stack_len == 0 && dec.kind == DecisionKind::Priority {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            let Outcome::Decision(next) = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .unwrap() else {
                panic!("expected decision");
            };
            dec = next;
        }
        panic!("stack did not resolve");
    }

    fn pt(&mut self, slot: u16) -> (i16, i16) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        let e = chars::get(&self.d.view(), usize::from(slot)).expect("chars entry");
        (e.power, e.toughness)
    }

    fn trig_count(&mut self, slot: u16) -> usize {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::TrigIndex)
            .unwrap();
        let ti = gx_view::trig_index::read(&*self.d).unwrap();
        let mut n = 0;
        let mut cur = ti.by_object(usize::from(slot));
        while cur != gx_view::trig_index::NIL {
            n += 1;
            cur = ti.next(usize::from(cur));
        }
        n
    }
}

#[test]
fn class_levels_gate_statics_triggers_abilities_and_bars() {
    let mut w = World::new(0xC1A5_5717);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;

    let bear = w.put_bf(BEAR, seat);
    let cls = w.put_bf(CLASS_CARD, seat);
    for _ in 0..4 {
        w.put_bf(FOREST, seat);
    }
    let dec = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
    });

    // Enters at level 1 (CR 717.2d): only level 1 static (+1/+0) and trigger active.
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 1);
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_count(cls.slot), 1);
    let ts_before = w.g.slots[usize::from(cls.slot)].timestamp;

    let ab_l1 = code(class::ACTIVATE, activate::operand(cls.slot, 0));
    let bar_l2 = code(class::ACTIVATE, activate::operand(cls.slot, 1));
    let ab_l2 = code(class::ACTIVATE, activate::operand(cls.slot, 2));
    let bar_l3 = code(class::ACTIVATE, activate::operand(cls.slot, 3));
    {
        let acts = w.legal(&dec);
        assert!(acts.contains(&ab_l1), "level 1 ability active");
        assert!(acts.contains(&bar_l2), "Level 2 bar active at level 1");
        assert!(!acts.contains(&ab_l2), "level 2 ability gated at level 1");
        assert!(!acts.contains(&bar_l3), "Level 3 bar gated at level 1");
    }

    // Put level 1 ability on stack: Level 2 bar is sorcery-only (CR 717.2a).
    let dec_stack = w.take(dec, ab_l1);
    assert!(
        !w.legal(&dec_stack).contains(&bar_l2),
        "Level 2 bar must not activate with non-empty stack"
    );
    let dec = w.resolve_stack(dec_stack);

    // Activate and resolve Level 2 bar (CR 717.2a).
    let dec = w.take(dec, bar_l2);
    let dec = w.resolve_stack(dec);

    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 2);
    assert_eq!(
        w.g.slots[usize::from(cls.slot)].timestamp,
        ts_before,
        "gaining a Class level preserves timestamp (CR 613.7a)"
    );
    // Level 1 (+1/+0) + Level 2 (+0/+2) = 3/4.
    assert_eq!(w.pt(bear.slot), (3, 4));
    assert_eq!(w.trig_count(cls.slot), 2);

    {
        let acts2 = w.legal(&dec);
        assert!(
            acts2.contains(&ab_l1),
            "level 1 ability stays active (CR 717.3)"
        );
        assert!(!acts2.contains(&bar_l2), "Level 2 bar inactive at level 2");
        assert!(acts2.contains(&ab_l2), "level 2 ability unlocked");
        assert!(acts2.contains(&bar_l3), "Level 3 bar active at level 2");
    }

    // Activate and resolve Level 3 bar.
    let dec = w.take(dec, bar_l3);
    let dec = w.resolve_stack(dec);

    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 3);
    // Level 1 (+1/+0) + Level 2 (+0/+2) + Level 3 (+2/+2) = 5/6.
    assert_eq!(w.pt(bear.slot), (5, 6));
    assert_eq!(w.trig_count(cls.slot), 4);

    let acts3 = w.legal(&dec);
    assert!(acts3.contains(&ab_l1));
    assert!(acts3.contains(&ab_l2));
    assert!(!acts3.contains(&bar_l2));
    assert!(!acts3.contains(&bar_l3));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn class_level_rollback_is_byte_equal() {
    let mut w = World::new(0xC1A5_5718);
    let bear = w.put_bf(BEAR, 0);
    let cls = w.put_bf(CLASS_CARD, 0);
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_count(cls.slot), 1);

    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();

    let mark = open_mark::<J, (), St>(&mut *w.g, &()).unwrap();
    let b = w.g.header.batch_next;
    let ev = Event::new(K::SetFace, b)
        .with_a(cls.to_u32())
        .with_c(3)
        .with_cause(face_change::CLASS_LEVEL);
    emit::<J, (), St>(&mut *w.g, &mut *w.d, &mut (), &ev, &[]).unwrap();
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 3);
    assert_eq!(w.pt(bear.slot), (5, 6));
    assert_eq!(w.trig_count(cls.slot), 4);

    let mut scratch_ev = [Event::ZERO; 4];
    let scratch_w = [0u16; 8];
    rollback::<J, (), St>(
        &mut *w.g,
        &mut *w.d,
        &mut (),
        mark,
        &mut scratch_ev,
        &scratch_w,
    )
    .unwrap();
    assert!(*w.g == *snap, "store must be byte-equal after rollback");
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 1);
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_count(cls.slot), 1);
    let _ = close_mark::<St>(&mut *w.g, mark);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn class_level_resets_on_zone_change_and_is_not_copiable() {
    let mut w = World::new(0xC1A5_5719);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;

    let bear = w.put_bf(BEAR, seat);
    let cls = w.put_bf(CLASS_CARD, seat);
    for _ in 0..4 {
        w.put_bf(FOREST, seat);
    }
    let dec = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
    });

    // Raise original to level 3.
    let bar_l2 = code(class::ACTIVATE, activate::operand(cls.slot, 1));
    let bar_l3 = code(class::ACTIVATE, activate::operand(cls.slot, 3));
    let dec = w.take(dec, bar_l2);
    let dec = w.resolve_stack(dec);
    let dec = w.take(dec, bar_l3);
    let _dec = w.resolve_stack(dec);
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 3);
    assert_eq!(w.pt(bear.slot), (5, 6));

    // A second permanent copying CLASS_CARD enters at level 1 (CR 717.2b).
    let copy = w.put_bf(CLASS_CARD, seat);
    w.put_bf(FOREST, seat);
    assert_eq!(class_level(w.g.slots[usize::from(copy.slot)].ctl_base), 1);
    // Original gives +3/+4, copy at level 1 gives +1/+0 -> bear is 6/6.
    assert_eq!(w.pt(bear.slot), (6, 6));

    let dec = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN2
    });
    assert!(
        w.legal(&dec)
            .contains(&code(class::ACTIVATE, activate::operand(copy.slot, 1))),
        "copy's Level 2 bar should be activatable at level 1"
    );
    assert!(
        !w.legal(&dec)
            .contains(&code(class::ACTIVATE, activate::operand(copy.slot, 2)))
    );

    // Move original to graveyard and back to battlefield: level resets to 1 (CR 400.7, 717.2b).
    let gy_ref = w.move_obj(cls, zone::graveyard(usize::from(seat)));
    let returned = w.move_obj(gy_ref, zone::battlefield(4));
    assert_eq!(
        class_level(w.g.slots[usize::from(returned.slot)].ctl_base),
        1
    );
    // Two level-1 Classes give +1/+0 each -> bear is 4/2.
    assert_eq!(w.pt(bear.slot), (4, 2));
    assert_eq!(armed.disarm(), 0);
}
