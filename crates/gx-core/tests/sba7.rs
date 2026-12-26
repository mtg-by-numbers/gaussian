//! The state-based check and its neighbours on the paths every game runs
//! (09 "Pass",
//! 07 "Shield lifetime"). Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::layout::types;
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, cast, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_prog::casting::{self, Casting};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, mana_bit};
use gx_state::event::{Event, EventKind as K, designation, emit, emit::EmitStore, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;
use gx_view::sba_cand::{self, counter};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const GRAVE_WARDEN: u16 = 102;
const DUAL_STONE: u16 = 103;
const NOBODY_LOSES: u16 = stub::NOBODY_LOSES;
const NOT_DESTROYED: u16 = stub::NOT_DESTROYED;

const WARDEN_ROUTINE: u16 = 7;
const RED_COST: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 0];
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KR: [u32; 1] = [RED];
const KG: [u32; 1] = [GREEN];
/// "Pay half your life" (CR 119.4): the stone's green ability costs it, so a
/// payment window lists that ability whatever the locked total needs.
const LIFE: [Leg; 1] = [Leg {
    kind: gx_prog::spell_legs::LIFE_HALF,
    n: 0,
    filter: gx_prog::filter::Filter::ANY,
}];
const FLASHBACK: [Casting; 1] = [Casting {
    flags: casting::flag::FLASHBACK | casting::flag::PRINTED,
    pips: [0; 8],
    ..Casting::NONE
}];

/// Invented cards: a 2/2, a flashback commander costing `{R}`, a dual mana
/// stone (`{T}: add {R}; {T}: add {G}`), a stub "players can't lose"
/// artifact, and a 2/2 stub "if this would be destroyed, it isn't".
struct Cards {
    spell: [Op; 2],
    add: [Op; 3],
}

impl Cards {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add }
    }

    fn warden_spell(&self) -> Spell<'_> {
        Spell {
            cost: RED_COST,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: WARDEN_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn stone_ability(&self, i: u8) -> Option<Ability<'_>> {
        let (consts, routine, costs): (&[u32], u16, &[Leg]) = match i {
            0 => (&KR, 20, &[]),
            1 => (&KG, 21, &LIFE),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let card_types = match card {
            BEAR | GRAVE_WARDEN | NOT_DESTROYED => types::CREATURE,
            _ => types::ARTIFACT,
        };
        let pt = if card_types == types::ARTIFACT { 0 } else { 2 };
        Face {
            types: card_types,
            power: pt,
            toughness: pt,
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
    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == GRAVE_WARDEN).then(|| self.warden_spell())
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine == WARDEN_ROUTINE).then(|| self.warden_spell())
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        (card == DUAL_STONE)
            .then(|| self.stone_ability(i))
            .flatten()
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (0..2)
            .filter_map(|i| self.stone_ability(i))
            .find(|a| a.effect.routine == routine)
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        if card == GRAVE_WARDEN && face == 0 {
            &FLASHBACK
        } else {
            &[]
        }
    }
}

static PROG: LazyLock<Cards> = LazyLock::new(Cards::new);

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
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        if m.ring_tail <= self.n as u64 {
            Ok(())
        } else {
            Err(FullLogError::Ahead {
                mark: m.ring_tail,
                tail: self.n as u64,
            })
        }
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.check(m)?;
        self.n = m.ring_tail as usize;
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
        let mut env = Env::new(&mut src, &*PROG, &mut *w.x);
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
        let mut env = Env::new(&mut src, &*PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*PROG, &mut *self.x);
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

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap()
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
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

impl W {
    fn live(&mut self, seat: u8) -> bool {
        self.g.regions().header.seat_fields[4] & 1 << seat == 0
    }

    fn obj(&self, slot: u16) -> ObjRef {
        ObjRef {
            slot,
            incarnation: self.g.slots[slot as usize].incarnation,
        }
    }

    /// Moves every card of seat `s`'s library to exile.
    fn empty_library(&mut self, s: usize) {
        while let Some(i) = self.g.slots.iter().position(|x| x.zone == zone::library(s)) {
            let o = self.obj(i as u16);
            self.em(Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::exile(n4::N), Pos::Top),
                Cause::Effect,
            ));
        }
    }

    fn mv(&mut self, o: ObjRef, to: u8) -> ObjRef {
        self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
        self.obj(o.slot)
    }

    fn shield(&mut self, k: usize, recipient: u32, source: u32) {
        self.g.shields[k] = Shield {
            recipient,
            source,
            remaining: 3,
            ..Shield::ZERO
        };
        self.g.shields_free[k / 32] &= !(1 << (k % 32));
    }

    fn shield_free(&self, k: usize) -> bool {
        self.g.shields_free[k / 32] & 1 << (k % 32) != 0
    }
}

