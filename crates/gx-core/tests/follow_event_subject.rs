//! `FOLLOW` on the resolving trigger's subject (CR 400.7, 400.7e, 603.6c,
//! 603.10a): the object the subject became in its public zone, while that exact
//! object is still there; a dead register for a token, a second move, a hidden
//! zone, or no trigger. Invented cards only; every engine call runs armed.
//!
//! The watcher's "when a permanent leaves" routine follows the leaver and gains
//! its controller life equal to the power of what it found (nothing found: none).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::filter::{Filter, prop};
use gx_prog::op::{FOLLOW_SUBJECT, assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type GCx<'a, 'b> = Ctx<'a, 'b, NoJournal, (), St, StoreRng>;

const CARD_VICTIM: u16 = 50; // 5/7 creature
const CARD_WATCH: u16 = 52; // enchantment: when a permanent leaves, follow it
const DECK: [u16; 20] = [CARD_VICTIM; 20];

fn asm(src: &str) -> ([Op; 12], usize) {
    let mut ops = [Op::ZERO; 12];
    let n = assemble(src, &mut ops).expect("assemble");
    (ops, n)
}

struct Book {
    follow: ([Op; 12], usize),
}

impl Book {
    fn new() -> Self {
        let src = format!(
            "LOAD r1, #0\nFOLLOW r0, {FOLLOW_SUBJECT}, r0\nGET r1, r0, #{}\nGAIN_LIFE ctx.controller, r1\nRET",
            prop::POWER
        );
        Self { follow: asm(&src) }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, p, t) = if card == CARD_WATCH {
            (ENCHANTMENT, 0, 0)
        } else {
            (CREATURE, 5, 7)
        };
        Face {
            types,
            power: p,
            toughness: t,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (i == 0 && card == CARD_WATCH).then(|| self.trigger_by_routine(card))?
    }
    fn trigger_by_routine(&self, rt: u16) -> Option<Trigger<'_>> {
        (rt == CARD_WATCH).then_some(Trigger {
            on: On::Leave,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.follow.0[..self.follow.1],
                consts: &[],
                routine: rt,
                regs: 0,
                ..Spell::EMPTY
            },
        })
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(book: &'a Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(11));
        let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        let decks = [&DECK[..]; 4];
        let (mut log, mut src) = ((), StoreRng);
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = GCx::new(&mut g, &mut d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).expect("start");
        let mut w = Self { g, d, x, book };
        w.drive(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == id::MAIN1);
        w
    }

    fn drive(&mut self, mut stop: impl FnMut(&mut Self, &Decision) -> bool) {
        let go = |w: &mut Self, app: Option<(u32, u16)>| {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, w.book, &mut *w.x);
            let out = match app {
                None => step::<NoJournal, (), St, StoreRng>(
                    &mut *w.g, &mut *w.d, &mut (), &mut env,
                ),
                Some((tag, i)) => apply::<NoJournal, (), St, StoreRng>(
                    &mut *w.g, &mut *w.d, &mut (), &mut env, tag, i,
                ),
            }
            .expect("control");
            match out {
                Outcome::Decision(d) => d,
                other => panic!("unexpected {other:?}"),
            }
        };
        let mut d = go(self, None);
        for _ in 0..20_000 {
            if stop(self, &d) {
                return;
            }
            d = go(self, Some((d.tag, 0)));
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .map(|_| ())
    }

    fn obj_at(&self, slot: usize) -> ObjRef {
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn spawn(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let dest = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, dest, Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        self.act_evs(&[ev]).expect("spawn");
        self.obj_at(slot)
    }

    /// Moves `o` to zone `z` and returns what it became.
    fn mv(&mut self, o: ObjRef, z: u8, cause: Cause) -> ObjRef {
        let dest = pack_dest(z, Pos::Top);
        self.act_evs(&[Event::zone_move(0, o.to_u32(), dest, cause)])
            .expect("move");
        self.obj_at(usize::from(o.slot))
    }

    fn yard(&self, seat: usize) -> u8 {
        zone::graveyard(seat)
    }

    fn pending(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn stack(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    /// Runs the trigger up to the point it sits on the stack, ready to resolve.
    fn until_on_stack(&mut self) {
        self.drive(|w, d| d.kind == DecisionKind::Priority && w.pending() == 0 && w.stack() > 0);
    }

    fn resolve(&mut self) {
        self.drive(|w, d| d.kind == DecisionKind::Priority && w.pending() == 0 && w.stack() == 0);
    }

    fn life(&self) -> i32 {
        self.g.seats[0].life
    }
}

/// A watcher under seat 0 and a victim under seat 1 that dies (power 5).
fn setup(book: &Book) -> (World<'_>, ObjRef) {
    let mut w = World::new(book);
    w.spawn(0, CARD_WATCH);
    let victim = w.spawn(1, CARD_VICTIM);
    (w, victim)
}

/// CR 400.7e, 603.6c: the card the dead creature became is found.
#[test]
fn the_card_in_the_graveyard_is_followed() {
    let book = Book::new();
    let (mut w, victim) = setup(&book);
    let armed = gx_alloc::check::arm();
    let yard = w.yard(1);
    w.mv(victim, yard, Cause::Destroy);
    w.resolve();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(), 25, "FOLLOW found the card, GET read its power");
}

/// CR 111.7, 704.5d: a token ceased to exist in the graveyard: nothing found.
#[test]
fn a_token_is_not_found() {
    let book = Book::new();
    let (mut w, victim) = setup(&book);
    w.g.slots[usize::from(victim.slot)].status |= status::TOKEN;
    let armed = gx_alloc::check::arm();
    let yard = w.yard(1);
    w.mv(victim, yard, Cause::Destroy);
    w.resolve();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(), 20);
}

/// CR 400.7: the card left the graveyard while the trigger waited: a new
/// object is not the one the subject became.
#[test]
fn a_card_that_left_in_response_is_not_found() {
    let book = Book::new();
    let (mut w, victim) = setup(&book);
    let yard = w.yard(1);
    let card = w.mv(victim, yard, Cause::Destroy);
    w.until_on_stack();
    let armed = gx_alloc::check::arm();
    w.mv(card, zone::exile(n4::N), Cause::Exile);
    w.resolve();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(), 20);
}

