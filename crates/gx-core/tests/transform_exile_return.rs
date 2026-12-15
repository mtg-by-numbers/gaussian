//! End-to-end execution of `Dest::BattlefieldTransformed` (CR 712.11a, 714.4,
//! 400.7, 110.2a): invented transforming Sagas returning under ability
//! controller or card owner, and a non-DFC staying in exile under CR 712.11a.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_compile::routine::{Compiled, compile};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter as IrFilter, ObjRef as IrObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::library::{Chosen, Dest, Library};
use gx_log::log::FullRing;
use gx_prog::filter::Filter as PFilter;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{On, Spell, Trigger, seat as trig_seat, this as trig_this};
use gx_state::event::{Event, EventKind as K, facet};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, layout};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, PullCx, Source, ViewId, pull};
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;
type RunCtx<'a, 'b> = Ctx<'a, 'b, Full, FullRing, St, StoreRng>;

const SAGA_SUBTYPE: u16 = 7;
const SPIRIT_SUBTYPE: u16 = 12;
const SAGA_YOU: u16 = 101;
const SAGA_OWNER: u16 = 102;
const SAGA_NORMAL: u16 = 103;
const DECK: [u16; 20] = [1; 20];

static GAIN1: [ProgOp; 2] = [
    ProgOp::new(
        Opcode::GainLife,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2),
        OpCtx::Controller as u16,
        1,
        0,
    ),
    ProgOp::ZERO,
];

fn compile_ch3(controller: PlayerRef) -> Compiled {
    let in_exile = ObjSet::MovedWhere(0, Box::new(IrFilter::Zone(Zone::Exile)));
    let body = Body {
        effects: vec![
            Effect::Move(ObjSet::One(IrObjRef::Source), Destination::Exile),
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(in_exile),
                to: Dest::BattlefieldTransformed,
                tapped: false,
                controller,
            })),
        ],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).expect("exile + BattlefieldTransformed compiles")
}

struct Book {
    ch3_you: Compiled,
    ch3_owner: Compiled,
}

impl Book {
    fn new() -> Self {
        Self {
            ch3_you: compile_ch3(PlayerRef::You),
            ch3_owner: compile_ch3(PlayerRef::OwnerOf(IrObjRef::SourceCard)),
        }
    }

    fn chapter<'a>(
        &'a self,
        ops: &'a [ProgOp],
        consts: &'a [u32],
        regs: u8,
        rt: u16,
    ) -> Trigger<'a> {
        Trigger {
            on: On::Chapter,
            seat: trig_seat::ANY,
            this: trig_this::SOURCE,
            filter: PFilter::ANY,
            effect: Spell {
                ops,
                consts,
                regs,
                routine: rt,
                ..Spell::EMPTY
            },
        }
    }
}

