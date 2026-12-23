//! The attacking seat divides a blocked attacker's combat damage (CR 510.1c,
//! 702.19b, 702.19d, 702.2c; docs/hld/10-combat.md "Damage assignment
//! shape"): a sequential `Choose` of an amount per blocker, at most P+1
//! options each, posed only where a real choice exists, and every
//! assignment of the step in one damage batch (510.2). Before the change
//! the division was automatic: lethal in block order, the rest to the last
//! blocker, a trampler's excess always to what it attacks. Every engine
//! call runs armed with zero allocations.

#![allow(dead_code)]

gx_alloc::install!();

use gx_core::control::combat::assign;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{class, class_of, code};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const OX: u16 = 102;
const GIANT: u16 = 103;
const WALKER: u16 = 104;
const STOMPER: u16 = 105;
const PUP: u16 = 106;
/// A 6/6 trampler with trample over planeswalkers.
const OVER: u16 = 107;
/// An artifact whose static removes the planeswalker type from every
/// permanent (layer 4).
const ERASER: u16 = 120;

const ERASE: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];

/// Invented cards.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness, keywords) = match card {
            BEAR => (1 << 3, 2, 2, 0),
            OX => (1 << 3, 4, 4, 0),
            GIANT => (1 << 3, 5, 5, 0),
            WALKER => (1 << 11, 0, 0, 0),
            STOMPER => (1 << 3, 6, 6, kw::TRAMPLE),
            PUP => (1 << 3, 2, 2, kw::TRAMPLE),
            OVER => (1 << 3, 6, 6, kw::TRAMPLE),
            ERASER => (1, 0, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            keywords,
            name: card as u32,
            trample_over_planeswalkers: card == OVER,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == ERASER { &ERASE } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 1 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L4,
            op: Op::RemoveTypes,
            arg: 1 << 11,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: 1 << 11,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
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

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` onto the battlefield under `owner`, not summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn damage(&self, o: ObjRef) -> u16 {
        self.g.slots[o.slot as usize].damage
    }

    /// Logged rows of `kind` since row `from`.
    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }

    /// Combat damage dealt to `to` since row `from`.
    fn dealt_to(&self, from: usize, to: u32) -> u32 {
        self.rows(from, K::DamageDealt)
            .filter(|e| e.b == to)
            .map(|e| e.c())
            .sum()
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn life(&self, s: usize) -> i32 {
        self.g.seats[s].life
    }

    /// Passes (entry 0) until a decision of `kind`.
    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    /// The decision's legal codes.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    /// The pending division of the damage choice `d` (`assign::division`).
    fn division_of(&mut self, d: &Decision) -> Option<assign::Division> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame)?;
        assign::division(&mut cx, f)
    }

    /// The default amount of the damage choice `d` (today's division).
    fn default_of(&mut self, d: &Decision) -> Option<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame)?;
        assign::default_amount(&mut cx, f)
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }

    /// Declares `o` attacking `t` (a seat, or `TARGET_OBJ + slot`), then DONE.
    fn attack(&mut self, o: ObjRef, t: u32) -> Outcome {
        let d = self.to(DecisionKind::DeclareAttackers);
        let want = self
            .codes(&d)
            .iter()
            .position(|&c| {
                class_of(c) == class::ATTACK && (c & 0xFF_FFFF) == ((o.slot as u32) << 12 | t)
            })
            .expect("attack offered");
        let Outcome::Decision(d) = self.apply(&d, want as u16) else {
            panic!("no decision")
        };
        let done = self.codes(&d).len() - 1;
        self.apply(&d, done as u16)
    }

    /// Declares each of `blockers` on the one attacker, in order, then DONE.
    fn block_with(&mut self, o: Outcome, blockers: &[ObjRef]) -> Outcome {
        let mut o = self.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
        for b in blockers {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let want = self
                .codes(&d)
                .iter()
                .position(|&c| {
                    class_of(c) == class::BLOCK && (c & 0xFF_FFFF) >> 12 == b.slot as u32
                })
                .expect("block offered");
            o = self.apply(&d, want as u16);
        }
        match o {
            Outcome::Decision(d) if d.kind == DecisionKind::DeclareBlockers => {
                let done = self
                    .codes(&d)
                    .iter()
                    .position(|&c| class_of(c) == class::DONE)
                    .expect("done");
                self.apply(&d, done as u16)
            }
            o => o,
        }
    }

    /// Passes to the next damage `Choose` (`Some`), or to the end of combat
    /// with none posed (`None`).
    fn choice(&mut self, o: Outcome) -> (Option<Decision>, Outcome) {
        let armed = gx_alloc::check::arm();
        let o = self.until(o, |w, d| {
            (d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose))
                || (d.kind != DecisionKind::DeclareBlockers && w.rows_in_combat() == 0)
        });
        assert_eq!(armed.disarm(), 0);
        match o {
            Outcome::Decision(d) if d.kind == DecisionKind::Choose && self.rows_in_combat() > 0 => {
                (Some(d), o)
            }
            _ => (None, o),
        }
    }

    /// Answers the damage choice `d` with `amount`.
    fn answer(&mut self, d: &Decision, amount: u32) -> Outcome {
        let i = self
            .codes(d)
            .iter()
            .position(|&c| c == code(class::CHOOSE, amount))
            .unwrap_or_else(|| panic!("{amount} not offered"));
        let armed = gx_alloc::check::arm();
        let o = self.apply(d, i as u16);
        assert_eq!(armed.disarm(), 0);
        o
    }

    /// Passes until the combat table is empty again (511.3).
    fn finish(&mut self, o: Outcome) {
        let (c, _) = self.choice(o);
        assert!(c.is_none(), "an unexpected damage choice");
    }

    /// Gives `o` `n` loyalty counters (CR 306.5b).
    fn loyalty(&mut self, o: ObjRef, n: u32) {
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(gx_view::sba_cand::counter::LOYALTY as u32 | n << 8);
        self.em(ev);
    }
}

/// The first opponent of `a` in seat order.
fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

fn amounts(lo: u32, hi: u32) -> Vec<u32> {
    (lo..=hi).map(|v| code(class::CHOOSE, v)).collect()
}

/// A 5-power attacker blocked by a 2/2, then a 4/4.
fn giant_double_blocked(seed: u64) -> (W, u8, ObjRef, ObjRef, ObjRef, Outcome) {
    let mut w = W::new(seed);
    let a = w.active();
    let def = next(a);
    let giant = w.create(GIANT, a);
    let bear = w.create(BEAR, def);
    let ox = w.create(OX, def);
    let o = w.attack(giant, u32::from(def));
    let o = w.block_with(o, &[bear, ox]);
    (w, a, giant, bear, ox, o)
}

/// CR 510.1c: with two blockers the attacking seat chooses the first
/// blocker's amount, 0 to the power (P+1 options; the pinned rules have no
/// damage assignment order), and the last takes the rest. An uneven split
/// (1 and 4) kills the second blocker and spares the first; every
/// assignment of the step is one batch (510.2).
#[test]
fn two_blockers_divide_as_the_attacking_seat_chooses() {
    let (mut w, a, giant, bear, ox, o) = giant_double_blocked(41);
    let (d, _) = w.choice(o);
    let d = d.expect("a damage choice");
    assert_eq!((d.seat, d.answerer), (a, a), "the attacker's controller");
    assert_eq!(w.codes(&d), amounts(0, 5));
    let from = w.log.n;
    let o = w.answer(&d, 1);
    w.finish(o);
    assert_eq!(w.dealt_to(from, bear.to_u32()), 1);
    assert_eq!(w.dealt_to(from, ox.to_u32()), 4);
    assert_eq!(w.zone(ox), zone::graveyard(next(a) as usize));
    assert_eq!(w.zone(bear), zone::battlefield(n4::N));
    let batches: Vec<u16> = w.rows(from, K::DamageDealt).map(|e| e.batch).collect();
    assert_eq!(batches.len(), 4, "two from the attacker, one per blocker");
    assert!(
        batches.iter().all(|&b| b == batches[0]),
        "one batch: {batches:?}"
    );
    assert_eq!(w.zone(giant), zone::graveyard(a as usize));
}

/// The decision's default is today's division: lethal to each blocker but
/// the last in block order, the rest to the last.
#[test]
fn the_default_division_is_lethal_in_block_order() {
    let (mut w, _, _, bear, ox, o) = giant_double_blocked(42);
    let (d, _) = w.choice(o);
    let d = d.expect("a damage choice");
    assert_eq!(w.default_of(&d), Some(2));
    let from = w.log.n;
    let o = w.answer(&d, 2);
    w.finish(o);
    assert_eq!(w.dealt_to(from, bear.to_u32()), 2);
    assert_eq!(w.dealt_to(from, ox.to_u32()), 3);
    assert_eq!(w.damage(ox), 3);
}

/// CR 510.1c: one blocker takes all the damage; no decision is posed.
#[test]
fn one_blocker_poses_no_choice() {
    let mut w = W::new(43);
    let a = w.active();
    let def = next(a);
    let giant = w.create(GIANT, a);
    let ox = w.create(OX, def);
    let o = w.attack(giant, u32::from(def));
    let o = w.block_with(o, &[ox]);
    let from = w.log.n;
    w.finish(o);
    assert_eq!(w.dealt_to(from, ox.to_u32()), 5);
}

/// CR 702.19b: a trampler assigns lethal to its blocker first; the seat then
/// chooses how much of the rest also goes on the blocker, from "all the
/// excess to the player" (the first option and the default) upward. All 6
/// on the 2/2 leaves the player's life alone.
#[test]
fn a_trampler_may_put_more_than_lethal_on_its_blocker() {
    let mut w = W::new(44);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let bear = w.create(BEAR, def);
    let o = w.attack(st, u32::from(def));
    let o = w.block_with(o, &[bear]);
    let (d, _) = w.choice(o);
    let d = d.expect("a damage choice");
    assert_eq!(w.codes(&d), amounts(2, 6));
    assert_eq!(w.default_of(&d), Some(2));
    let from = w.log.n;
    let o = w.answer(&d, 6);
    w.finish(o);
    assert_eq!(w.dealt_to(from, bear.to_u32()), 6);
    assert_eq!(w.life(def as usize), 20);
}

/// The trampler's default sends the excess to the player, as before.
#[test]
fn a_trampler_default_tramples_over() {
    let mut w = W::new(45);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let bear = w.create(BEAR, def);
    let o = w.attack(st, u32::from(def));
    let o = w.block_with(o, &[bear]);
    let (d, _) = w.choice(o);
    let o = w.answer(&d.expect("a damage choice"), 2);
    w.finish(o);
    assert_eq!(w.life(def as usize), 16);
    assert_eq!(w.zone(bear), zone::graveyard(def as usize));
}

/// CR 702.19b: one blocker and power at or under lethal: no decision.
#[test]
fn a_trampler_at_or_under_lethal_poses_no_choice() {
    let mut w = W::new(46);
    let a = w.active();
    let def = next(a);
    let pup = w.create(PUP, a);
    let ox = w.create(OX, def);
    let o = w.attack(pup, u32::from(def));
    let o = w.block_with(o, &[ox]);
    let from = w.log.n;
    w.finish(o);
    assert_eq!(w.dealt_to(from, ox.to_u32()), 2);
    assert_eq!(w.life(def as usize), 20);
}

/// CR 702.19b, last sentence: a trampler that gives a blocker less than
/// lethal assigns nothing to the player; the rest goes on the other blocker
/// with no second decision.
#[test]
fn a_trampler_short_of_lethal_sends_nothing_past_its_blockers() {
    let mut w = W::new(47);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let o = w.attack(st, u32::from(def));
    let o = w.block_with(o, &[b1, b2]);
    let (d, _) = w.choice(o);
    let d = d.expect("a damage choice");
    assert_eq!(w.codes(&d), amounts(0, 6));
    let from = w.log.n;
    let o = w.answer(&d, 1);
    w.finish(o);
    assert_eq!(w.dealt_to(from, b1.to_u32()), 1);
    assert_eq!(w.dealt_to(from, b2.to_u32()), 5);
    assert_eq!(w.life(def as usize), 20);
}

/// CR 702.19b: lethal to both blockers, then the last blocker's amount is
/// chosen from its lethal up to what is left; the rest tramples over.
#[test]
fn a_trampler_with_lethal_on_each_blocker_chooses_the_excess() {
    let mut w = W::new(48);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let o = w.attack(st, u32::from(def));
    let o = w.block_with(o, &[b1, b2]);
    let (d, _) = w.choice(o);
    let o = w.answer(&d.expect("first choice"), 2);
    let (d, _) = w.choice(o);
    let d = d.expect("second choice");
    assert_eq!(w.codes(&d), amounts(2, 4));
    assert_eq!(w.default_of(&d), Some(2));
    let from = w.log.n;
    let o = w.answer(&d, 3);
    w.finish(o);
    assert_eq!(w.dealt_to(from, b2.to_u32()), 3);
    assert_eq!(w.life(def as usize), 19);
}

/// CR 702.19b: a trampler attacking a planeswalker assigns the excess to
/// the planeswalker (the attacked permanent), never to its controller.
#[test]
fn a_trampler_excess_goes_to_the_attacked_planeswalker() {
    let mut w = W::new(49);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let walker = w.create(WALKER, def);
    w.loyalty(walker, 9);
    let bear = w.create(BEAR, def);
    let t = gx_core::control::combat::TARGET_OBJ + walker.slot as u32;
    let o = w.attack(st, t & 0xFFF);
    let o = w.block_with(o, &[bear]);
    let (d, _) = w.choice(o);
    let d = d.expect("a damage choice");
    assert_eq!(w.codes(&d), amounts(2, 6));
    let from = w.log.n;
    let o = w.answer(&d, 3);
    w.finish(o);
    assert_eq!(w.dealt_to(from, bear.to_u32()), 3);
    assert_eq!(w.dealt_to(from, walker.to_u32()), 3);
    assert_eq!(w.life(def as usize), 20);
}

/// CR 506.4c, 702.19b: when the attacked planeswalker has left combat, a
/// trampler's damage is assigned to its blockers only, all of it: no
/// decision, and no damage is dropped (before, the excess vanished).
#[test]
fn a_trampler_whose_planeswalker_left_assigns_all_to_its_blocker() {
    let mut w = W::new(50);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let walker = w.create(WALKER, def);
    w.loyalty(walker, 9);
    let bear = w.create(BEAR, def);
    let t = gx_core::control::combat::TARGET_OBJ + walker.slot as u32;
    let o = w.attack(st, t & 0xFFF);
    let o = w.block_with(o, &[bear]);
    w.create(ERASER, a);
    let from = w.log.n;
    w.finish(o);
    assert_eq!(w.dealt_to(from, bear.to_u32()), 6);
    assert_eq!(w.life(def as usize), 20);
}

/// The accessor reads the pending ask: attacker, live blockers in block
/// order, total, each blocker's lethal, no trample excess, and the ask's
/// bounds (CR 510.1c, 702.19b).
#[test]
fn the_division_accessor_reads_a_plain_ask() {
    let (mut w, _, giant, bear, ox, o) = giant_double_blocked(51);
    let (d, _) = w.choice(o);
    let d = d.expect("a damage choice");
    let dv = w.division_of(&d).expect("a division");
    assert_eq!((dv.attacker, dv.total, dv.n), (giant.to_u32(), 5, 2));
    assert_eq!(dv.blockers[..2], [bear.to_u32(), ox.to_u32()]);
    assert_eq!(dv.lethal[..2], [2, 4]);
    assert_eq!((dv.current, dv.lo, dv.hi), (0, 0, 5));
    assert_eq!((dv.over, dv.chosen[0]), (assign::Over::None, None));
}

/// A trampler's second ask names the amount already chosen, and its excess
/// goes to the attacked seat (CR 702.19b).
#[test]
fn the_division_accessor_reads_a_trampler_and_its_chosen_amounts() {
    let mut w = W::new(52);
    let a = w.active();
    let def = next(a);
    let st = w.create(STOMPER, a);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let o = w.attack(st, u32::from(def));
    let o = w.block_with(o, &[b1, b2]);
    let (d, _) = w.choice(o);
    let d = d.expect("first choice");
    let first = w.division_of(&d).expect("a division");
    assert_eq!(first.over, assign::Over::Recipient(u32::from(def)));
    assert_eq!((first.total, first.current), (6, 0));
    let o = w.answer(&d, 2);
    let (d, _) = w.choice(o);
    let second = w
        .division_of(&d.expect("second choice"))
        .expect("a division");
    assert_eq!((second.current, second.chosen[0]), (1, Some(2)));
    assert_eq!((second.lo, second.hi), (2, 4));
}

/// A decision that is no damage ask has no division.
#[test]
fn the_division_accessor_is_none_off_a_damage_ask() {
    let mut w = W::new(53);
    let d = w.to(DecisionKind::Priority);
    assert_eq!(w.division_of(&d), None);
}

/// CR 702.19c: an unblocked trampler with trample over planeswalkers poses
/// the planeswalker's amount, from its loyalty to all the damage; the rest
/// goes to its controller. Default: the loyalty (the split before the choice).
#[test]
fn an_unblocked_trample_over_planeswalkers_chooses_the_split() {
    let mut w = W::new(54);
    let a = w.active();
    let def = next(a);
    let st = w.create(OVER, a);
    let walker = w.create(WALKER, def);
    w.loyalty(walker, 2);
    let t = gx_core::control::combat::TARGET_OBJ + walker.slot as u32;
    let o = w.attack(st, t & 0xFFF);
    let (d, _) = w.choice(o);
    let d = d.expect("the planeswalker's amount");
    assert_eq!(w.codes(&d), amounts(2, 6));
    assert_eq!(w.default_of(&d), Some(2));
    let dv = w.division_of(&d).expect("a division");
    assert_eq!((dv.n, dv.current, dv.total), (0, 0, 6));
    assert_eq!(dv.over, assign::Over::Walker(walker.to_u32()));
    let split = dv.walker.expect("a live controller");
    assert_eq!((split.controller, split.lethal), (u32::from(def), 2));
    assert_eq!(split.chosen, None);
    let from = w.log.n;
    let o = w.answer(&d, 5);
    w.finish(o);
    assert_eq!(w.dealt_to(from, walker.to_u32()), 5);
    assert_eq!(w.life(def as usize), 19);
}

/// CR 702.19c: past a blocker, the planeswalker's amount is a further ask
/// (`current == n`); a loyalty that covers what is left poses none.
#[test]
fn trample_over_planeswalkers_asks_what_is_left_past_the_blocker() {
    let mut w = W::new(55);
    let a = w.active();
    let def = next(a);
    let st = w.create(OVER, a);
    let walker = w.create(WALKER, def);
    w.loyalty(walker, 3);
    let bear = w.create(BEAR, def);
    let t = gx_core::control::combat::TARGET_OBJ + walker.slot as u32;
    let o = w.attack(st, t & 0xFFF);
    let o = w.block_with(o, &[bear]);
    let (d, _) = w.choice(o);
    let o = w.answer(&d.expect("the blocker's amount"), 2);
    let (d, _) = w.choice(o);
    let d = d.expect("the planeswalker's amount");
    assert_eq!(w.codes(&d), amounts(3, 4));
    let dv = w.division_of(&d).expect("a division");
    assert_eq!((dv.n, dv.current, dv.lo, dv.hi), (1, 1, 3, 4));
    assert_eq!(dv.chosen[0], Some(2));
    let from = w.log.n;
    let o = w.answer(&d, 3);
    w.finish(o);
    assert_eq!(w.dealt_to(from, walker.to_u32()), 3);
    assert_eq!(w.life(def as usize), 19);
}