fn damage(o: ObjRef, n: u32) -> Event {
    Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n)
}

fn counters(o: ObjRef, id: u8, n: u32) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(o.to_u32())
        .with_c(id as u32 | n << 8)
}

/// CR 704.3, 704.5a, 800.4a (F23): a `SeatLeaves` that a replacement drops
/// ceases nothing and ends nothing: the seat at 0 life is still in the
/// game, owns all its cards, and no `GameOver` is written.
#[test]
fn a_dropped_seat_leaves_ceases_nothing() {
    let mut w = W::new(11);
    w.create(NOBODY_LOSES, 0, 0);
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(3), "the loss was dropped");
    let cease = w
        .rows(from, K::ZoneMove)
        .filter(|e| e.cause == Cause::Cease as u8)
        .count();
    assert_eq!(cease, 0, "800.4a ran for a seat still in the game");
    assert_eq!(w.rows(from, K::GameOver).count(), 0);
    assert!(w.g.slots.iter().any(|s| s.zone == zone::library(3)));
}

/// CR 704.3, 800.4a: a seat that does leave gets its departure tail in a
/// second batch, after the batch that holds `SeatLeaves` and the pass's
/// object actions.
#[test]
fn a_departure_tail_follows_the_seat_leaves_batch() {
    let mut w = W::new(12);
    let bear = w.create(BEAR, 1, 0);
    w.em(damage(bear, 2));
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3));
    let leaves = w.rows(from, K::SeatLeaves).next().copied().unwrap();
    let dies = w
        .rows(from, K::ZoneMove)
        .find(|e| e.cause == Cause::Destroy as u8)
        .copied()
        .unwrap();
    assert_eq!(dies.batch, leaves.batch, "704.3: one batch");
    let cease: Vec<u16> = w
        .rows(from, K::ZoneMove)
        .filter(|e| e.cause == Cause::Cease as u8)
        .map(|e| e.batch)
        .collect();
    assert_eq!(cease.len(), 12, "800.4a");
    assert!(cease.iter().all(|&b| b != leaves.batch), "{cease:?}");
}

/// CR 704.5b (F23): the drew-from-empty flag is cleared at the check even
/// when the loss is dropped, so the seat does not lose later, once the
/// effect is gone.
#[test]
fn drew_empty_is_cleared_when_the_loss_is_dropped() {
    let mut w = W::new(13);
    let stub = w.create(NOBODY_LOSES, 0, 0);
    w.empty_library(1);
    w.em(Event::draw(0, 1, 0));
    assert_ne!(w.g.seats[1].flags & zone::DREW_EMPTY, 0);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(1));
    assert_eq!(w.g.seats[1].flags & zone::DREW_EMPTY, 0, "704.5b");
    let checked = w.rows(from, K::SbaChecked).next().copied().unwrap();
    assert_eq!(checked.a, 1 << 1);
    w.mv(stub, zone::graveyard(0));
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(1), "a seat that could not lose does not lose later");
}

/// CR 704.3, 704.5q (F23): a creature with lethal damage whose destroy is
/// replaced away still loses its +1/+1 and -1/-1 counters in the same pass.
#[test]
fn a_creature_not_destroyed_still_loses_its_counters() {
    let mut w = W::new(14);
    let c = w.create(NOT_DESTROYED, 0, 0);
    w.em(counters(c, counter::PLUS_ONE, 1));
    w.em(counters(c, counter::MINUS_ONE, 1));
    w.em(damage(c, 2));
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(c), zone::battlefield(n4::N), "not destroyed");
    let s = &w.g.slots[c.slot as usize];
    for id in [counter::PLUS_ONE, counter::MINUS_ONE] {
        assert_eq!(
            sba_cand::counters_in(&w.g.counter_spill, s, id),
            0,
            "704.5q"
        );
    }
}

