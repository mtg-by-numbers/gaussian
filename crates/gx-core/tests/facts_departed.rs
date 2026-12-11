//! The facts word of a departed object (D-ARCH1; CR 400.7, 603.4, 608.2h): a
//! creature that enters with a word and leaves before its enters trigger
//! resolves keeps it, so a trigger that resolves after its source left reads it
//! (608.2h). Two paths: the `Lki` row a stack ability takes when its source
//! leaves while the ability is on the stack, and the row a pending trigger's
//! source takes when it leaves before `TriggerPut` (the kicked case of
//! `scenarios/702/a-kicked-enters-trigger-reads-kicks-after-sba-death.scn`).
//!
//! Every engine call runs with the allocation guard armed.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Timing, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, designation as des};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const WATCH: u16 = 10; // 2/2 creature: when this enters, gain 1 life
const GLASS: u16 = 11; // 4/0 creature: dies to SBA 704.5f before TriggerPut
const DECK: [u16; 30] = [FILL; 30];

const RT_ENTERS: u16 = 201;

struct Book {
    gain1: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).expect("gain1 ops");
        Self { gain1 }
    }

    fn trig(&self) -> Trigger<'_> {
        Trigger {
            on: On::Enter,
            seat: seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.gain1,
                consts: &[],
                routine: RT_ENTERS,
                regs: 1,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (power, toughness) = match card {
            WATCH => (2, 2),
            GLASS => (4, 0),
            _ => return Face::default(),
        };
        Face {
            types: CREATURE,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        matches!(card, WATCH | GLASS)
            .then_some(i)
            .filter(|&i| i == 0)
            .map(|_| self.trig())
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT_ENTERS).then(|| self.trig())
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(seed: u64, book: &'a Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self { g, d, x, book }
    }

    fn stack_len(&mut self) -> usize {
        let r = (*self.g).regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn pending_count(&mut self) -> usize {
        let r = (*self.g).regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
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

    fn main1(&mut self) -> (u8, u8) {
        let Outcome::Decision(mut d) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .map(|_| ())
    }

    fn spawn(&mut self, owner: u8, card: u16, to_zone: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = u32::from(card) | (u32::from(owner) << 24);
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(to_zone, Pos::Bottom),
            Cause::Create,
        )
        .with_b(b);
        self.act_evs(&[ev]).expect("spawn");
        self.at(slot as u16)
    }

    fn at(&self, slot: u16) -> ObjRef {
        ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
    }

    fn destroy(&mut self, o: ObjRef) {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        );
        self.act_evs(&[ev]).expect("destroy");
    }

    fn put_pending_on_stack(&mut self) -> Decision {
        let Outcome::Decision(mut d) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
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

    fn drain_stack(&mut self, mut dec: Decision) {
        for _ in 0..32 {
            dec = self.apply_zero(dec.tag);
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return;
            }
        }
        panic!("stack did not drain");
    }

    /// A card from hand onto the stack and resolved to a permanent, with the
    /// gift promised while it was a spell: CR 707.10's carry puts bit 8 of the
    /// facts word on the permanent (D-ARCH1).
    fn cast_promising_gift(&mut self, card: ObjRef, bf: u8) -> ObjRef {
        let push = Event::new(K::PushSpell, 0).with_a(card.to_u32());
        self.act_evs(&[push]).expect("push");
        let spell = self.at(card.slot);
        let gift = Event::new(K::Designate, 0)
            .with_a(spell.to_u32())
            .with_c(u32::from(des::GIFT));
        self.act_evs(&[gift]).expect("gift");
        let mv = Event::zone_move(
            0,
            spell.to_u32(),
            pack_dest(bf, Pos::Bottom),
            Cause::Resolve,
        );
        self.act_evs(&[mv]).expect("resolve");
        self.at(card.slot)
    }
}

