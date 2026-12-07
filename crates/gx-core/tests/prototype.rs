//! Prototype card-frame layout (CR 719.2, 719.3a, 719.3b, 719.4, 400.7;
//! issue #845). Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::cast;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::event::emit::cast_as;
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, copy_val, layout};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const FOREST: u16 = 2;
const PROTO: u16 = 20;

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};

const DECK: [u16; 30] = [FILL; 30];
const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

struct Book {
    ret: [Instr; 2],
    add_g: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_g = [Instr::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        Self { ret, add_g }
    }

    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card != PROTO {
            return None;
        }
        let cost: Pips = match face {
            // Normal cost {7}
            0 => [0, 0, 0, 0, 0, 0, 0, 7],
            // Prototype cost {1}{G}
            1 => [0, 0, 0, 0, 1, 0, 0, 1],
            _ => return None,
        };
        Some(Spell {
            cost,
            ops: &self.ret,
            regs: 1,
            routine: 200 + u16::from(face),
            timing: Timing::Sorcery,
            ..Spell::EMPTY
        })
    }

    fn forest_mana(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add_g,
                consts: &KG,
                regs: 1,
                routine: 300,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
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
            // Face 0: normal colourless 7/5 artifact creature, MV 7.
            (PROTO, 0) => Face {
                types: ARTIFACT | CREATURE,
                colours: 0,
                power: 7,
                toughness: 5,
                mana_value: 7,
                name: 20,
                ..Face::default()
            },
            // Face 1: prototyped green 3/3 artifact creature, MV 2 (CR 719.2).
            (PROTO, 1) => Face {
                types: ARTIFACT | CREATURE,
                colours: 1 << 4,
                power: 3,
                toughness: 3,
                mana_value: 2,
                name: 20,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn layout(&self, card: u16) -> u8 {
        if card == PROTO {
            layout::PROTOTYPE
        } else {
            layout::NORMAL
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_of(card, face)
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        r.checked_sub(200)
            .and_then(|f| u8::try_from(f).ok())
            .and_then(|f| self.spell_of(PROTO, f))
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        matches!((card, face, i), (FOREST, 0, 0)).then(|| self.forest_mana())
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 300).then(|| self.forest_mana())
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

    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, u32::from(slot), pack_dest(z, Pos::Top), Cause::Create)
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

    fn chars_of(&mut self, slot: u16) -> gx_state::store::d06_layers::ChEntry {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        chars::get(&self.d.view(), usize::from(slot)).expect("chars entry")
    }
}

/// CR 719.2, 719.3a, 719.3b: casting a Prototype card as a prototype uses its
/// inset cost, colour, mana value, and P/T on both the stack and the
/// battlefield (and in its copiable values).
#[test]
fn prototype_cast_as_inset_uses_alt_cost_colour_and_pt_on_stack_and_battlefield() {
    let mut w = World::new(41);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let card = w.put(PROTO, seat, zone::hand(usize::from(seat)));
    for _ in 0..2 {
        w.put(FOREST, seat, zone::battlefield(4));
    }
    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
    });

    let proto_act = code(class::CAST, cast::operand(card.slot, 1, cast_as::PROTOTYPE));
    let normal_act = code(class::CAST, cast::operand(card.slot, 0, cast_as::NORMAL));
    assert!(
        w.legal(&main1).contains(&proto_act),
        "prototype cast ({{1}}{{G}}) should be legal with 2 Forests"
    );
    assert!(
        !w.legal(&main1).contains(&normal_act),
        "normal cast ({{7}}) should not be legal with only 2 Forests"
    );

    let on_stack = w.take(main1, proto_act);
    let sl = w.g.slots[usize::from(card.slot)];
    assert_eq!(sl.zone, zone::stack(4));
    assert_eq!(sl.face, 1);
    assert_eq!(sl.cast_as, cast_as::PROTOTYPE);
    let ch = w.chars_of(card.slot);
    assert_eq!((ch.power, ch.toughness, ch.mana_value), (3, 3, 2));
    assert_eq!(chars::colours(&ch), 1 << 4, "green from prototype cost");
    assert_eq!(copy_val::face(ch.copy), 1);

    let _after = w.resolve_stack(on_stack);
    let sl = w.g.slots[usize::from(card.slot)];
    assert_eq!(sl.zone, zone::battlefield(4));
    assert_eq!(sl.face, 1);
    assert_eq!(sl.cast_as, cast_as::PROTOTYPE);
    let ch = w.chars_of(card.slot);
    assert_eq!((ch.power, ch.toughness, ch.mana_value), (3, 3, 2));
    assert_eq!(chars::colours(&ch), 1 << 4);
    assert_eq!(copy_val::face(ch.copy), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 719.3a: casting a Prototype card normally uses its normal (front-face)
/// characteristics on both the stack and the battlefield.
#[test]
fn prototype_cast_normally_uses_front_face_characteristics() {
    let mut w = World::new(43);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let card = w.put(PROTO, seat, zone::hand(usize::from(seat)));
    for _ in 0..7 {
        w.put(FOREST, seat, zone::battlefield(4));
    }
    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
    });

    let normal_act = code(class::CAST, cast::operand(card.slot, 0, cast_as::NORMAL));
    let proto_act = code(class::CAST, cast::operand(card.slot, 1, cast_as::PROTOTYPE));
    assert!(w.legal(&main1).contains(&normal_act));
    assert!(w.legal(&main1).contains(&proto_act));

    let on_stack = w.take(main1, normal_act);
    let sl = w.g.slots[usize::from(card.slot)];
    assert_eq!(
        (sl.zone, sl.face, sl.cast_as),
        (zone::stack(4), 0, cast_as::NORMAL)
    );
    let ch = w.chars_of(card.slot);
    assert_eq!((ch.power, ch.toughness, ch.mana_value), (7, 5, 7));
    assert_eq!(chars::colours(&ch), 1 << 5, "colourless normal face");

    let _after = w.resolve_stack(on_stack);
    let sl = w.g.slots[usize::from(card.slot)];
    assert_eq!(
        (sl.zone, sl.face, sl.cast_as),
        (zone::battlefield(4), 0, cast_as::NORMAL)
    );
    let ch = w.chars_of(card.slot);
    assert_eq!((ch.power, ch.toughness, ch.mana_value), (7, 5, 7));
    assert_eq!(chars::colours(&ch), 1 << 5);
    assert_eq!(armed.disarm(), 0);
}

