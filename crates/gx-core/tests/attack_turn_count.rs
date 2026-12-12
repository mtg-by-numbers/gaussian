//! Per-object this-turn attack counts (CR 603.2, 508.4, 400.7, 514.2):
//! `link::ATTACKS_TURN`, read by `OBJ_TURN_NTH`. Design: docs/hld/08-triggers.md.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::combat;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_core::marks::{link, link_value};
use gx_prog::filter::{Filter, cmp};
use gx_prog::spell::{Cond, On, Spell, Trigger, obj_turn_nth, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const BRUTE: u16 = 1;
const WATCHER: u16 = 2;
const WATCH_R: u16 = 0x3000;
const DECK: [u16; 20] = [BRUTE; 20];

struct Book {
    cond: Cond,
}

impl Book {
    fn on(&self) -> bool {
        self.cond.kind != gx_prog::spell::cond::NONE
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Default::default()
        };
        f.types = CREATURE;
        (f.power, f.toughness) = (2, 2);
        f.keywords = kw::HASTE;
        f
    }

    fn has_triggers(&self) -> bool {
        self.on()
    }

    fn features(&self) -> Features {
        Features {
            triggers: self.on(),
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCHER && i == 0 && self.on()).then_some(Trigger {
            on: On::Attacks,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                ops: &[gx_prog::op::d02_ir_program_filters::Op::ZERO],
                routine: WATCH_R,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == WATCH_R).then(|| self.trigger(WATCHER, 0, 0))?
    }

    fn trigger_cond(&self, routine: u16) -> Cond {
        if routine == WATCH_R {
            self.cond
        } else {
            Cond::NONE
        }
    }
}

struct NoLog;

impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: NoLog,
}