/// CR 903.9a, 704.6d (F23): the clear of an offered return rides in the
/// batch that moves the commander, not in a write before it.
#[test]
fn the_return_clear_rides_with_its_move() {
    let mut w = W::new(15);
    let cmd = w.create(BEAR, 0, 0);
    w.em(Event::new(K::Designate, 0)
        .with_a(cmd.to_u32())
        .with_seat(15)
        .with_c(u32::from(designation::COMMANDER) | 1 << 8));
    w.em(damage(cmd, 2));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let o = w.next_check();
    let Outcome::Decision(d) = o else {
        panic!("{o:?}");
    };
    assert_eq!(w.posing(&d), Some(FrameKind::Sba));
    assert_eq!(
        w.rows(from, K::Undesignate).count(),
        0,
        "nothing before the batch"
    );
    w.apply(&d, 1);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(cmd), zone::command(n4::N));
    let home = w
        .rows(from, K::ZoneMove)
        .find(|e| e.a & 0xffff == u32::from(cmd.slot) && e.cause == Cause::Sba as u8)
        .copied();
    let undo = w.rows(from, K::Undesignate).next().copied().unwrap();
    assert_eq!(Some(undo.batch), home.map(|e| e.batch), "{home:?}");
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn mana_code(slot: u16, i: u8) -> u32 {
    code(class::MANA, activate::operand(slot, i))
}

/// CR 903.9a, 734 (F20): a commander cast from its graveyard before the check
/// through `apply` decisions clears its pending return in the `PushSpell`
/// batch; rolling the cast back (CR 734) restores the pending return flag
/// and the graveyard zone, and a committed cast clears it.
#[test]
fn a_cast_clears_a_pending_return() {
    let mut w = W::new(16);
    let o = w.step();
    w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 0);
    let dual = w.create(DUAL_STONE, 0, 0);
    let cmd = w.create(GRAVE_WARDEN, 0, 0);
    w.em(Event::new(K::Designate, 0)
        .with_a(cmd.to_u32())
        .with_seat(15)
        .with_c(u32::from(designation::COMMANDER) | 1 << 8));
    let cmd = w.mv(cmd, zone::graveyard(0));
    // Re-pose seat 0's open priority decision (whose LOOP_DONE is set) so its
    // legal list sees the graveyard commander and the mana stone before SBA.
    w.g.control.flags &= !emit::DECISION_PENDING;
    legal::clear_tag(&mut w.x.legal_tag);
    let bit = emit::commander::return_bit(0);
    assert_ne!(emit::commander::flags(&w.g.seats[0]) & bit, 0, "pending");
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    // 1. Cast via `apply`, then the dual stone is tapped for something else in the
    //    middle of the payment ({G} is not listed: it loses the payment), so {R}
    //    cannot be paid and the cast rolls back (CR 734).
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0));
    let at = w.find(&d, class::CAST).expect("graveyard cast listed");
    assert_eq!(cast::split(arg_of(w.code(&d, at))).0, cmd.slot);
    let win = decision(w.apply(&d, at));
    assert_eq!(win.kind, DecisionKind::Choose, "mana window");
    assert_eq!(w.zone(cmd), zone::stack(n4::N));
    assert_eq!(emit::commander::flags(&w.g.seats[0]) & bit, 0, "903.9a");
    let push = w.rows(from, K::PushSpell).next().copied().unwrap();
    let undo = w.rows(from, K::Undesignate).next().copied().unwrap();
    assert_eq!(push.batch, undo.batch);
    assert_eq!(w.index_of(&win, mana_code(dual.slot, 1)), None, "{{G}}");
    w.em(Event::tap(0, dual.to_u32()));
    w.g.control.flags &= !emit::DECISION_PENDING;
    legal::clear_tag(&mut w.x.legal_tag);
    let after_rb = decision(w.step());
    assert_eq!((after_rb.kind, after_rb.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.zone(cmd), zone::graveyard(0), "734: back in graveyard");
    assert_ne!(
        emit::commander::flags(&w.g.seats[0]) & bit,
        0,
        "734: pending return restored"
    );
    assert_eq!(w.rows(from, K::PushSpell).count(), 0, "734: push undone");
    assert_eq!(w.rows(from, K::Undesignate).count(), 0, "734: clear undone");
    // 2. Cast again via `apply` and pay {R} to commit.
    let at = w.find(&after_rb, class::CAST).expect("cast offered again");
    let win = decision(w.apply(&after_rb, at));
    assert_eq!(win.kind, DecisionKind::Choose, "mana window");
    let red = w.index_of(&win, mana_code(dual.slot, 0)).expect("{R}");
    let p = decision(w.apply(&win, red));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.zone(cmd), zone::stack(n4::N));
    assert_eq!(emit::commander::flags(&w.g.seats[0]) & bit, 0, "903.9a");
    let push = w.rows(from, K::PushSpell).next().copied().unwrap();
    let undo = w.rows(from, K::Undesignate).next().copied().unwrap();
    assert_eq!(push.batch, undo.batch);
}

