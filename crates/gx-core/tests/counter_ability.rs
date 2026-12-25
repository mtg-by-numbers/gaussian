//! `COUNTER` on a stack object branches on spell vs ability (CR 701.6a, 113.7):
//! a countered spell goes to its owner's graveyard; a countered triggered or
//! activated ability leaves the stack by `PopStack` and ceases to exist, with
//! no graveyard change and none of its effects occurring. Every engine call
//! runs armed with zero allocations.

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
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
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

const COUNTER_R: u16 = 41;
const GAIN_SPELL_R: u16 = 42;
const WATCH_R: u16 = 43;
const ACT_R: u16 = 44;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT};

const STACK_TARGET: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];

struct Book {
    counter: [Instr; 2],
    gain: [Instr; 2],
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

    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: On::Die,
            seat: seat::ANY,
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
            COUNTER_SPELL | GAIN_SPELL => INSTANT,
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
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            COUNTER_R => Some(self.counter_effect()),
            GAIN_SPELL_R => Some(self.gain_effect(GAIN_SPELL_R)),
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
        (card == WATCH && i == 0).then(|| self.watcher())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_R).then(|| self.watcher())
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut counter = [Instr::ZERO; 2];
    assemble("COUNTER r0\nRET", &mut counter).unwrap();
    let mut gain = [Instr::ZERO; 2];
    assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut gain).unwrap();
    Book { counter, gain }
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

#[test]
fn countering_a_triggered_ability_removes_it_without_touching_any_graveyard() {
    let mut w = W::new(11);
    let _g = gx_alloc::check::arm();

    let _watch = w.put_in(WATCH, 0, zone::battlefield(n4::N));
    let victim = w.put_in(DECK_CARD, 3, zone::battlefield(n4::N));
    let counter = w.put_in(COUNTER_SPELL, 1, zone::hand(1));

    // Lethal damage kills seat 3's creature; seat 0's die trigger goes onto the stack.
    let ev = Event::new(K::MarkDamage, 0)
        .with_a(victim.to_u32())
        .with_c(2);
    emit::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, &ev, &[]).unwrap();

    // Advance until seat 1 holds priority with the triggered ability on the stack.
    let o = w.step();
    let d = decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && d.seat == 1 && w.zone_len(zone::stack(n4::N)) == 1
    }));
    let trig = w.stack_top();
    assert_ne!(w.g.slots[trig.slot as usize].stack_source, 0);
    assert_eq!(w.zone_len(zone::graveyard(0)), 0);
    assert_eq!(w.zone_len(zone::graveyard(1)), 0);
    assert_eq!(w.zone_len(zone::graveyard(2)), 0);
    assert_eq!(w.zone_len(zone::graveyard(3)), 1);

    let mark = w.log.n;
    w.cast_counter_and_resolve(d, counter.slot, trig);

    assert_eq!(w.zone_len(zone::stack(n4::N)), 0, "stack must be empty");
    assert_eq!(
        w.zone_len(zone::graveyard(0)),
        0,
        "countered triggered ability must not enter seat 0's graveyard"
    );
    assert_eq!(
        w.zone_len(zone::graveyard(1)),
        1,
        "only the resolved counter spell enters seat 1's graveyard"
    );
    assert_eq!(w.zone_len(zone::graveyard(2)), 0);
    assert_eq!(
        w.zone_len(zone::graveyard(3)),
        1,
        "seat 3's graveyard holds only the creature that died"
    );
    assert_eq!(
        w.g.seats[0].life, 40,
        "countered triggered ability must not resolve"
    );
    let popped = w.log.ev[mark..w.log.n].iter().any(|e| {
        e.event_kind() == Some(K::PopStack)
            && e.a == trig.to_u32()
            && e.cause == Cause::Counter as u8
    });
    assert!(
        popped,
        "countered triggered ability must leave by PopStack with Cause::Counter"
    );
    let moved_to_gy = w.log.ev[mark..w.log.n]
        .iter()
        .any(|e| e.event_kind() == Some(K::ZoneMove) && e.a == trig.to_u32());
    assert!(!moved_to_gy, "triggered ability must not move by ZoneMove");
}

