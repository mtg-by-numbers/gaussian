//! A layer-6 granted triggered ability (CR 113.10, 613.1f, 603.3a): declaring
//! the enchanted creature an attacker pends the granted routine under the
//! **creature's** controller, and resolving it spends that controller's life,
//! not the granting Aura's.
//!
//! Red first: `Op::GrantTrigger` and the `chars` pool rewrite did not exist
//! before the change this guards, so this file failed to compile rather than
//! to assert; nothing here passed on the commit before it.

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
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter as PartFilter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const VOLE: u16 = 10; // 2/2 creature, no printed triggered ability
const AURA: u16 = 20; // Aura: the enchanted creature has routine 230's trigger

/// The granted triggered ability's effect routine: its controller loses 2 life.
const RT_ATTACK: u16 = 230;
/// The Aura's static routine.
const R_GRANT: u16 = 40;

const DECK: [u16; 30] = [FILL; 30];

struct Book {
    lose2: [Instr; 2],
}

impl Book {
    fn new() -> Self {
        let mut lose2 = [Instr::ZERO; 2];
        assemble("LOSE_LIFE ctx.controller, #2\nRET", &mut lose2).expect("lose2");
        Self { lose2 }
    }

    /// The granted trigger: "whenever this creature attacks, its controller
    /// loses 2 life" — `SELF` subject, so it is the attacking creature's.
    fn attack_trigger(&self) -> Trigger<'_> {
        Trigger {
            on: On::Attacks,
            seat: seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.lose2,
                routine: RT_ATTACK,
                regs: 0,
                ..Spell::EMPTY
            },
        }
    }
}

const S_GRANT: [Static; 1] = [Static {
    routine: R_GRANT,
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
            AURA => Face {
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
        if card == AURA { &S_GRANT } else { &[] }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        match (routine, i) {
            (R_GRANT, 0) => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::GrantTrigger,
                arg: u64::from(RT_ATTACK),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: PartFilter::ATTACHED,
            }),
            _ => None,
        }
    }

    /// The granted routine, and never the Aura's own `trigger` rows: the
    /// granting card does not fire it (CR 603.3a).
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT_ATTACK).then(|| self.attack_trigger())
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

    fn attack(&mut self, attacker: ObjRef, defender: u8) {
        self.act_evs(&[Event::new(K::DeclareAttacker, 1)
            .with_a(attacker.to_u32())
            .with_b(u32::from(defender))]);
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn first_pending(&mut self) -> (usize, Pending) {
        let r = self.g.regions();
        let idx = (0..r.pending.len())
            .find(|&i| !zone::bit(r.pending_free, i))
            .expect("pending row");
        (idx, r.pending[idx])
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn stack_top(&mut self) -> ObjRef {
        let r = self.g.regions();
        let slot = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0];
        ObjRef {
            slot,
            incarnation: r.slots[usize::from(slot)].incarnation,
        }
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

/// CR 113.10, 613.1f, 603.3a: the enchanted creature attacks, the granted
/// routine pends with the creature as its source, and resolving it takes 2
/// life from the creature's controller — seat 0 — never the seat 1 Aura's.
#[test]
fn the_enchanted_creature_attacks_and_the_creature_controls_the_trigger() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(11, &book, ());
    let _ = w.main1();
    let vole = w.spawn(0, VOLE);
    let _aura = w.spawn_attached(1, AURA, vole);
    assert_eq!(w.pending_count(), 0, "attaching by itself pends nothing");

    let armed = gx_alloc::check::arm();
    w.attack(vole, 1);
    assert_eq!(w.pending_count(), 1, "the granted attack trigger pends");
    let (_, p) = w.first_pending();
    assert_eq!(p.subject_lki, gx_state::event::emit::NO_LKI);
    assert!(
        !w.g.seats.iter().any(|s| s.life != 40),
        "nothing resolved yet"
    );

    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    // Every trigger event names its player (#1829): the attacking seat, which
    // is the creature's controller (seat 0), never the seat 1 Aura's.
    assert_eq!(sl.cast_x, 0, "no LKI row");
    assert_eq!(
        gx_state::facts::get(w.g.facts[usize::from(top.slot)], gx_state::facts::REF_SEAT),
        1,
        "the subject seat is the creature's controller"
    );

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(
        w.g.seats[0].life, 38,
        "the creature's controller (seat 0) lost 2 life"
    );
    for s in 1..4 {
        assert_eq!(w.g.seats[s].life, 40, "seat {s} paid nothing");
    }
}

/// CR 603.3a: the Aura's controller is not the trigger's controller, so the
/// same attack with the Aura on seat 1's creature spends seat 1's life.
#[test]
fn a_second_seats_creature_spends_its_own_controllers_life() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(12, &book, ());
    let _ = w.main1();
    let vole = w.spawn(1, VOLE);
    let _aura = w.spawn_attached(0, AURA, vole);

    w.attack(vole, 0);
    assert_eq!(w.pending_count(), 1);
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(w.g.seats[1].life, 38, "the creature's controller paid");
    assert_eq!(w.g.seats[0].life, 40, "the Aura's controller paid nothing");
}