fn is_saga(card: u16) -> bool {
    matches!(card, SAGA_YOU | SAGA_OWNER | SAGA_NORMAL)
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        let (types, power, toughness, keywords) = match (card, face) {
            (SAGA_YOU | SAGA_OWNER | SAGA_NORMAL, 0) => (ENCHANTMENT, 0, 0, 0),
            (SAGA_YOU | SAGA_OWNER, 1) => (ENCHANTMENT | CREATURE, 2, 3, kw::FLYING),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            keywords,
            name: u32::from(card) * 10 + u32::from(face) + 1,
            ..Face::default()
        }
    }

    fn layout(&self, card: u16) -> u8 {
        if matches!(card, SAGA_YOU | SAGA_OWNER) {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            triggers: true,
            ..Features::NONE
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        match (card, face) {
            (c, 0) if is_saga(c) => [SAGA_SUBTYPE, 0, 0, 0],
            (SAGA_YOU | SAGA_OWNER, 1) => [SPIRIT_SUBTYPE, 0, 0, 0],
            _ => [0; 4],
        }
    }

    fn has_sagas(&self) -> bool {
        true
    }

    fn saga_subtype(&self) -> u16 {
        SAGA_SUBTYPE
    }

    fn final_chapter(&self, card: u16, face: u8) -> u8 {
        u8::from(is_saga(card) && face == 0) * 3
    }

    fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8 {
        if is_saga(card) && face == 0 && i < 3 {
            i + 1
        } else {
            0
        }
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, face: u8) -> gx_prog::enter::Entry {
        if is_saga(card) && face == 0 {
            gx_prog::enter::Entry {
                counters: [(counter::LORE, 1), (0, 0)],
                ..gx_prog::enter::Entry::NONE
            }
        } else {
            gx_prog::enter::Entry::NONE
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        if face != 0 || !is_saga(card) {
            return None;
        }
        match i {
            0 => Some(self.chapter(&GAIN1, &[], 0, 301)),
            1 => Some(self.chapter(&GAIN1, &[], 0, 302)),
            2 if card == SAGA_YOU => {
                let c = &self.ch3_you;
                Some(self.chapter(&c.ops, &c.words, c.regs, 303))
            }
            2 => {
                let c = &self.ch3_owner;
                Some(self.chapter(&c.ops, &c.words, c.regs, 304))
            }
            _ => None,
        }
    }

    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        match r {
            301 => self.trigger(SAGA_YOU, 0, 0),
            302 => self.trigger(SAGA_YOU, 0, 1),
            303 => self.trigger(SAGA_YOU, 0, 2),
            304 => self.trigger(SAGA_OWNER, 0, 2),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: FullRing,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            log: FullRing::default(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut RunCtx<'_, '_>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        ))
    }

    fn adv(&mut self, pick: Option<(&Decision, u16)>) -> Outcome {
        let (mut src, book, x) = (StoreRng, &self.book, &mut *self.x);
        let mut env = Env::new(&mut src, book, x);
        let (g, d, log) = (&mut *self.g, &mut *self.d, &mut self.log);
        match pick {
            None => step::<Full, _, _, _>(g, d, log, &mut env),
            Some((dec, i)) => apply::<Full, _, _, _>(g, d, log, &mut env, dec.tag, i),
        }
        .unwrap()
    }

    fn create_in(&mut self, card: u16, owner: u8, controller: u8, z: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let dest = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, dest, Cause::Create)
                .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(owner);
        s.set_controller(controller);
        gx_state::event::EmitDerived::regions(&mut *self.d)
            .set_dirty_slot(usize::from(o.slot), facet::CONTROLLER);
        o
    }

    fn act_events(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        act::act::<Full, FullRing, St>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .unwrap();
    }

    fn lore(&self, slot: u16) -> u32 {
        let f = self.g.facts();
        gx_view::sba_cand::counters_in(f.counter_spill, &f.slots[usize::from(slot)], counter::LORE)
    }

    fn resolve_from(
        &mut self,
        first: Option<(&Decision, u16)>,
        want_stack: Option<u16>,
    ) -> Decision {
        let mut o = self.adv(first);
        let mut d = loop {
            let Outcome::Decision(dec) = o else {
                panic!("unexpected: {o:?}")
            };
            if dec.kind == DecisionKind::Priority {
                break dec;
            }
            o = self.adv(Some((&dec, 0)));
        };
        if let Some(n) = want_stack {
            assert_eq!(self.g.zones[usize::from(zone::stack(4))].len, n);
        }
        while self.g.zones[usize::from(zone::stack(4))].len > 0 {
            let Outcome::Decision(next) = self.adv(Some((&d, 0))) else {
                panic!("expected decision")
            };
            d = next;
        }
        d
    }
}

fn lore_row(o: ObjRef, n: u8) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(o.to_u32())
        .with_c(u32::from(counter::LORE) | (u32::from(n) << 8))
}