#[test]
fn countering_an_activated_ability_removes_it_without_touching_any_graveyard() {
    let mut w = W::new(12);
    let _g = gx_alloc::check::arm();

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

    let mark = w.log.n;
    w.cast_counter_and_resolve(d1, counter.slot, abil);

    assert_eq!(w.zone_len(zone::stack(n4::N)), 0, "stack must be empty");
    assert_eq!(
        w.zone_len(zone::graveyard(0)),
        0,
        "countered activated ability must not enter seat 0's graveyard"
    );
    assert_eq!(w.zone_len(zone::graveyard(1)), 1);
    assert_eq!(w.zone_len(zone::graveyard(2)), 0);
    assert_eq!(w.zone_len(zone::graveyard(3)), 0);
    assert_eq!(
        w.g.seats[0].life, 40,
        "countered activated ability must not resolve"
    );
    let popped = w.log.ev[mark..w.log.n].iter().any(|e| {
        e.event_kind() == Some(K::PopStack)
            && e.a == abil.to_u32()
            && e.cause == Cause::Counter as u8
    });
    assert!(
        popped,
        "countered activated ability must leave by PopStack with Cause::Counter"
    );
}

#[test]
fn countering_a_spell_moves_it_to_its_owners_graveyard() {
    let mut w = W::new(13);
    let _g = gx_alloc::check::arm();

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
    assert_eq!(w.g.slots[sp.slot as usize].stack_source, 0);

    let mark = w.log.n;
    w.cast_counter_and_resolve(d1, counter.slot, sp);

    assert_eq!(w.zone_len(zone::stack(n4::N)), 0, "stack must be empty");
    assert_eq!(
        w.zone_len(zone::graveyard(0)),
        1,
        "countered spell must enter its owner's graveyard"
    );
    assert_eq!(w.zone_len(zone::graveyard(1)), 1);
    assert_eq!(w.g.seats[0].life, 40, "countered spell must not resolve");
    let moved = w.log.ev[mark..w.log.n].iter().any(|e| {
        e.event_kind() == Some(K::ZoneMove) && e.a == sp.to_u32() && e.cause == Cause::Counter as u8
    });
    assert!(
        moved,
        "countered spell must move by ZoneMove with Cause::Counter"
    );
}

/// CR 115.9a vs 115.9c: "with a single target" counts every instance of the word "target"
/// (two words naming the same creature are two targets), whereas "that targets only [creature]"
/// counts distinct targets (two words naming the same creature are one). A departed target still
/// counts for 115.9a but is ignored for 115.9b/c.
#[test]
fn one_same_target_vs_single_target() {
    use gx_compile::filter::{Site, Subtypes, compile_with, fills};
    use gx_ir::filter::CardType;
    use gx_ir::filter::Filter as Ir;

    let st = Subtypes::default();
    let f_only = compile_with(
        &Ir::AllOf(vec![
            Ir::Spell,
            Ir::OneSameTarget,
            Ir::HasTargetMatching(Box::new(Ir::Type(CardType::Creature))),
        ]),
        Site::SpellTarget,
        &st,
        fills::TARGET,
    )
    .expect("OneSameTarget compiles");
    let f_single = compile_with(
        &Ir::AllOf(vec![Ir::Spell, Ir::SingleTarget]),
        Site::SpellTarget,
        &st,
        fills::TARGET,
    )
    .expect("SingleTarget compiles");
    let spec_only = Target { filter: f_only, ..STACK_TARGET[0] };
    let spec_single = Target { filter: f_single, ..STACK_TARGET[0] };

    let mut w = W::new(99);
    let a = w.put_in(DECK_CARD, 0, zone::battlefield(n4::N));
    let b = w.put_in(DECK_CARD, 0, zone::battlefield(n4::N));
    let sp = w.put_in(GAIN_SPELL, 0, zone::stack(n4::N));

    let check = |w: &mut W, tgts: &[ObjRef], want_only: bool, want_single: bool, label: &str| {
        for (i, &t) in tgts.iter().enumerate() {
            w.g.targets[i] = t;
        }
        w.g.slots[usize::from(sp.slot)].targets_at =
            gx_state::event::stack_word::at(0, tgts.len());
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        let got_only = gx_core::target::legal(&mut cx, &spec_only, sp.to_u32(), (1, 0), 0).unwrap();
        let got_single =
            gx_core::target::legal(&mut cx, &spec_single, sp.to_u32(), (1, 0), 0).unwrap();
        assert_eq!((got_only, got_single), (want_only, want_single), "{label}");
    };

    check(&mut w, &[a], true, true, "one creature target");
    check(&mut w, &[a, a], true, false, "two words naming the same creature");
    check(&mut w, &[a, b], false, false, "two distinct creatures");
    // Move `a` off the battlefield: incarnation bumps, so `a` is departed (CR 400.7, 115.9a/b/c).
    w.g.slots[usize::from(a.slot)].incarnation =
        gx_state::zone::next_incarnation(w.g.slots[usize::from(a.slot)].incarnation);
    check(&mut w, &[a], false, true, "single departed creature target");
}
