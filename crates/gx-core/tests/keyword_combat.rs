//! Keyword rules of combat and damage (02 "Keyword bits", 10, 120.3, 302.6,
//! 702): summoning sickness and haste, defender, vigilance, flying and
//! reach, menace, first and double strike (510.4), trample with deathtouch,
//! lifelink, infect, wither and indestructible. Every engine call runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{class, class_of};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const HASTY: u16 = 106;
const WALL: u16 = 107;
const FLIER: u16 = 108;
const REACHER: u16 = 109;
const MENACER: u16 = 110;
const FIRST: u16 = 111;
const DOUBLE: u16 = 112;
const STOMPER: u16 = 113;
const LEECH: u16 = 114;
const BLIGHT: u16 = 115;
const WILTER: u16 = 116;
const STONE: u16 = 117;
const WATCHER: u16 = 118;

/// Invented cards, each a creature with one or two keywords (02 "Keyword bits").
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (power, toughness, keywords) = match card {
            BEAR => (2, 2, 0),
            HASTY => (2, 2, kw::HASTE),
            WALL => (0, 4, kw::DEFENDER),
            FLIER => (2, 2, kw::FLYING),
            REACHER => (1, 3, kw::REACH),
            MENACER => (2, 2, kw::MENACE),
            FIRST => (2, 2, kw::FIRST_STRIKE),
            DOUBLE => (2, 2, kw::DOUBLE_STRIKE),
            STOMPER => (5, 5, kw::TRAMPLE | kw::DEATHTOUCH),
            LEECH => (2, 2, kw::LIFELINK),
            BLIGHT => (2, 2, kw::INFECT),
            WILTER => (2, 2, kw::WITHER),
            STONE => (2, 2, kw::INDESTRUCTIBLE),
            WATCHER => (2, 2, kw::VIGILANCE),
            _ => return Face::default(),
        };
        Face {
            types: 1 << 3,
            power,
            toughness,
            keywords,
            name: card as u32,
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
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
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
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
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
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
    #[allow(dead_code)]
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
    #[allow(dead_code)]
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
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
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
        // Set up as if it had been there since its controller's turn began
        // (CR 302.6): a creature that enters mid-turn is summoning sick.
        self.g.slots[r.slot as usize].status &= !status::SICK;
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
            Ctx::<Full, Log, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }
}

/// The first opponent of `a` in seat order: entry 0's target (targets are
/// offered in ascending seat order).
fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

impl W {
    /// Attack codes offered for `slot` at decision `d`.
    fn attacks_by(&mut self, d: &Decision, slot: u16) -> usize {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::ATTACK && (c & 0xFF_FFFF) >> 12 == slot as u32)
            .count()
    }

    /// Declares `o` attacking seat `t` (entry index of that code), then DONE.
    fn attack(&mut self, o: ObjRef, t: u8) -> Outcome {
        let d = self.to(DecisionKind::DeclareAttackers);
        let codes = self.codes(&d);
        let want = codes
            .iter()
            .position(|&c| {
                class_of(c) == class::ATTACK
                    && (c & 0xFF_FFFF) == ((o.slot as u32) << 12 | t as u32)
            })
            .expect("attack offered");
        let o = self.apply(&d, want as u16);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let done = self.codes(&d).len() - 1;
        self.apply(&d, done as u16)
    }

    /// Passes until the combat table is empty again (511.3).
    fn finish(&mut self, o: Outcome) {
        let armed = gx_alloc::check::arm();
        let _ = self.until(o, |w, d| {
            d.kind != DecisionKind::DeclareBlockers && w.rows_in_combat() == 0
        });
        assert_eq!(armed.disarm(), 0);
    }

    /// Passes to the declare blockers decision and blocks with code `i`.
    fn block(&mut self, o: Outcome, i: u16) -> Outcome {
        let o = self.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        self.apply(&d, i)
    }

    fn sick(&mut self, card: u16, owner: u8) -> ObjRef {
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
        r
    }
}

