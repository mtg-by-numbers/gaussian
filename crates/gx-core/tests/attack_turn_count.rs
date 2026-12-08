//! Per-object this-turn attack counts (CR 603.2, 508.1, 508.4, 506.1, 400.7,
//! 514.2): `marks::link::ATTACKS_TURN` staged in the declaration batch,
//! freed at turn start, reset on zone change, and read on the event's object
//! by `cond::OBJ_TURN_NTH`. Design: docs/hld/08-triggers.md.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::combat;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_core::marks::{link, link_value, used_rows};
use gx_prog::filter::{Filter, cmp};
use gx_prog::spell::{Cond, On, Spell, Trigger, obj_turn_nth, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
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
    fn plain() -> Self {
        Self { cond: Cond::NONE }
    }

    fn watching(cond: Cond) -> Self {
        Self { cond }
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
        self.cond.kind != gx_prog::spell::cond::NONE
    }

    fn features(&self) -> Features {
        Features {
            triggers: self.cond.kind != gx_prog::spell::cond::NONE,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCHER && i == 0 && self.cond.kind != gx_prog::spell::cond::NONE).then_some(
            Trigger {
                on: On::Attacks,
                seat: seat::ANY,
                this: this::ANY,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &[gx_prog::op::d02_ir_program_filters::Op::ZERO],
                    routine: WATCH_R,
                    ..Spell::EMPTY
                },
            },
        )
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
        Self::with_book(Book::plain())
    }

    fn bf(&mut self) -> u8 {
        zone::battlefield(self.g.regions().n)
    }

    fn exile(&mut self) -> u8 {
        zone::exile(self.g.regions().n)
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

    fn untap(&mut self, obj: ObjRef) {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::Untap, b).with_a(obj.to_u32());
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn add_combat_after_combat(&mut self) {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::AddStep, b).with_c(0x82 | (0x82 << 8));
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn enter_attacking(&mut self, obj: ObjRef, active: u8, target_seat: u8) {
        // `DeclareAttacker` event flag bit 0 marks a creature put onto the
        // battlefield attacking (`combat_flag::ENTERED` on the combatant row,
        // CR 508.4; `gx_core::exec::turns::ENTERED`).
        const EVENT_ENTERED: u8 = 1;
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::DeclareAttacker, b)
            .with_a(obj.to_u32())
            .with_b(u32::from(target_seat))
            .with_seat(active)
            .with_c(u32::from(target_seat) + 1)
            .with_flags(EVENT_ENTERED);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn set_attack_count(&mut self, obj: ObjRef, n: u16) {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::LinkSet, b)
            .with_a(obj.to_u32())
            .with_b(u32::from(link::ATTACKS_TURN) | (u32::from(n) << 16));
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn attacks_count(&mut self, obj: ObjRef) -> u16 {
        link_value(&mut *self.g, obj.to_u32(), link::ATTACKS_TURN)
    }

    fn live_attack_counts(&mut self) -> Vec<(u32, u16)> {
        let r = self.g.regions();
        used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.link == link::ATTACKS_TURN)
            .map(|rec| (rec.owner, rec.value))
            .collect()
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

    fn pass_to(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached seat {seat} step {want_step}");
    }

    fn pass_to_declare_attackers(&mut self, mut dec: Decision, seat: u8) -> Decision {
        for _ in 0..400 {
            if dec.kind == DecisionKind::DeclareAttackers && dec.seat == seat {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached DeclareAttackers for seat {seat}");
    }

    fn pass_next_turn(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        let t0 = self.g.turn_plan.turn_no;
        for _ in 0..800 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
                && self.g.turn_plan.turn_no > t0
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached next turn seat {seat} step {want_step}");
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
fn a_declared_attack_writes_one() {
    let mut w = World::new();
    let bf = w.bf();
    let hawk = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to_declare_attackers(dec, 0);
    assert_eq!(w.attacks_count(hawk), 0);

    let _dec = w.declare_one_attacker(dec, hawk, 1);
    assert_eq!(w.attacks_count(hawk), 1);
}

#[test]
fn a_second_declaration_the_same_turn_writes_two() {
    let mut w = World::new();
    let bf = w.bf();
    let hawk = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to_declare_attackers(dec, 0);
    let dec = w.declare_one_attacker(dec, hawk, 1);
    assert_eq!(w.attacks_count(hawk), 1);

    w.untap(hawk);
    w.add_combat_after_combat();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::END_COMBAT);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_one_attacker(dec, hawk, 1);
    assert_eq!(w.attacks_count(hawk), 2);
}

#[test]
fn put_attacking_writes_nothing() {
    let mut w = World::new();
    let bf = w.bf();
    let hawk = w.put(0, bf, BRUTE);
    let entered = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::BEGIN_COMBAT);
    // Put `entered` onto the attack before declarations so `tap` visits both rows.
    w.enter_attacking(entered, 0, 1);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_one_attacker(dec, hawk, 1);

    assert_eq!(w.attacks_count(hawk), 1);
    assert_eq!(w.attacks_count(entered), 0);
}

#[test]
fn a_new_turn_frees_the_count() {
    let mut w = World::new();
    let bf = w.bf();
    let hawk = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to_declare_attackers(dec, 0);
    let dec = w.declare_one_attacker(dec, hawk, 1);
    assert_eq!(w.attacks_count(hawk), 1);

    let _dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    assert_eq!(w.attacks_count(hawk), 0);
    assert!(w.live_attack_counts().is_empty());
}

#[test]
fn obj_turn_nth_reads_the_event_object_not_the_source() {
    let mut w = World::with_book(Book::watching(obj_turn_nth(link::ATTACKS_TURN, cmp::EQ, 1)));
    let bf = w.bf();
    let watcher = w.put(0, bf, WATCHER);
    let attacker = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::BEGIN_COMBAT);
    // Give the trigger source (`watcher`) count 2 while `attacker` starts at 0.
    // When `attacker` is declared (count 1), the condition must read `attacker` (1 == 1),
    // not `watcher` (2 != 1), so the trigger fires.
    w.set_attack_count(watcher, 2);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let dec = w.declare_one_attacker(dec, attacker, 1);
    assert_eq!(w.attacks_count(attacker), 1);
    assert_eq!(w.stack_abilities(), vec![WATCH_R]);

    // Now reverse it: give `watcher` count 1, while `attacker` attacks a second time (count 2).
    // The condition must read `attacker` (2 != 1), not `watcher` (1 == 1), so no trigger fires.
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
    let exile = w.exile();
    let hawk = w.put(0, bf, BRUTE);

    let dec = w.step();
    let dec = w.pass_to_declare_attackers(dec, 0);
    let dec = w.declare_one_attacker(dec, hawk, 1);
    assert_eq!(w.attacks_count(hawk), 1);

    // Blink the creature: exile then return to battlefield (CR 400.7 new object).
    let exiled = w.move_obj(hawk, exile);
    let blinked = w.move_obj(exiled, bf);
    assert_ne!(blinked, hawk);
    assert_eq!(w.attacks_count(blinked), 0);

    // A declared attack by the new object the same turn starts at 1, not 2.
    w.add_combat_after_combat();
    let dec = w.pass_to(dec, 0, gx_core::control::step::id::END_COMBAT);
    let dec = w.pass_to_declare_attackers(dec, 0);
    let _dec = w.declare_one_attacker(dec, blinked, 1);
    assert_eq!(w.attacks_count(blinked), 1);
}
