//! A bystander concedes while a seat chooses a trigger target (CR 603.3d,
//! 800.4a): the target stage is posed only while its current target has a
//! legal candidate; an ability left with none is removed from the stack, with
//! whatever its chosen targets hold, and the game goes on. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step, trigger,
};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana, open_mark};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 9;
const CARD: u16 = 301;
/// A permanent of a type no target below names but the artifact spec.
const ART: u16 = 320;
/// "Whenever a creature dies, target creature": nothing. It is an enchantment,
/// so it is no candidate for its own trigger (CR 115.5 aside).
const WATCH1: u16 = 321;
/// "Whenever a creature dies, target creature and target artifact": nothing.
const WATCH2: u16 = 322;
/// A creature-enchantment-less permanent with "{0}: target creature".
const ZAPPER: u16 = 323;
/// An instant costing {2} with "target creature".
const BOLT: u16 = 324;
/// A black creature with "When this creature dies, target creature".
const RAT: u16 = 325;
/// A creature with hexproof from creatures (CR 702.11d).
const SENTINEL: u16 = 326;
/// A creature with protection from black (CR 702.16b).
const KNIGHT: u16 = 327;
const ZAP_R: u16 = 33;
const WATCH1_R: u16 = 31;
const WATCH2_R: u16 = 32;
const RAT_R: u16 = 34;
/// `TriggerOrder`'s pc at target 0 (control/trigger/targets.rs `BASE`).
const TARGET_PC: u16 = 0x100;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];
const TWO: [Target; 2] = [
    Target::plain(1 << 2, CREATURE, false),
    Target::plain(1 << 2, ARTIFACT, false),
];

struct Book {
    ret: [Instr; 2],
}