/// (d) CR 608.2h, 400.7: a permanent that enters with bit 8 set and is
/// destroyed while its enters trigger waits on the stack keeps the word in the
/// `Lki` row the ability takes; the word the slot held is cleared by the move,
/// so the read is the kept one.
#[test]
fn a_source_destroyed_on_the_stack_keeps_its_word_in_its_row() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::new(1, &book);
    let (s0, _) = w.main1();
    let card = w.spawn(s0, WATCH, zone::hand(usize::from(s0)));

    let armed = gx_alloc::check::arm();
    let mut perm = w.cast_promising_gift(card, bf);
    let expected = (1 << 8) | gx_state::facts::ENTERED_THIS_TURN.mask();
    assert_eq!(
        w.g.facts[usize::from(perm.slot)],
        expected,
        "CR 707.10, 403.4: the carry keeps bit 8 and entry sets ENTERED_THIS_TURN"
    );
    // Its enters trigger is pending, then on the stack, with the source live.
    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);

    perm = w.at(perm.slot);
    w.destroy(perm);
    assert_eq!(
        w.g.facts[usize::from(perm.slot)],
        0,
        "CR 400.7: the move clears the word"
    );
    // The ability holds its source's row, and the row's spill entry carries
    // the word (D-ARCH1).
    let stack = zone::stack(n4::N);
    let ability = (0..w.g.slots.len())
        .find(|&i| w.g.slots[i].zone == stack && w.g.slots[i].stack_source != 0)
        .expect("the ability is on the stack");
    let flags = w.g.slots[ability].cast_flags & gx_state::event::push_ability::LKI_MASK;
    let row = flags.checked_sub(1).expect("the ability holds a row");
    assert_eq!(w.g.lki[usize::from(row)].old, perm.to_u32());
    assert_eq!(
        gx_state::event::emit::lki_row_facts(&w.g.lki[usize::from(row)], &w.g.lki_spill),
        Some(expected),
        "the row's spill entry keeps the word"
    );
    assert_eq!(
        gx_core::facts::of(&mut *w.g, None, perm.to_u32()),
        expected,
        "the row keeps the word"
    );
    w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s0)].life, 21, "the trigger resolved");
}

/// (e) CR 603.4, 608.2h, 704.5f: the same word on a 4/0 that dies to a
/// state-based action before `TriggerPut`; the pending row's `Lki` row keeps it
/// (`PendingLki`) and the ability holds the row, so the read survives both.
#[test]
fn a_source_dead_before_trigger_put_keeps_its_word_in_its_lki_row() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::new(2, &book);
    let (s0, _) = w.main1();
    let card = w.spawn(s0, GLASS, zone::hand(usize::from(s0)));

    let armed = gx_alloc::check::arm();
    let perm = w.cast_promising_gift(card, bf);
    let expected = (1 << 8) | gx_state::facts::ENTERED_THIS_TURN.mask();
    assert_eq!(w.g.facts[usize::from(perm.slot)], expected);
    // Stepping runs the state-based check (704.5f kills the 4/0 while its
    // trigger is still pending) and then puts the trigger on the stack.
    let dec = w.put_pending_on_stack();
    assert_eq!(
        w.g.slots[usize::from(perm.slot)].zone,
        zone::graveyard(usize::from(s0)),
        "GLASS died to SBA 704.5f"
    );
    assert_eq!(w.stack_len(), 1);
    assert_eq!(
        w.g.facts[usize::from(perm.slot)],
        0,
        "CR 400.7: the move cleared the word"
    );
    assert_eq!(
        gx_core::facts::of(&mut *w.g, None, perm.to_u32()),
        expected,
        "the held LKI row keeps the word"
    );
    w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s0)].life, 21, "the trigger resolved");
    // The pool is clean once the trigger is gone.
    let r = (*w.g).regions();
    assert_eq!(r.lki_spill_pool.used, 0);
    assert!(zone::bit(r.lki_free, 0));
}

/// A word never written reads 0 for a departed object, and the live word of the
/// object it was read from is untouched (the reader is a read).
#[test]
fn an_unwritten_word_reads_zero_and_the_reader_writes_nothing() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::new(3, &book);
    let (s0, _) = w.main1();
    let card = w.spawn(s0, WATCH, zone::hand(usize::from(s0)));
    let push = Event::new(K::PushSpell, 0).with_a(card.to_u32());
    w.act_evs(&[push]).expect("push");
    let spell = w.at(card.slot);
    let mv = Event::zone_move(
        0,
        spell.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Resolve,
    );
    w.act_evs(&[mv]).expect("resolve");
    let perm = w.at(card.slot);
    let before = *w.g;
    let entered = gx_state::facts::ENTERED_THIS_TURN.mask();
    assert_eq!(gx_core::facts::of(&mut *w.g, None, perm.to_u32()), entered);
    // The read wrote nothing: the live word and slot are untouched.
    assert_eq!(w.g.facts[usize::from(perm.slot)], entered);
    assert!(w.g.slots[usize::from(perm.slot)] == before.slots[usize::from(perm.slot)]);
    w.destroy(perm);
    let perm = w.at(perm.slot);
    assert_eq!(gx_core::facts::of(&mut *w.g, None, perm.to_u32()), 0);
}

/// `facts::get` reads a registered field of a word (the re-export callers use).
#[test]
fn get_reads_a_registered_field() {
    use gx_state::facts::{GIFT, REF_SEAT};
    let w = 1 << 8 | 2 << 24;
    assert_eq!(gx_core::facts::get(w, GIFT), 1);
    assert_eq!(gx_core::facts::get(w, REF_SEAT), 2);
    assert_eq!(gx_core::facts::get(0, GIFT), 0);
}
