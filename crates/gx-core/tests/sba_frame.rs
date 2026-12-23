//! The `Sba` frame (docs/hld/09-sba.md "Pass"): gather every SBA check from
//! one state, the 704.5j choice, one event batch through `act`, and repeat
//! until a pass performs nothing (CR 704.3; D4, D21). Every engine call runs
//! armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::{
    Event, EventKind as K, emit, emit::CREATE_TOKEN, emit::EmitStore, open_mark, rollback,
};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::sba_cand::{self, counter};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const ZERO: u16 = 102;
const LEGEND: u16 = 103;
const WALKER: u16 = 104;
const BIG: u16 = 105;
/// An Aura with "enchant creature".
const AURA: u16 = 106;

/// Invented cards: a 2/2, a 0/0, a legendary 2/2, a planeswalker, a 5/5.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let creature = 1 << 3;
        let (types, supertypes, power, toughness) = match card {
            BEAR => (creature, 0, 2, 2),
            ZERO => (creature, 0, 0, 0),
            LEGEND => (creature, 1 << 1, 2, 2),
            WALKER => (1 << 11, 0, 0, 0),
            BIG => (creature, 0, 5, 5),
            AURA => {
                return Face {
                    types: 1 << 5,
                    attach: gx_view::ce::part::attach::AURA,
                    enchant: creature,
                    name: card as u32,
                    ..Face::default()
                };
            }
            _ => return Face::default(),
        };
        Face {
            types,
            supertypes,
            power,
            toughness,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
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

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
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
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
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

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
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

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Whether a `StepBegin` was logged since row `from`.
    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` onto the battlefield under `owner`; `flags` 1 makes a token.
    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Logged rows of `kind` since row `from`.
    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }
}

fn damage(o: ObjRef, n: u32, deathtouch: bool) -> Event {
    Event::new(K::MarkDamage, 0)
        .with_a(o.to_u32())
        .with_c(n)
        .with_flags(deathtouch as u8)
}

fn counters(o: ObjRef, id: u8, n: u32) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(o.to_u32())
        .with_c(id as u32 | n << 8)
}

/// CR 704.5g: lethal damage destroys (a `Destroy` move, so regeneration
/// could apply, 704.5g vs 704.5f); CR 704.5f: toughness 0 is a plain move.
#[test]
fn sba_lethal_damage_and_zero_toughness() {
    let mut w = W::new(1);
    let bear = w.create(BEAR, 0, 0);
    let zero = w.create(ZERO, 1, 0);
    w.em(damage(bear, 2, false));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(bear), zone::graveyard(0));
    assert_eq!(w.zone(zero), zone::graveyard(1));
    let causes: Vec<u8> = w.rows(from, K::ZoneMove).map(|e| e.cause).collect();
    assert!(causes.contains(&(Cause::Destroy as u8)), "{causes:?}");
    assert!(causes.contains(&(Cause::Sba as u8)), "{causes:?}");
}

/// CR 704.3, D21: every action of a pass is one event batch: a seat at 0
/// life and a dying creature in one check (the departure tail follows), plus 704.5h deathtouch, 704.5i
/// loyalty and 704.5q counters, all from one state.
#[test]
fn sba_simultaneous_actions_share_one_batch() {
    let mut w = W::new(2);
    let bear = w.create(BEAR, 0, 0);
    let big = w.create(BIG, 1, 0);
    let walker = w.create(WALKER, 2, 0);
    let kept = w.create(BIG, 2, 0);
    w.em(damage(bear, 3, false));
    w.em(damage(big, 1, true));
    w.em(counters(kept, counter::PLUS_ONE, 2));
    w.em(counters(kept, counter::MINUS_ONE, 1));
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    for o in [bear, big] {
        assert_eq!(
            w.zone(o),
            zone::graveyard(w.g.slots[o.slot as usize].owner() as usize)
        );
    }
    assert!(w.zone(walker) != zone::battlefield(n4::N), "704.5i");
    let s = &w.g.slots[kept.slot as usize];
    assert_eq!(
        sba_cand::counters_in(&w.g.counter_spill, s, counter::PLUS_ONE),
        1,
        "704.5q"
    );
    assert_eq!(
        sba_cand::counters_in(&w.g.counter_spill, s, counter::MINUS_ONE),
        0,
        "704.5q"
    );
    let left = w.g.regions().header.seat_fields[4];
    assert_eq!(left & 1 << 3, 1 << 3, "704.5a");
    // One batch: the first pass's moves, removals and the seat loss; seat
    // 3's twelve cards cease to exist as it leaves (800.4a) in the next
    // batch, staged from the store's left flags (F23).
    let leaves = w.rows(from, K::SeatLeaves).next().copied().unwrap();
    let cease: Vec<u16> = w
        .rows(from, K::ZoneMove)
        .filter(|e| e.cause == Cause::Cease as u8)
        .map(|e| e.batch)
        .collect();
    assert_eq!(cease.len(), 12, "800.4a");
    assert!(cease.iter().all(|&b| b > leaves.batch), "{cease:?}");
    let batch: Vec<u16> = w
        .rows(from, K::ZoneMove)
        .filter(|e| e.cause != Cause::Cease as u8)
        .chain(w.rows(from, K::RemoveCounters))
        .map(|e| e.batch)
        .collect();
    assert_eq!(batch.len(), 5);
    assert!(
        batch.iter().all(|&b| b == leaves.batch),
        "{batch:?} vs {}",
        leaves.batch
    );
}

/// CR 704.5j: the controller of two legends with one name chooses one to
/// keep; the other goes to the graveyard. The `Sba` frame poses the choice.
#[test]
fn sba_legend_rule_is_a_choice() {
    let mut w = W::new(3);
    let a = w.create(LEGEND, 1, 0);
    let b = w.create(LEGEND, 1, 0);
    let other = w.create(LEGEND, 2, 0);
    let armed = gx_alloc::check::arm();
    let o = w.next_check();
    let Outcome::Decision(d) = o else {
        panic!("{o:?}");
    };
    assert_eq!(w.posing(&d), Some(FrameKind::Sba));
    assert_eq!((d.seat, d.kind, d.count), (1, DecisionKind::Choose, 2));
    let o = w.apply(&d, 1);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(o, Outcome::Decision(_)));
    assert_eq!(w.zone(a), zone::graveyard(1), "not kept");
    assert_eq!(w.zone(b), zone::battlefield(n4::N), "kept");
    assert_eq!(
        w.zone(other),
        zone::battlefield(n4::N),
        "another controller's"
    );
}

/// CR 704.3: the loop repeats until a pass performs nothing: a 0/0 token
/// goes to the graveyard (704.5f), and the next pass makes it cease (704.5d).
#[test]
fn sba_repeat_until_nothing_happens() {
    let mut w = W::new(4);
    let token = w.create(ZERO, 0, CREATE_TOKEN);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(token), zone::NONE);
    let moves: Vec<(u8, u16)> = w
        .rows(from, K::ZoneMove)
        .map(|e| (e.cause, e.batch))
        .collect();
    assert_eq!(moves.len(), 2, "{moves:?}");
    assert_eq!(moves[0].0, Cause::Sba as u8);
    assert_eq!(moves[1].0, Cause::Cease as u8);
    assert_ne!(moves[0].1, moves[1].1, "two passes, two batches");
}

/// D6: rolling back over a pass restores the board, and the next check
/// performs the same pass again.
#[test]
fn sba_rollback_restores_the_pass() {
    let mut w = W::new(5);
    let bear = w.create(BEAR, 0, 0);
    w.em(damage(bear, 2, false));
    let armed = gx_alloc::check::arm();
    let h = open_mark::<Full, dyn FullLog, St>(&mut w.g, &*w.log).unwrap();
    w.next_check();
    assert_eq!(w.zone(bear), zone::graveyard(0));
    rollback::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, h, &mut [], &[]).unwrap();
    assert_eq!(w.zone(bear), zone::battlefield(n4::N));
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(bear), zone::graveyard(0));
}

/// No SBA check has candidates: the pass is one summary compare and no
/// `Sba` frame is pushed (09 "Cost").
#[test]
fn sba_nothing_to_do_pushes_no_frame() {
    let mut w = W::new(6);
    w.create(BEAR, 0, 0);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    let sba = FrameKind::Sba as u8;
    let pushes = w
        .rows(from, K::FramePush)
        .filter(|e| e.c() & 0xff == sba as u32)
        .count();
    assert_eq!(pushes, 0);
}

/// CR 704.3, 704.5g, 704.5m: two dependent actions. A creature with lethal
/// damage is destroyed in the first pass; only then is the Aura on it
/// attached to nothing, so the second pass puts the Aura into its owner's
/// graveyard; a third pass finds nothing.
#[test]
fn sba_second_pass_sees_what_the_first_caused() {
    let mut w = W::new(7);
    let bear = w.create(BEAR, 0, 0);
    let aura = w.create(AURA, 1, 0);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(bear.to_u32()));
    w.em(damage(bear, 2, false));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(bear), zone::graveyard(0), "704.5g");
    assert_eq!(w.zone(aura), zone::graveyard(1), "704.5m, to its owner's");
    let moves: Vec<(u16, u16)> = w
        .rows(from, K::ZoneMove)
        .map(|e| ((e.a & 0xffff) as u16, e.batch))
        .collect();
    assert_eq!(moves.len(), 2, "{moves:?}");
    assert_eq!(moves[0].0, bear.slot, "the creature first");
    assert_eq!(moves[1].0, aura.slot, "the Aura in the next pass");
    assert_ne!(moves[0].1, moves[1].1, "two passes, two batches");
}

/// CR 704.5j (#642 option A, #771): two legends in slots 7 and 9 list
/// `CHOOSE | 23` and `CHOOSE | 25` (`OBJECT_BASE + slot`), bare `CHOOSE | 7`
/// is `Err(StepError::OutOfRange)`, and `CHOOSE | 23` keeps slot 7.
#[test]
fn sba_legend_choice_uses_object_base() {
    use gx_core::control::{StepError, sba};
    use gx_core::legal::operand::OBJECT_BASE;
    use gx_core::legal::{Sink, class, code};

    let mut w = W::new(8);
    // Replace slots 7 and 9 (seat 0's deck cards) with two legends on the
    // battlefield controlled by seat 0.
    for slot in [7u16, 9u16] {
        w.g.slots[usize::from(slot)].card = LEGEND;
        let inc = w.g.slots[usize::from(slot)].incarnation;
        let o = ObjRef {
            slot,
            incarnation: inc,
        };
        w.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Effect,
        ));
        w.g.slots[usize::from(slot)].set_controller(0);
    }

    let armed = gx_alloc::check::arm();
    let o = w.next_check();
    let Outcome::Decision(d) = o else {
        panic!("expected legend choice, got {o:?}");
    };
    assert_eq!(w.posing(&d), Some(FrameKind::Sba));
    let mut buf = [0u32; 4];
    let n = {
        let mut s = Sink::all(&mut buf);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::enumerate(&mut cx, f, d.kind, &mut s);
        s.count() as usize
    };
    let rejected = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        sba::resume(&mut cx, f, d, code(class::CHOOSE, 7))
    };
    let after = w.apply(&d, 0);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(
        &buf[..n],
        &[
            code(class::CHOOSE, OBJECT_BASE + 7),
            code(class::CHOOSE, OBJECT_BASE + 9),
        ],
        "legend choice must list slot + OBJECT_BASE (23, 25)"
    );
    assert_eq!(
        rejected,
        Err(StepError::OutOfRange),
        "bare slot 7 must be rejected as OutOfRange"
    );
    assert!(matches!(after, Outcome::Decision(_)));
    assert_eq!(w.g.slots[7].zone, zone::battlefield(n4::N), "slot 7 kept");
    assert_eq!(
        w.g.slots[9].zone,
        zone::graveyard(0),
        "slot 9 sent to graveyard"
    );
}