/// CR 400.7: the card left and came back to the graveyard: a second new object.
#[test]
fn a_card_that_left_and_came_back_is_not_found() {
    let book = Book::new();
    let (mut w, victim) = setup(&book);
    let yard = w.yard(1);
    let card = w.mv(victim, yard, Cause::Destroy);
    w.until_on_stack();
    let armed = gx_alloc::check::arm();
    let out = w.mv(card, zone::exile(n4::N), Cause::Exile);
    w.mv(out, yard, Cause::Destroy);
    w.resolve();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(), 20);
}

/// CR 400.7: a card that went to a hidden zone is not followed.
#[test]
fn a_card_in_a_hidden_zone_is_not_found() {
    let book = Book::new();
    let (mut w, victim) = setup(&book);
    let armed = gx_alloc::check::arm();
    w.mv(victim, zone::hand(1), Cause::Effect);
    w.resolve();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(), 20);
}

/// Outside a resolving trigger there is no subject: the register is dead, and
/// any operand but the named one is refused.
#[test]
fn no_trigger_no_subject() {
    let book = Book::new();
    let (mut w, _) = setup(&book);
    let run = |w: &mut World<'_>, src: &str| {
        let (ops, n) = asm(src);
        let routine = Routine {
            ops: &ops[..n],
            consts: &[],
        };
        let (mut rng_env, mut rng) = (StoreRng, StoreRng);
        let mut env = Env::new(&mut rng_env, w.book, &mut *w.x);
        let mut exec = Exec::new(Context::seats(0, 0), Work::from_env(&mut env));
        exec.run::<NoJournal, (), St, StoreRng>(
            &mut *w.g, &mut *w.d, &mut (), &mut rng, &routine, 64,
        )
        .map(|_| exec.regs)
    };
    let regs = run(&mut w, &format!("FOLLOW r0, {FOLLOW_SUBJECT}, r0\nRET")).expect("runs");
    assert_eq!(regs.dead & 1, 1, "no resolving trigger: dead");
    assert!(run(&mut w, "FOLLOW r0, r1, r0\nRET").is_err(), "a register is no subject");
}