/// CR 712.11a, 714.4, 400.7: an invented transforming Saga's final chapter
/// exiles itself and returns transformed as a new object with back-face
/// characteristics active, zero lore counters, and zero heap allocations.
#[test]
fn transforming_saga_final_chapter_exiles_and_returns_transformed() {
    let mut w = World::new(11);
    let me = w.g.turn_plan.active;
    let saga = w.create_in(SAGA_YOU, me, me, zone::hand(usize::from(me)));

    let enter = Event::zone_move(
        0,
        saga.to_u32(),
        pack_dest(zone::battlefield(4), Pos::Top),
        Cause::Effect,
    )
    .with_seat(me);
    w.act_events(&[enter]);
    let orig_inc = w.g.slots[usize::from(saga.slot)].incarnation;
    assert_eq!(
        (w.g.slots[usize::from(saga.slot)].face, w.lore(saga.slot)),
        (0, 1)
    );

    let d = w.resolve_from(None, Some(1));

    let live = ObjRef {
        slot: saga.slot,
        incarnation: orig_inc,
    };
    w.act_events(&[lore_row(live, 2)]);
    assert_eq!(w.lore(saga.slot), 3);

    let armed = gx_alloc::check::arm();
    let _ = w.resolve_from(Some((&d, 0)), Some(2));
    assert_eq!(armed.disarm(), 0, "chapter III transform-return allocated");

    let sl = w.g.slots[usize::from(saga.slot)];
    assert_eq!(
        (sl.zone, sl.controller(), sl.face),
        (zone::battlefield(4), me, 1)
    );
    assert_ne!(sl.status & status::TRANSFORMED, 0);
    assert_ne!(sl.incarnation, orig_inc, "new object (CR 400.7)");
    assert_eq!(w.lore(saga.slot), 0, "lore counters cleared");

    pull(&*w.g, &mut *w.d, &w.book, &mut *w.x, ViewId::Chars).unwrap();
    let (v, si) = (w.d.view(), usize::from(saga.slot));
    let ch = chars::entry_at(v.chars, si);
    assert_eq!(chars::types(&ch), ENCHANTMENT | CREATURE);
    assert_eq!(
        (chars::power(&v, si), chars::toughness(&v, si)),
        (Some(2), Some(3))
    );
    assert_ne!(chars::keywords(&ch) & kw::FLYING, 0);
    assert_eq!(w.book.subtypes(sl.card, sl.face)[0], SPIRIT_SUBTYPE);
}

/// CR 110.2a, 712.11a: when another player controls a transforming Saga,
/// `Dest::BattlefieldTransformed` returns it under ability controller or owner.
#[test]
fn transforming_return_respects_owner_vs_controller() {
    for (card, expect_owner) in [(SAGA_YOU, false), (SAGA_OWNER, true)] {
        let mut w = World::new(22);
        let (owner, thief) = (w.g.turn_plan.active, (w.g.turn_plan.active + 1) % 4);
        let saga = w.create_in(card, owner, thief, zone::battlefield(4));
        let orig_inc = w.g.slots[usize::from(saga.slot)].incarnation;

        w.act_events(&[lore_row(saga, 3)]);
        let armed = gx_alloc::check::arm();
        let _ = w.resolve_from(None, None);
        assert_eq!(armed.disarm(), 0, "transform-return allocated");

        let sl = w.g.slots[usize::from(saga.slot)];
        let want = if expect_owner { owner } else { thief };
        assert_eq!(
            (sl.zone, sl.face, sl.controller()),
            (zone::battlefield(4), 1, want)
        );
        assert_ne!(sl.status & status::TRANSFORMED, 0);
        assert_ne!(sl.incarnation, orig_inc);
    }
}

/// CR 712.11a: a non-DFC instructed to return to the battlefield transformed
/// stays in exile (front face, not transformed), with zero heap allocations.
#[test]
fn non_dfc_stays_in_exile_when_returned_transformed() {
    let mut w = World::new(33);
    let me = w.g.turn_plan.active;
    let normal = w.create_in(SAGA_NORMAL, me, me, zone::battlefield(4));

    w.act_events(&[lore_row(normal, 3)]);
    let armed = gx_alloc::check::arm();
    let _ = w.resolve_from(None, None);
    assert_eq!(armed.disarm(), 0, "non-DFC transform-return allocated");

    let sl = w.g.slots[usize::from(normal.slot)];
    assert_eq!(
        (sl.zone, sl.face, sl.status & status::TRANSFORMED),
        (zone::exile(4), 0, 0)
    );
}