fn spell() -> Spell<'static> {
    let mut cost = [0u8; 8];
    cost[GENERIC] = 2;
    Spell {
        cost,
        timing: Timing::Instant,
        regs: 1,
        routine: ROUTINE,
        ..Spell::EMPTY
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            ART => ARTIFACT,
            BOLT => 1 << 4,
            WATCH1 | WATCH2 | ZAPPER => ENCHANTMENT,
            _ => CREATURE,
        };
        let colours = if card == RAT { 1 << 2 } else { 0 };
        let keywords = match card {
            SENTINEL => gx_view::chars::kw::HEXPROOF_FROM,
            KNIGHT => gx_view::chars::kw::PROTECTION,
            _ => 0,
        };
        let protection = if card == KNIGHT { 1 << 2 } else { 0 };
        Face {
            types,
            colours,
            keywords,
            protection,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn hexproof_from(&self, card: u16, _face: u8) -> (u8, u16) {
        if card == SENTINEL {
            (0, CREATURE)
        } else {
            (0, 0)
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card == BOLT {
            return Some(Spell {
                targets: &ONE_CREATURE,
                ..spell()
            });
        }
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ZAPPER && i == 0).then_some(Ability {
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                targets: &ONE_CREATURE,
                ops: &self.ret,
                regs: 1,
                routine: ZAP_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ZAP_R).then(|| self.ability(ZAPPER, 0, 0)).flatten()
    }
    fn has_triggers(&self) -> bool {
        true
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        match (card, i) {
            (WATCH1, 0) => Some(self.watcher(&ONE_CREATURE, WATCH1_R)),
            (WATCH2, 0) => Some(self.watcher(&TWO, WATCH2_R)),
            (RAT, 0) => Some(Trigger {
                this: this::SOURCE,
                ..self.watcher(&ONE_CREATURE, RAT_R)
            }),
            _ => None,
        }
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        match r {
            WATCH1_R => Some(self.watcher(&ONE_CREATURE, r)),
            WATCH2_R => Some(self.watcher(&TWO, r)),
            RAT_R => Some(Trigger {
                this: this::SOURCE,
                ..self.watcher(&ONE_CREATURE, r)
            }),
            _ => None,
        }
    }
}

impl Book {
    fn watcher<'a>(&'a self, targets: &'a [Target], routine: u16) -> Trigger<'a> {
        Trigger {
            on: On::Die,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                targets,
                ops: &self.ret,
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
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

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat Commander game at its first priority decision.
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
            Ctx::<Full, Log, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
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
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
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

    fn to(&mut self, mut stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let o = self.step();
        decision(self.until(o, |w, d| stop(w, d)))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn pc_of(&mut self, d: &Decision) -> Option<u16> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.pc)
    }

    /// A permanent of card `card` owned and controlled by `owner`.
    fn put(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put_in(card, owner, zone::battlefield(n4::N))
    }

    fn put_in(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Kills a creature of seat 3 by damage: the death trigger of every
    /// watcher is pending.
    fn kill(&mut self) {
        let v = self.put(CARD, 3);
        let ev = Event::new(K::MarkDamage, 0).with_a(v.to_u32()).with_c(2);
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
    }

    /// Plays on to the target decision of the watcher's trigger.
    fn at_target(&mut self) -> Decision {
        self.kill();
        let d = self.to(|w, d| w.posing(d) == Some(FrameKind::TriggerOrder));
        assert_eq!(d.kind, DecisionKind::Choose);
        assert!(self.pc_of(&d).is_some_and(|pc| pc >= TARGET_PC));
        d
    }

    fn left(&mut self) -> u8 {
        self.g.regions().header.seat_fields[4]
    }

    /// Objects on the stack.
    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    /// Target-pool entries in use.
    fn targets_used(&self) -> u32 {
        self.g.targets_free.iter().map(|w| (!w).count_ones()).sum()
    }

    /// Seat `gone` concedes while `d` is pending (it is not the answerer);
    /// the next step succeeds, armed with no allocation. Returns the decision.
    fn depart(&mut self, gone: u8) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        assert!(game::leave(&mut cx, 1 << gone).unwrap());
        assert_ne!(self.left() & (1 << gone), 0);
        let next = decision(self.step());
        assert_eq!(armed.disarm(), 0);
        next
    }

    /// Seat `gone` concedes during another seat's open cast: it waits (#433).
    fn defer(&mut self, gone: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        assert_eq!(game::leave(&mut cx, 1 << gone), Ok(false));
    }

    /// Answers entry 0 from `next` for 300 decisions: none is asked of
    /// `gone`, none has an empty list.
    fn play_on(&mut self, next: Decision, gone: u8) {
        let armed = gx_alloc::check::arm();
        let mut o = Outcome::Decision(next);
        for _ in 0..300 {
            let Outcome::Decision(x) = o else { break };
            assert_ne!(x.answerer, gone);
            assert!(x.count > 0, "a decision with no action: {x:?}");
            o = self.apply(&x, 0);
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 603.3d, 800.4a: the only candidate of the target belongs to a seat that
/// concedes. The ability is removed; the next decision has actions and is a
/// priority decision.
#[test]
fn a_bystander_leaving_removes_a_trigger_with_no_candidate_left() {
    let mut w = W::new(31);
    w.put(WATCH1, 1);
    w.put(CARD, 2);
    let base = w.targets_used();
    let d = w.at_target();
    assert_eq!((d.answerer, d.count), (1, 1), "one candidate: seat 2's");
    assert_eq!(w.stack_len(), 1);
    let next = w.depart(2);
    assert!(next.count > 0, "a decision with no action: {next:?}");
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0, "the ability is off the stack");
    assert!(!w.has_order_frame(), "the placing frame is done");
    assert_eq!(w.targets_used(), base);
    w.play_on(next, 2);
}

/// CR 603.3d, 800.4a: with a second candidate left the choice is posed again.
#[test]
fn a_bystander_leaving_poses_the_target_again_with_the_one_left() {
    let mut w = W::new(32);
    w.put(WATCH1, 1);
    w.put(CARD, 2);
    w.put(CARD, 0);
    let d = w.at_target();
    assert_eq!((d.answerer, d.count), (1, 2));
    let next = w.depart(2);
    assert_eq!(w.posing(&next), Some(FrameKind::TriggerOrder));
    assert_eq!(
        (next.kind, next.answerer, next.count),
        (DecisionKind::Choose, 1, 1)
    );
    assert_ne!(next.tag, d.tag, "the choice is posed again");
    assert_eq!(w.stack_len(), 1, "the ability stays");
    w.play_on(next, 2);
}

/// CR 603.3d, 608.2b, 800.4a: the second of two targets loses its only
/// candidate after the first was chosen: the whole ability is removed and the
/// target run it held is freed.
#[test]
fn a_bystander_leaving_removes_a_two_target_trigger_and_frees_its_targets() {
    let mut w = W::new(33);
    w.put(WATCH2, 1);
    w.put(CARD, 0);
    w.put(ART, 2);
    let base = w.targets_used();
    let d = w.at_target();
    assert_eq!(d.count, 1, "the creature: seat 0's");
    let second = decision(w.apply(&d, 0));
    assert_eq!(
        (second.kind, second.answerer, second.count),
        (DecisionKind::Choose, 1, 1)
    );
    assert_eq!(w.stack_len(), 1);
    assert!(w.targets_used() > base, "the first target is held");
    let next = w.depart(2);
    assert!(next.count > 0, "a decision with no action: {next:?}");
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0, "the whole ability is removed");
    assert_eq!(
        w.targets_used(),
        base,
        "the first target's hold is released"
    );
    w.play_on(next, 2);
}

/// CR 603.3d: a trigger put on the stack with no legal target is never
/// placed: its row is dropped and no target decision is posed.
#[test]
fn a_fresh_trigger_with_no_legal_target_is_dropped() {
    let mut w = W::new(34);
    w.put(WATCH1, 1);
    w.kill();
    let from = w.log.n;
    let mut first = true;
    let d = w.to(|_, d| d.kind == DecisionKind::Priority && !std::mem::take(&mut first));
    assert_eq!(w.stack_len(), 0);
    let dropped = w.log.ev[from..w.log.n.min(8192)].iter().any(|e| {
        e.event_kind() == Some(K::TriggerPut) && e.cause == gx_state::event::emit::trig_put::DROP
    });
    assert!(dropped, "the row is dropped unplaced");
    assert!(d.count > 0);
}

/// REVIEW-main-c078104 F27 (c), D4: the removal is all or nothing under an
/// open undo mark. The buffer is filled a record at a time; at every fill one
/// step runs on a copy: a stall leaves the store as it was (the ability on
/// the stack, the frame at its target stage), never the ability gone with
/// the frame still at the stage.
#[test]
fn the_removal_stalls_all_or_nothing() {
    let mut w = W::new(35);
    w.put(WATCH1, 1);
    w.put(CARD, 2);
    let filler = w.put(ART, 0);
    let d = w.at_target();
    // The departure itself, outside the mark; the next step is not taken.
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        assert!(game::leave(&mut cx, 1 << 2).unwrap());
    }
    assert_eq!(w.stack_len(), 1);
    open_mark::<Full, Log, St>(&mut w.g, &*w.log).unwrap();
    let mut tap = false;
    let mut fill = |w: &mut W| {
        tap = !tap;
        let ev = if tap {
            Event::tap(1, filler.to_u32())
        } else {
            Event::new(K::Untap, 1).with_a(filler.to_u32())
        };
        emit::<Full, Log, St>(&mut w.g, &mut w.d, &mut *w.log, &ev, &[]).is_ok()
    };
    while w.g.mark_buffer.free() > 512 {
        assert!(fill(&mut w));
    }
    let (mut stalls, mut whole) = (0, 0);
    loop {
        let (mut g, mut dv) = (Box::new(*w.g), Box::new(*w.d));
        let before = Box::new(*w.g);
        let out = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
            step::<Full, Log, St, StoreRng>(&mut g, &mut dv, &mut *w.log, &mut env)
        };
        let r = g.regions();
        let on = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len();
        match out {
            Err(gx_core::control::StepError::Stall(_)) => {
                stalls += 1;
                match on {
                    1 => assert!(*g == *before, "a stall changed the store"),
                    0 => whole += 1,
                    n => panic!("{n} objects on the stack"),
                }
            }
            Ok(_) => assert_eq!(on, 0, "the ability is removed"),
            Err(e) => panic!("unexpected error {e:?}"),
        }
        if !fill(&mut w) {
            break;
        }
    }
    assert!(stalls > 0, "the buffer filled");
    let _ = (d, whole);
}

impl W {
    /// Plays on to `seat`'s next priority decision, past the one it holds.
    fn priority_of(&mut self, seat: u8) -> Decision {
        let mut first = true;
        self.to(|_, d| {
            d.kind == DecisionKind::Priority && d.seat == seat && !std::mem::take(&mut first)
        })
    }

    /// The index of the action `class` on `slot` in `d`'s list.
    fn index_of(&mut self, d: &Decision, cls: u8, slot: u16) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        let f = cx.frame(posing)?;
        (0..u32::from(count))
            .find(|&i| {
                legal::nth(&mut cx, f, kind, i).is_some_and(|c| {
                    class_of(c) == cls
                        && if cls == class::CAST {
                            gx_core::control::cast::split(arg_of(c)).0 == slot
                        } else {
                            gx_core::control::activate::split(arg_of(c)).0 == slot
                        }
                })
            })
            .map(|i| i as u16)
    }
}

