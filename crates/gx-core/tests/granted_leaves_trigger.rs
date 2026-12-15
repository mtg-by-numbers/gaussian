//! A GRANTED leaves-the-battlefield trigger matches through look-back (CR 603.10a,
//! 603.6c, 603.3a, 113.10, 113.7, 700.4): an Aura's layer-6 grant of "when this
//! creature dies / leaves the battlefield, its controller gains 1 life" pends
//! when the creature leaves, under the creature's controller as it last existed,
//! and resolving it pays that controller, never the Aura's.
//!
//! Test-only proof for lifting the `engine:granted leaves trigger` refusal.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter as PartFilter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const VOLE: u16 = 10; // 2/2 creature, no printed triggered ability
const AURA_DIE: u16 = 20; // Aura: the enchanted creature has the dies trigger
const AURA_LEAVE: u16 = 21; // Aura: the enchanted creature has the leaves trigger

/// The granted "dies" routine: its controller gains 1 life.
const RT_DIE: u16 = 230;
/// The granted "leaves the battlefield" routine: its controller gains 1 life.
const RT_LEAVE: u16 = 231;
/// The Auras' static routines.
const R_GRANT_DIE: u16 = 40;
const R_GRANT_LEAVE: u16 = 41;

const DECK: [u16; 30] = [FILL; 30];

struct Book {
    gain1: [Instr; 2],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Instr::ZERO; 2];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).expect("gain1");
        Self { gain1 }
    }

    /// A granted trigger on `on` with the `SOURCE` subject: the leaving creature.
    fn granted(&self, on: On, routine: u16) -> Trigger<'_> {
        Trigger {
            on,
            seat: seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.gain1,
                routine,
                regs: 0,
                ..Spell::EMPTY
            },
        }
    }
}

const S_DIE: [Static; 1] = [Static {
    routine: R_GRANT_DIE,
    parts: 1,
    zones: 0,
}];
const S_LEAVE: [Static; 1] = [Static {
    routine: R_GRANT_LEAVE,
    parts: 1,
    zones: 0,
}];

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            VOLE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            AURA_DIE | AURA_LEAVE => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            AURA_DIE => &S_DIE,
            AURA_LEAVE => &S_LEAVE,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let arg = match (routine, i) {
            (R_GRANT_DIE, 0) => RT_DIE,
            (R_GRANT_LEAVE, 0) => RT_LEAVE,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::GrantTrigger,
            arg: u64::from(arg),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: PartFilter::ATTACHED,
        })
    }

    /// The granted routines, never the Auras' own `trigger` rows: the granting
    /// card does not fire them (CR 603.3a).
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_DIE => Some(self.granted(On::Die, RT_DIE)),
            RT_LEAVE => Some(self.granted(On::Leave, RT_LEAVE)),
            _ => None,
        }
    }

    fn trigger(&self, _card: u16, _face: u8, _i: u8) -> Option<Trigger<'_>> {
        None
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
}

struct World<'a, J, L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: &'a Book,
    _j: core::marker::PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let d = Box::new(Dv::ZERO);
        let x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let book_static = book;
        let mut src = StoreRng;
        let mut w = World {
            g,
            d,
            x,
            log,
            book,
            _j: core::marker::PhantomData,
        };
        {
            let mut env = Env::new(&mut src, book_static, &mut *w.x);
            let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .expect("start");
        }
        w
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            tag,
            0,
        )
        .expect("apply")
        {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    fn main1(&mut self) -> u8 {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                return self.g.turn_plan.active;
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<J, L, St>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut pcx,
            evs,
            &[],
            &[],
        )
        .expect("act");
    }

    /// An Aura created in one batch with its host row: it enters attached (CR 303.4f).
    fn spawn_attached(&mut self, owner: u8, card: u16, host: ObjRef) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let made = ObjRef {
            slot: slot as u16,
            incarnation: zone::next_incarnation(self.g.slots[slot].incarnation),
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | (u32::from(owner) << 24));
        let at = Event::new(K::Attach, 0)
            .with_a(made.to_u32())
            .with_b(host.to_u32());
        self.act_evs(&[ev, at]);
        made
    }

    fn spawn(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = u32::from(card) | (u32::from(owner) << 24);
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(b);
        self.act_evs(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    /// Move `o` to the zone `to` with `cause`.
    fn send(&mut self, o: ObjRef, to: u8, cause: Cause) {
        self.act_evs(&[Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(to, Pos::Top),
            cause,
        )]);
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn put_pending_on_stack(&mut self) -> Decision {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        while self.pending_count() > 0 {
            d = self.apply_zero(d.tag);
        }
        d
    }

    fn drain_stack(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..32 {
            dec = self.apply_zero(dec.tag);
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return dec;
            }
        }
        panic!("stack did not drain");
    }
}

/// Resolve the one pending trigger; seat `who` gained 1 life, no one else did.
fn resolve_and_check(w: &mut World<'_, NoJournal, ()>, who: usize) {
    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1, "the granted trigger is on the stack");
    let _ = w.drain_stack(dec);
    for s in 0..4 {
        let want = if s == who { 41 } else { 40 };
        assert_eq!(w.g.seats[s].life, want, "seat {s} life");
    }
}

/// CR 603.10a, 603.3a, 700.4, 113.10: the enchanted creature (seat 1's) dies
/// under seat 0's Aura; the granted "dies" trigger pends once, under the
/// creature's controller (seat 1), and resolving it pays seat 1, not seat 0.
#[test]
fn a_granted_dies_trigger_pends_under_the_creatures_controller() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(21, &book, ());
    let _ = w.main1();
    let vole = w.spawn(1, VOLE);
    let _aura = w.spawn_attached(0, AURA_DIE, vole);
    assert_eq!(w.pending_count(), 0);
    w.send(vole, zone::graveyard(1), Cause::Destroy);
    assert_eq!(w.pending_count(), 1, "exactly one granted dies trigger");
    resolve_and_check(&mut w, 1);
}

/// CR 603.10a, 603.6c, 113.10: a granted "leaves the battlefield" trigger
/// pends when the creature is exiled, under its controller (seat 1).
#[test]
fn a_granted_leaves_trigger_pends_when_the_creature_is_exiled() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(22, &book, ());
    let _ = w.main1();
    let vole = w.spawn(1, VOLE);
    let _aura = w.spawn_attached(0, AURA_LEAVE, vole);
    w.send(vole, zone::exile(n4::N), Cause::Exile);
    assert_eq!(w.pending_count(), 1, "exactly one granted leaves trigger");
    resolve_and_check(&mut w, 1);
}

/// Guard (CR 113.10): with no grant the same creature dying pends nothing.
#[test]
fn without_the_grant_nothing_pends() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(23, &book, ());
    let _ = w.main1();
    let vole = w.spawn(1, VOLE);
    w.send(vole, zone::graveyard(1), Cause::Destroy);
    assert_eq!(w.pending_count(), 0);
}