/// CR 719.4, 400.7: a prototyped permanent that is exiled and returned to the
/// battlefield enters as a new object with its normal characteristics.
#[test]
fn prototype_exiled_and_returned_enters_with_normal_characteristics() {
    let mut w = World::new(47);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let card = w.put(PROTO, seat, zone::hand(usize::from(seat)));
    for _ in 0..2 {
        w.put(FOREST, seat, zone::battlefield(4));
    }
    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
    });
    let proto_act = code(class::CAST, cast::operand(card.slot, 1, cast_as::PROTOTYPE));
    let on_stack = w.take(main1, proto_act);
    let _after = w.resolve_stack(on_stack);

    let on_bf = ObjRef {
        slot: card.slot,
        incarnation: w.g.slots[usize::from(card.slot)].incarnation,
    };
    let exiled = w.move_obj(on_bf, zone::exile(4));
    let sl = w.g.slots[usize::from(exiled.slot)];
    assert_eq!((sl.face, sl.cast_as), (0, cast_as::NORMAL));
    let ch = w.chars_of(exiled.slot);
    assert_eq!((ch.power, ch.toughness, ch.mana_value), (7, 5, 7));
    assert_eq!(chars::colours(&ch), 1 << 5);

    let returned = w.move_obj(exiled, zone::battlefield(4));
    let sl = w.g.slots[usize::from(returned.slot)];
    assert_eq!(
        (sl.zone, sl.face, sl.cast_as),
        (zone::battlefield(4), 0, cast_as::NORMAL)
    );
    let ch = w.chars_of(returned.slot);
    assert_eq!((ch.power, ch.toughness, ch.mana_value), (7, 5, 7));
    assert_eq!(chars::colours(&ch), 1 << 5);
    assert_eq!(armed.disarm(), 0);
}
