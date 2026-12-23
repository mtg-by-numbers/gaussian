//! A countered-spell trigger (CORE-5; CR 701.6a, 603.10e): an `On::Countered`
//! row of seat 0 fires once when a spell seat 0 cast is countered, not when a
//! spell another seat cast is, and never when an ability is countered (a
//! `PopStack`, not a spell). Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::zone_code;
use gx_core::legal::{
    arg_of, class, class_of,
    operand::{Action, OBJECT_BASE, decode},
};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const DECK_CARD: u16 = 301;
const WATCH: u16 = 310;
const ACTIVATOR: u16 = 311;
const COUNTER_SPELL: u16 = 312;
const GAIN_SPELL: u16 = 313;
/// A stand-in with "when this spell is countered, gain 5 life".
const SELF_SPELL: u16 = 314;

const COUNTER_R: u16 = 41;
const GAIN_SPELL_R: u16 = 42;
const WATCH_R: u16 = 43;
const ACT_R: u16 = 44;
const SELF_R: u16 = 45;
const NOOP_R: u16 = 46;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT};

const STACK_TARGET: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];

struct Book {
    counter: [Instr; 2],
    gain: [Instr; 2],
    noop: [Instr; 1],
}

impl Book {
    fn gain_effect(&self, routine: u16) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            timing: Timing::Instant,
            ops: &self.gain,
            regs: 1,
            routine,
            ..Spell::EMPTY
        }
    }

    fn counter_effect(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: &STACK_TARGET,
            timing: Timing::Instant,
            ops: &self.counter,
            regs: 1,
            routine: COUNTER_R,
            ..Spell::EMPTY
        }
    }

    fn noop_effect(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            timing: Timing::Instant,
            ops: &self.noop,
            regs: 1,
            routine: NOOP_R,
            ..Spell::EMPTY
        }
    }

    /// "When this spell is countered": a row about its own source (CR 603.10e).
    fn own(&self) -> Trigger<'_> {
        Trigger {
            on: On::Countered,
            seat: seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: self.gain_effect(SELF_R),
        }
    }

    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: On::Countered,
            seat: seat::YOU,
            this: this::ANY,
            filter: Filter::ANY,
            effect: self.gain_effect(WATCH_R),
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            WATCH | ACTIVATOR => ENCHANTMENT,
            COUNTER_SPELL | GAIN_SPELL | SELF_SPELL => INSTANT,
            _ => CREATURE,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        match card {
            COUNTER_SPELL => Some(self.counter_effect()),
            GAIN_SPELL => Some(self.gain_effect(GAIN_SPELL_R)),
            SELF_SPELL => Some(self.noop_effect()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            COUNTER_R => Some(self.counter_effect()),
            GAIN_SPELL_R => Some(self.gain_effect(GAIN_SPELL_R)),
            NOOP_R => Some(self.noop_effect()),
            _ => None,
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ACTIVATOR && i == 0).then(|| Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: self.gain_effect(ACT_R),
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ACT_R)
            .then(|| self.ability(ACTIVATOR, 0, 0))
            .flatten()
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        match (card, i) {
            (WATCH, 0) => Some(self.watcher()),
            (SELF_SPELL, 0) => Some(self.own()),
            _ => None,
        }
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        match r {
            WATCH_R => Some(self.watcher()),
            SELF_R => Some(self.own()),
            _ => None,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut counter = [Instr::ZERO; 2];
    assemble("COUNTER r0\nRET", &mut counter).unwrap();
    let mut gain = [Instr::ZERO; 2];
    assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut gain).unwrap();
    let mut noop = [Instr::ZERO; 1];
    assemble("RET", &mut noop).unwrap();
    Book {
        counter,
        gain,
        noop,
    }
});

struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [DECK_CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        decision(d);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn put_in(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn find_cast(&self, d: &Decision, want_slot: u16) -> u16 {
        for i in 0..d.count {
            if matches!(decode(self.x.legal[i as usize]), Action::Cast { slot, .. } if slot == want_slot)
            {
                return i;
            }
        }
        panic!(
            "cast for slot {want_slot} not found (seat={}, count={}, legal={:?})",
            d.seat,
            d.count,
            &self.x.legal[..d.count as usize]
        );
    }

    fn find_legal(&self, d: &Decision, want_class: u8, want_arg: u32) -> u16 {
        for i in 0..d.count {
            let code = self.x.legal[i as usize];
            if class_of(code) == want_class && arg_of(code) == want_arg {
                return i;
            }
        }
        panic!("legal entry ({want_class}, {want_arg}) not found");
    }

    fn find_class(&self, d: &Decision, want_class: u8) -> u16 {
        for i in 0..d.count {
            if class_of(self.x.legal[i as usize]) == want_class {
                return i;
            }
        }
        panic!("legal class {want_class} not found");
    }

    fn zone_len(&mut self, z: u8) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, z).len()
    }

    fn stack_top(&mut self) -> ObjRef {
        let r = self.g.regions();
        let slot = zone::segment(r.order, r.zones, r.index, zone::stack(n4::N))[0];
        ObjRef {
            slot,
            incarnation: r.slots[slot as usize].incarnation,
        }
    }

    /// Seat `caster` casts `spell_card` (in hand) targeting `target` on the stack,
    /// then every seat passes until the stack empties.
    fn cast_counter_and_resolve(&mut self, mut d: Decision, spell_slot: u16, target: ObjRef) {
        let i = self.find_cast(&d, spell_slot);
        d = decision(self.apply(&d, i));
        assert_eq!(d.kind, DecisionKind::Choose);
        let t = self.find_legal(&d, class::CHOOSE, OBJECT_BASE + target.slot as u32);
        let o = self.apply(&d, t);
        let end = self.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.zone_len(zone::stack(n4::N)) == 0
        });
        decision(end);
    }
}