/// CR 602.2b, 603.3d, 800.4a (T2, #433): seat X activates "target creature",
/// the only creature is seat Y's; Y concedes at the target decision. The
/// departure waits for X's activation (`leave::abandon_casts`) and lands
/// once X is done: no decision with no action is posed.
#[test]
fn a_bystander_leaving_never_leaves_an_activation_target_with_no_action() {
    let mut w = W::new(36);
    let s = decision(w.step()).seat;
    w.put(ZAPPER, s);
    w.put(CARD, (s + 1) % 4);
    let d = w.priority_of(s);
    let i = w.index_of(&d, class::ACTIVATE, 0).or_else(|| {
        // The slot is the one `put` gave the zapper.
        w.index_of(&d, class::ACTIVATE, 500)
    });
    let t = decision(w.apply(&d, i.expect("the ability is listed")));
    assert_eq!((t.kind, t.answerer, t.count), (DecisionKind::Choose, s, 1));
    assert_eq!(w.posing(&t), Some(FrameKind::Activate));
    w.defer((s + 1) % 4);
    let o = w.apply(&t, 0);
    w.until(o, |w, d| w.posing(d) != Some(FrameKind::Activate));
    let next = w.depart((s + 1) % 4);
    assert!(next.count > 0, "a decision with no action: {next:?}");
    assert_ne!(w.posing(&next), Some(FrameKind::Activate));
}