/// CR 514.2, 615.1 (f7b03ba F14): a prevention shield made this turn is
/// gone by the next turn: cleanup ends it with `ShieldEnd` in the same
/// batch as `ClearDamage`.
#[test]
fn a_shield_ends_at_cleanup() {
    let mut w = W::new(17);
    let bear = w.create(BEAR, 0, 0);
    w.em(damage(bear, 1));
    w.shield(0, bear.to_u32(), bear.to_u32());
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let o = w.step();
    w.until(o, |w, _| w.rows(from, K::TurnBegin).count() > 0);
    assert_eq!(armed.disarm(), 0);
    assert!(w.shield_free(0));
    assert_eq!(w.g.shields[0].remaining, 0, "a freed row is zero");
    assert_eq!(w.g.shields[0].recipient, 0);
    let end = w.rows(from, K::ShieldEnd).next().copied().unwrap();
    let clear = w.rows(from, K::ClearDamage).next().copied().unwrap();
    assert_eq!(end.batch, clear.batch, "514.2: one cleanup batch");
}

/// CR 800.4a (f7b03ba F14): a shield whose recipient leaves the game ends
/// with the departure; another seat's shield stays.
#[test]
fn a_shield_ends_when_its_recipient_leaves() {
    let mut w = W::new(18);
    let bear = w.create(BEAR, 0, 0);
    w.shield(0, 3, bear.to_u32());
    w.shield(1, bear.to_u32(), bear.to_u32());
    w.em(Event::lose_life(0, 3, 20, 0));
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3));
    assert!(w.shield_free(0), "the leaver's shield");
    assert!(!w.shield_free(1), "seat 0's shield");
}

/// CR 800.4a, 615.1: a shield whose recipient is a creature owned by the
/// leaver ends on departure even when another seat controls the creature.
#[test]
fn a_shield_on_a_leavers_creature_ends_under_another_controller() {
    let mut w = W::new(19);
    let other = w.create(BEAR, 0, 0);
    let owned = w.create(BEAR, 3, 0);
    w.g.slots[owned.slot as usize].set_controller(0);
    assert_eq!(w.g.slots[owned.slot as usize].owner(), 3);
    assert_eq!(w.g.slots[owned.slot as usize].controller(), 0);
    w.shield(0, owned.to_u32(), other.to_u32());
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3));
    assert_eq!(w.zone(owned), zone::NONE, "800.4a: owned permanent ceases");
    assert!(
        w.shield_free(0),
        "800.4a, 615.1: recipient-owner shield ends"
    );
    assert_eq!(w.g.shields[0].remaining, 0);
    let end = w.rows(from, K::ShieldEnd).next().copied().unwrap();
    assert_eq!(end.c(), 0);
}

/// CR 800.4a, 615.1: a shield on another seat's creature whose source is
/// owned by the leaver stays after the departure (resolved effects last).
#[test]
fn a_shield_with_a_leaver_owned_source_alone_stays() {
    let mut w = W::new(20);
    let bear0 = w.create(BEAR, 0, 0);
    let bear3 = w.create(BEAR, 3, 0);
    w.shield(0, bear0.to_u32(), bear3.to_u32());
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3));
    assert_eq!(w.zone(bear3), zone::NONE, "800.4a: source ceases");
    assert!(
        !w.shield_free(0),
        "800.4a, 615.1: source owner alone ends nothing"
    );
    assert_eq!(w.g.shields[0].remaining, 3);
    assert_eq!(w.rows(from, K::ShieldEnd).count(), 0);
}

/// CR 800.4a, 615.1: a seat that is not a leaver leaves its shields alone
/// when another seat leaves, whether the recipient is the seat or its object.
#[test]
fn a_non_leavers_shields_stay_on_another_seats_departure() {
    let mut w = W::new(21);
    let bear0 = w.create(BEAR, 0, 0);
    let bear1 = w.create(BEAR, 1, 0);
    w.shield(0, 1, bear0.to_u32());
    w.shield(1, bear1.to_u32(), bear1.to_u32());
    w.shield(2, 3, bear0.to_u32());
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3));
    assert!(w.live(1));
    assert!(!w.shield_free(0), "non-leaver seat's shield stays");
    assert_eq!(w.g.shields[0].remaining, 3);
    assert!(!w.shield_free(1), "non-leaver creature's shield stays");
    assert_eq!(w.g.shields[1].remaining, 3);
    assert!(w.shield_free(2), "leaver seat's shield ends");
    let ends: Vec<u32> = w.rows(from, K::ShieldEnd).map(|e| e.c()).collect();
    assert_eq!(ends, [2]);
}