/// Seat 0's watcher and seat 1's counterspell: seat 0 casts `gain`, seat 1 counters it.
#[test]
fn a_spell_its_controller_cast_that_is_countered_triggers() {
    let mut w = W::new(21);
    let _g = gx_alloc::check::arm();

    let _watch = w.put_in(WATCH, 0, zone::battlefield(n4::N));
    let gain = w.put_in(GAIN_SPELL, 0, zone::hand(0));
    let counter = w.put_in(COUNTER_SPELL, 1, zone::hand(1));

    let o = w.step();
    let cur = decision(o);
    let o = w.apply(&cur, 0);
    let d0 = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 0));
    let cast_i = w.find_cast(&d0, gain.slot);
    let o = w.apply(&d0, cast_i);
    let d1 = decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == 1 && w.zone_len(zone::stack(n4::N)) == 1
    }));
    let sp = w.stack_top();
    w.cast_counter_and_resolve(d1, counter.slot, sp);

    assert_eq!(w.zone_len(zone::graveyard(0)), 1, "the spell was countered");
    assert_eq!(
        w.g.seats[0].life, 45,
        "the countered spell does not resolve, its trigger resolves once"
    );
}

/// A spell seat 1 cast, countered by seat 2: seat 0's watcher is about seat 0's spells.
#[test]
fn a_spell_another_seat_cast_that_is_countered_triggers_nothing() {
    let mut w = W::new(22);
    let _g = gx_alloc::check::arm();

    let _watch = w.put_in(WATCH, 0, zone::battlefield(n4::N));
    let gain = w.put_in(GAIN_SPELL, 1, zone::hand(1));
    let counter = w.put_in(COUNTER_SPELL, 2, zone::hand(2));

    let o = w.step();
    let cur = decision(o);
    let o = w.apply(&cur, 0);
    let d0 = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 0));
    let o = w.apply(&d0, 0);
    let d1 = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 1));
    let cast_i = w.find_cast(&d1, gain.slot);
    let o = w.apply(&d1, cast_i);
    let d2 = decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == 2 && w.zone_len(zone::stack(n4::N)) == 1
    }));
    let sp = w.stack_top();
    w.cast_counter_and_resolve(d2, counter.slot, sp);

    assert_eq!(w.zone_len(zone::graveyard(1)), 1, "the spell was countered");
    assert_eq!(w.g.seats[0].life, 40, "no trigger for another seat's spell");
}

/// A countered ability leaves by `PopStack`: it is not a spell, so nothing triggers.
#[test]
fn a_countered_ability_triggers_nothing() {
    let mut w = W::new(23);
    let _g = gx_alloc::check::arm();

    let _watch = w.put_in(WATCH, 0, zone::battlefield(n4::N));
    let _act = w.put_in(ACTIVATOR, 0, zone::battlefield(n4::N));
    let counter = w.put_in(COUNTER_SPELL, 1, zone::hand(1));

    let o = w.step();
    let cur = decision(o);
    let o = w.apply(&cur, 0);
    let d0 = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 0));
    let act_i = w.find_class(&d0, class::ACTIVATE);
    let o = w.apply(&d0, act_i);
    let d1 = decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == 1 && w.zone_len(zone::stack(n4::N)) == 1
    }));
    let abil = w.stack_top();
    assert_ne!(w.g.slots[abil.slot as usize].stack_source, 0);
    w.cast_counter_and_resolve(d1, counter.slot, abil);

    assert_eq!(w.zone_len(zone::graveyard(0)), 0);
    assert_eq!(
        w.g.seats[0].life, 40,
        "the ability did not resolve and nothing triggered"
    );
}

/// Seat 0 casts `SELF_SPELL`; seat 1 counters it when `counter_it`, else every
/// seat passes and it resolves. Returns seat 0's life and graveyard size.
fn play_self_spell(seed: u64, counter_it: bool) -> (i32, usize) {
    let mut w = W::new(seed);
    let _g = gx_alloc::check::arm();

    let own = w.put_in(SELF_SPELL, 0, zone::hand(0));
    let counter = w.put_in(COUNTER_SPELL, 1, zone::hand(1));

    let o = w.step();
    let cur = decision(o);
    let o = w.apply(&cur, 0);
    let d0 = decision(w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 0));
    let cast_i = w.find_cast(&d0, own.slot);
    let o = w.apply(&d0, cast_i);
    let d1 = decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == 1 && w.zone_len(zone::stack(n4::N)) == 1
    }));
    if counter_it {
        let sp = w.stack_top();
        w.cast_counter_and_resolve(d1, counter.slot, sp);
    } else {
        let o = w.apply(&d1, 0);
        let end = w.until(o, |w, d| {
            d.kind == DecisionKind::Priority && w.zone_len(zone::stack(n4::N)) == 0
        });
        decision(end);
    }
    (w.g.seats[0].life, w.zone_len(zone::graveyard(0)))
}

/// CR 603.10e, 701.6a: "when this spell is countered" is a row of the spell
/// itself, on the stack when it is countered: it triggers once for its
/// controller.
#[test]
fn a_spell_with_its_own_countered_trigger_triggers_when_countered() {
    let (life, yard) = play_self_spell(24, true);
    assert_eq!(
        yard, 1,
        "the spell was countered into its owner's graveyard"
    );
    assert_eq!(life, 45, "its own trigger resolved once");
}

/// A spell that resolves was never countered: its own row stays quiet.
#[test]
fn a_spell_with_its_own_countered_trigger_that_resolves_triggers_nothing() {
    let (life, yard) = play_self_spell(25, false);
    assert_eq!(yard, 1, "the resolved spell went to the graveyard");
    assert_eq!(life, 40, "no trigger: it was not countered");
}