/// CR 302.6, 702.10b, 702.3b: a creature that entered this turn is sick
/// (set by the `ZoneMove` fold) and cannot attack unless it has haste; a
/// defender never attacks.
#[test]
fn keyword_haste_lifts_summoning_sickness_and_defender_never_attacks() {
    let mut w = W::new(3);
    let a = w.active();
    let bear = w.sick(BEAR, a);
    let hasty = w.sick(HASTY, a);
    let wall = w.create(WALL, a, 0);
    assert_ne!(w.g.slots[bear.slot as usize].status & status::SICK, 0);
    let armed = gx_alloc::check::arm();
    let d = w.to(DecisionKind::DeclareAttackers);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.attacks_by(&d, bear.slot), 0);
    assert_eq!(w.attacks_by(&d, hasty.slot), 3);
    assert_eq!(w.attacks_by(&d, wall.slot), 0);
}

/// CR 302.6: `TurnBegin` clears the sickness of what its seat controls.
#[test]
fn keyword_summoning_sickness_ends_as_its_controllers_turn_begins() {
    let mut w = W::new(4);
    let a = w.active();
    let bear = w.sick(BEAR, a);
    let other = w.sick(BEAR, next(a));
    let o = w.step();
    let armed = gx_alloc::check::arm();
    let _ = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.active() == next(a)
    });
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        w.g.slots[bear.slot as usize].status & status::SICK,
        0,
        "not its turn yet"
    );
    assert_eq!(w.g.slots[other.slot as usize].status & status::SICK, 0);
}

/// CR 702.20b: a vigilant attacker does not tap.
#[test]
fn combat_vigilance_attacks_without_tapping() {
    let mut w = W::new(5);
    let a = w.active();
    let v = w.create(WATCHER, a, 0);
    let o = w.attack(v, next(a));
    assert_eq!(w.g.slots[v.slot as usize].status & status::TAPPED, 0);
    assert_ne!(w.g.slots[v.slot as usize].status & status::ATTACKING, 0);
    w.finish(o);
    assert_eq!(w.life(next(a) as usize), 18);
}

/// CR 702.9b, 702.17b: only a flier or a reach creature blocks a flier.
#[test]
fn combat_a_flier_is_blocked_only_by_flying_or_reach() {
    let mut w = W::new(6);
    let a = w.active();
    let def = next(a);
    let f = w.create(FLIER, a, 0);
    let _ground = w.create(BEAR, def, 0);
    let reach = w.create(REACHER, def, 0);
    let o = w.attack(f, def);
    let o = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let codes = w.codes(&d);
    assert_eq!(codes.len(), 2, "the reach creature and DONE: {codes:x?}");
    assert_eq!((codes[0] & 0xFF_FFFF) >> 12, reach.slot as u32);
}

/// CR 702.111b: one creature cannot block a menace attacker; with two, the
/// first block obliges the second before the seat may finish.
#[test]
fn combat_menace_needs_two_blockers() {
    let mut w = W::new(7);
    let a = w.active();
    let def = next(a);
    let m = w.create(MENACER, a, 0);
    let _b1 = w.create(BEAR, def, 0);
    let from = w.log.n;
    let o = w.attack(m, def);
    w.finish(o);
    assert_eq!(
        w.rows(from, K::DeclareBlocker).count(),
        0,
        "no block is offered"
    );
    assert_eq!(w.life(def as usize), 18);
    let mut w = W::new(7);
    let a = w.active();
    let def = next(a);
    let m = w.create(MENACER, a, 0);
    let _b1 = w.create(BEAR, def, 0);
    let _b2 = w.create(BEAR, def, 0);
    let o = w.attack(m, def);
    let o = w.block(o, 0);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let codes = w.codes(&d);
    assert!(
        codes.iter().all(|&c| class_of(c) == class::BLOCK),
        "no DONE while owed: {codes:x?}"
    );
    assert_eq!(codes.len(), 1);
}