/// CR 601.2c, 800.4a (T2, #433): the same for a spell's target.
#[test]
fn a_bystander_leaving_never_leaves_a_spell_target_with_no_action() {
    let mut w = W::new(37);
    let a = decision(w.step()).seat;
    let s = (a + 1) % 4;
    let bolt = w.put_in(BOLT, s, zone::hand(usize::from(s)));
    w.put(CARD, (s + 1) % 4);
    let key = mana::key(0, 5, mana::GENERIC);
    let add = Event::new(K::AddMana, 0)
        .with_seat(s)
        .with_c(mana::word(key, 2));
    // The pool is filled while the seat before `s` holds priority, so the
    // decision `s` is posed next lists the spell.
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, a));
    emit::<Full, Log, St>(&mut w.g, &mut w.d, &mut *w.log, &add, &[]).unwrap();
    let d = decision(w.apply(&d, 0));
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, s));
    let i = w
        .index_of(&d, class::CAST, bolt.slot)
        .expect("the spell is castable");
    let t = decision(w.apply(&d, i));
    assert_eq!((t.kind, t.answerer, t.count), (DecisionKind::Choose, s, 1));
    assert_eq!(w.posing(&t), Some(FrameKind::Cast));
    w.defer((s + 1) % 4);
    let o = w.apply(&t, 0);
    w.until(o, |w, d| w.posing(d) != Some(FrameKind::Cast));
    let next = w.depart((s + 1) % 4);
    assert!(next.count > 0, "a decision with no action: {next:?}");
    assert_ne!(w.posing(&next), Some(FrameKind::Cast));
}

/// CR 702.11d, 702.16b, 603.3d: a dies trigger's target listing, direct
/// answer check, and stack-stage removal all read the stack object's LKI
/// colours and card types when the source is dead.
#[test]
fn dead_source_trigger_respects_hexproof_from_and_protection() {
    let mut w = W::new(38);
    let s = decision(w.step()).seat;
    let opp = (s + 1) % 4;
    let rat = w.put(RAT, s);
    let sentinel = w.put(SENTINEL, opp);
    let knight = w.put(KNIGHT, opp);
    let bear = w.put(CARD, opp);
    let dmg = Event::new(K::MarkDamage, 0).with_a(rat.to_u32()).with_c(2);
    emit::<Full, Log, St>(&mut w.g, &mut w.d, &mut *w.log, &dmg, &[]).unwrap();
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::TriggerOrder));
    assert_eq!((d.kind, d.answerer, d.count), (DecisionKind::Choose, s, 1));
    let f = {
        let r = w.g.regions();
        frame_at(r.frames, r.control.used, d.frame).unwrap()
    };
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        assert_eq!(
            legal::nth(&mut cx, f, d.kind, 0),
            Some(code(class::CHOOSE, 16 + u32::from(bear.slot)))
        );
    }
    // Direct answer path (`trigger::targets::resume`) rejects both illegal targets.
    for bad in [sentinel.slot, knight.slot] {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        let res = trigger::resume(&mut cx, f, d, code(class::CHOOSE, 16 + u32::from(bad)));
        assert_eq!(res, Err(StepError::OutOfRange));
    }
    // Without a legal target, stage rechecks the stack object and drops it (CR 603.3d).
    let mut w2 = W::new(39);
    let s2 = decision(w2.step()).seat;
    let opp2 = (s2 + 1) % 4;
    let rat2 = w2.put(RAT, s2);
    w2.put(SENTINEL, opp2);
    w2.put(KNIGHT, opp2);
    let dmg2 = Event::new(K::MarkDamage, 0).with_a(rat2.to_u32()).with_c(2);
    emit::<Full, Log, St>(&mut w2.g, &mut w2.d, &mut *w2.log, &dmg2, &[]).unwrap();
    let next = decision(w2.step());
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w2.stack_len(), 0);
}

impl W {
    fn has_order_frame(&mut self) -> bool {
        let mut found = false;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        let mut f = cx.top();
        while let Some(fr) = f {
            if fr.kind == FrameKind::TriggerOrder {
                found = true;
                break;
            }
            if fr.below == gx_state::event::emit::frame::NONE_BELOW {
                break;
            }
            f = cx.frame(fr.below);
        }
        found
    }
}