impl World {
    fn with_book(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: NoLog,
        };
        w.g.set_rng(&Xoshiro256::from_seed(0x4154_544B_434E_5431));
        let decks: [&[u16]; 2] = [&DECK; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = gx_core::control::Ctx::<J, NoLog, St, StoreRng>::new(
            &mut *w.g, &mut *w.d, &mut w.log, &mut env,
        );
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn new() -> Self {
        Self::with_book(Book { cond: Cond::NONE })
    }

    fn bf(&mut self) -> u8 {
        zone::battlefield(self.g.regions().n)
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn move_obj(&mut self, obj: ObjRef, dest_zone: u8) -> ObjRef {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::ZoneMove, b)
            .with_a(obj.to_u32())
            .with_c(pack_dest(dest_zone, Pos::Top))
            .with_cause(Cause::Effect as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn emit_one(&mut self, kind: K, f: impl FnOnce(Event) -> Event) {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = f(Event::new(kind, b));
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn untap(&mut self, obj: ObjRef) {
        self.emit_one(K::Untap, |e| e.with_a(obj.to_u32()));
    }

    fn add_combat_after_combat(&mut self) {
        self.emit_one(K::AddStep, |e| e.with_c(0x82 | (0x82 << 8)));
    }

    fn enter_attacking(&mut self, obj: ObjRef, active: u8, target_seat: u8) {
        // Event flag bit 0 marks a put-attacking creature (CR 508.4, `ENTERED`).
        self.emit_one(K::DeclareAttacker, |e| {
            e.with_a(obj.to_u32())
                .with_b(u32::from(target_seat))
                .with_seat(active)
                .with_c(u32::from(target_seat) + 1)
                .with_flags(1)
        });
    }

    fn set_attack_count(&mut self, obj: ObjRef, n: u16) {
        let b = u32::from(link::ATTACKS_TURN) | (u32::from(n) << 16);
        self.emit_one(K::LinkSet, |e| e.with_a(obj.to_u32()).with_b(b));
    }

    fn attacks_count(&mut self, obj: ObjRef) -> u16 {
        link_value(&mut *self.g, obj.to_u32(), link::ATTACKS_TURN)
    }

    fn stack_abilities(&mut self) -> Vec<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
            .iter()
            .filter_map(|&si| r.slots.get(usize::from(si)).map(|s| s.stack_ability))
            .collect()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, NoLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    /// Passes (choice 0) until `at` holds for a decision, at most 800 times.
    fn pass_until(&mut self, mut dec: Decision, at: impl Fn(&Self, &Decision) -> bool) -> Decision {
        for _ in 0..800 {
            if at(self, &dec) {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached the wanted decision")
    }

    fn pass_to(&mut self, dec: Decision, seat: u8, want_step: u8) -> Decision {
        self.pass_until(dec, |w, d| {
            d.kind == DecisionKind::Priority
                && d.seat == seat
                && w.g.turn_plan.active == seat
                && w.g.turn_plan.cursor == want_step
        })
    }

    fn pass_to_declare_attackers(&mut self, dec: Decision, seat: u8) -> Decision {
        self.pass_until(dec, |_, d| {
            d.kind == DecisionKind::DeclareAttackers && d.seat == seat
        })
    }

    fn pass_next_turn(&mut self, dec: Decision, seat: u8, want_step: u8) -> Decision {
        let t0 = self.g.turn_plan.turn_no;
        self.pass_until(dec, |w, d| {
            d.kind == DecisionKind::Priority
                && d.seat == seat
                && w.g.turn_plan.active == seat
                && w.g.turn_plan.cursor == want_step
                && w.g.turn_plan.turn_no > t0
        })
    }

    fn actions(&mut self, dec: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let n = legal::fill(&mut cx, f, dec.kind) as usize;
        (0..n)
            .map(|i| legal::nth(&mut cx, f, dec.kind, i as u32).unwrap())
            .collect()
    }

    fn declare_one_attacker(
        &mut self,
        mut dec: Decision,
        obj: ObjRef,
        target_seat: u32,
    ) -> Decision {
        assert_eq!(dec.kind, DecisionKind::DeclareAttackers);
        let want = combat::operand(obj.slot, target_seat);
        let idx = self
            .actions(&dec)
            .iter()
            .position(|&a| class_of(a) == class::ATTACK && arg_of(a) == want)
            .expect("attack option offered") as u16;
        dec = self.apply_idx(&dec, idx);
        if dec.kind == DecisionKind::DeclareAttackers {
            let done = self
                .actions(&dec)
                .iter()
                .position(|&a| class_of(a) == class::DONE)
                .expect("DONE offered") as u16;
            dec = self.apply_idx(&dec, done);
        }
        dec
    }
}

#[test]
fn declarations_count_per_turn_and_a_new_turn_frees_them() {
    use gx_core::control::step::id::END_COMBAT;
    let mut w = World::new();
    let bf = w.bf();
    let hawk = w.put(0, bf, BRUTE);
    let mut dec = w.step();
    dec = w.pass_to_declare_attackers(dec, 0);
    assert_eq!(w.attacks_count(hawk), 0);
    for want in 1..=3u16 {
        dec = w.declare_one_attacker(dec, hawk, 1);
        assert_eq!(w.attacks_count(hawk), want);
        w.untap(hawk);
        w.add_combat_after_combat();
        dec = w.pass_to(dec, 0, END_COMBAT);
        dec = w.pass_to_declare_attackers(dec, 0);
    }
    let _ = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    assert_eq!(w.attacks_count(hawk), 0);
}

#[test]
fn put_attacking_writes_nothing() {
    let mut w = World::new();
    let bf = w.bf();
    let hawk = w.put(0, bf, BRUTE);
    let entered = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::BEGIN_COMBAT);
    w.enter_attacking(entered, 0, 1);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_one_attacker(dec, hawk, 1);

    assert_eq!(w.attacks_count(hawk), 1);
    assert_eq!(w.attacks_count(entered), 0);
}

#[test]
fn obj_turn_nth_reads_the_event_object_not_the_source() {
    let mut w = World::with_book(Book {
        cond: obj_turn_nth(link::ATTACKS_TURN, cmp::EQ, 1),
    });
    let bf = w.bf();
    let watcher = w.put(0, bf, WATCHER);
    let attacker = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::BEGIN_COMBAT);
    // The source has 2, the attacker will have 1: reading the event object fires it.
    w.set_attack_count(watcher, 2);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let dec = w.declare_one_attacker(dec, attacker, 1);
    assert_eq!(w.attacks_count(attacker), 1);
    assert_eq!(w.stack_abilities(), vec![WATCH_R]);

    // Reversed: the source has 1, the attacker will have 2: no trigger.
    w.set_attack_count(watcher, 1);
    w.untap(attacker);
    w.add_combat_after_combat();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::END_COMBAT);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_one_attacker(dec, attacker, 1);
    assert_eq!(w.attacks_count(attacker), 2);
    assert!(w.stack_abilities().is_empty());
}

#[test]
fn a_zone_change_starts_at_zero() {
    let mut w = World::new();
    let bf = w.bf();
    let exile = zone::exile(w.g.regions().n);
    let hawk = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to_declare_attackers(dec, 0);
    let dec = w.declare_one_attacker(dec, hawk, 1);
    assert_eq!(w.attacks_count(hawk), 1);

    // Blink: a new object (CR 400.7).
    let exiled = w.move_obj(hawk, exile);
    let blinked = w.move_obj(exiled, bf);
    assert_ne!(blinked, hawk);
    assert_eq!(w.attacks_count(blinked), 0);

    w.add_combat_after_combat();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::END_COMBAT);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_one_attacker(dec, blinked, 1);
    assert_eq!(w.attacks_count(blinked), 1);
}

impl World {
    /// Declares every creature in `objs` against `target_seat`, then `DONE`.
    fn declare_all(&mut self, mut dec: Decision, objs: &[ObjRef], target_seat: u32) -> Decision {
        for obj in objs {
            assert_eq!(dec.kind, DecisionKind::DeclareAttackers);
            let want = combat::operand(obj.slot, target_seat);
            let idx = self
                .actions(&dec)
                .iter()
                .position(|&a| class_of(a) == class::ATTACK && arg_of(a) == want)
                .expect("attack option offered") as u16;
            dec = self.apply_idx(&dec, idx);
        }
        if dec.kind == DecisionKind::DeclareAttackers {
            let done = self
                .actions(&dec)
                .iter()
                .position(|&a| class_of(a) == class::DONE)
                .expect("DONE offered") as u16;
            dec = self.apply_idx(&dec, done);
        }
        dec
    }
}

/// CR 508.1f, 508.7a, 603.2: 120 attackers stage three rows each (a tap, the
/// declared seat, the attack count): 360 rows, past the 320 staged. The taps
/// stay one batch; the bookkeeping rows go out in parts before it.
#[test]
fn a_declaration_of_more_rows_than_the_staged_buffer_holds_is_written_in_parts() {
    let mut w = World::new();
    let bf = w.bf();
    let crowd: Vec<ObjRef> = (0..120).map(|_| w.put(0, bf, BRUTE)).collect();
    let dec = w.step();
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_all(dec, &crowd, 1);
    for &o in &crowd {
        assert_eq!(w.attacks_count(o), 1, "every attacker counted once");
    }
    let r = w.g.regions();
    let tapped = crowd
        .iter()
        .filter(|o| r.slots[usize::from(o.slot)].status & status::TAPPED != 0)
        .count();
    assert_eq!(tapped, 120, "every attacker tapped");
}