/// CR 510.4, 702.7b: a first striker kills its blocker in the first-strike
/// step (one `CombatSnap`, a second damage step), and the dead blocker deals
/// nothing in the regular step.
#[test]
fn combat_first_strike_kills_its_blocker_first() {
    let mut w = W::new(8);
    let a = w.active();
    let def = next(a);
    let fs = w.create(FIRST, a, 0);
    let b = w.create(BEAR, def, 0);
    let from = w.log.n;
    let o = w.attack(fs, def);
    let o = w.block(o, 0);
    w.finish(o);
    assert_eq!(w.rows(from, K::CombatSnap).count(), 1);
    assert_eq!(w.zone(b), zone::graveyard(def as usize));
    assert_eq!(w.zone(fs), zone::battlefield(n4::N));
    assert_eq!(w.g.slots[fs.slot as usize].damage, 0);
    assert_eq!(w.rows(from, K::DamageDealt).count(), 1);
}

/// CR 702.4b: double strike deals damage in both steps.
#[test]
fn combat_double_strike_deals_damage_twice() {
    let mut w = W::new(9);
    let a = w.active();
    let ds = w.create(DOUBLE, a, 0);
    let from = w.log.n;
    let o = w.attack(ds, next(a));
    w.finish(o);
    assert_eq!(w.life(next(a) as usize), 16);
    assert_eq!(w.rows(from, K::DamageDealt).count(), 2);
}

/// CR 702.19b, 702.2c: trample with deathtouch assigns 1 to the blocker and
/// the rest to the player; the blocker dies (704.5h).
#[test]
fn combat_trample_with_deathtouch_assigns_one_and_tramples_over() {
    let mut w = W::new(10);
    let a = w.active();
    let def = next(a);
    let t = w.create(STOMPER, a, 0);
    let b = w.create(BEAR, def, 0);
    let o = w.attack(t, def);
    let o = w.block(o, 0);
    w.finish(o);
    assert_eq!(w.life(def as usize), 16);
    assert_eq!(w.zone(b), zone::graveyard(def as usize));
}

/// CR 120.3f, 702.15b: lifelink gains its controller that much life in the
/// damage's own batch.
#[test]
fn damage_lifelink_gains_life_in_the_same_batch() {
    let mut w = W::new(11);
    let a = w.active();
    let l = w.create(LEECH, a, 0);
    let from = w.log.n;
    let o = w.attack(l, next(a));
    w.finish(o);
    assert_eq!(w.life(next(a) as usize), 18);
    assert_eq!(w.life(a as usize), 22);
    let dealt = *w.rows(from, K::DamageDealt).next().unwrap();
    let gain = *w.rows(from, K::GainLife).next().unwrap();
    assert_eq!(dealt.batch, gain.batch);
}

/// CR 120.3b, 120.3d, 702.90b, 702.80b: infect gives a seat poison counters
/// instead of life loss; wither gives a blocker -1/-1 counters, not damage.
#[test]
fn damage_infect_poisons_and_wither_shrinks() {
    let mut w = W::new(12);
    let a = w.active();
    let i = w.create(BLIGHT, a, 0);
    let o = w.attack(i, next(a));
    w.finish(o);
    assert_eq!(w.life(next(a) as usize), 20);
    assert_eq!(w.g.seats[next(a) as usize].poison, 2);
    let mut w = W::new(13);
    let a = w.active();
    let def = next(a);
    let x = w.create(WILTER, a, 0);
    let b = w.create(STONE, def, 0);
    let o = w.attack(x, def);
    let o = w.block(o, 0);
    w.finish(o);
    assert_eq!(w.g.slots[b.slot as usize].damage, 0);
    assert_eq!(
        w.zone(b),
        zone::graveyard(def as usize),
        "0 toughness is no destroy"
    );
}

/// CR 702.12b, 702.2b, 704.5h: indestructible survives lethal damage; a
/// deathtouch source marks `DEATHTOUCHED`, which the check that read it
/// consumed (the damage stays marked).
#[test]
fn damage_indestructible_survives_lethal_damage() {
    let mut w = W::new(14);
    let a = w.active();
    let def = next(a);
    let t = w.create(STOMPER, a, 0);
    let s = w.create(STONE, def, 0);
    let o = w.attack(t, def);
    let o = w.block(o, 0);
    w.finish(o);
    assert_eq!(w.zone(s), zone::battlefield(n4::N));
    assert_eq!(w.g.slots[s.slot as usize].status & status::DEATHTOUCHED, 0);
    assert_ne!(w.g.slots[s.slot as usize].damage, 0);
    assert_eq!(w.life(def as usize), 16);
}
