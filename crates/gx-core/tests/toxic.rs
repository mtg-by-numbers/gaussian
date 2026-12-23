//! Toxic N combat-damage poison results (CR 702.164a-c, 120.3g, 120.8, 608.2h).
//!
//! Every engine step runs armed with zero allocations.

gx_alloc::install!();

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec;
use gx_core::legal::{class, class_of};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const GNAWER: u16 = 201;
const ZERO_POWER_TOXIC: u16 = 202;
const INFECT_TOXIC: u16 = 203;
const DOUBLE_TOXIC: u16 = 204;

/// Invented creatures testing toxic N interactions.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (power, toughness, keywords, toxic) = match card {
            GNAWER => (1, 1, kw::TOXIC, 2),
            ZERO_POWER_TOXIC => (0, 2, kw::TOXIC, 2),
            INFECT_TOXIC => (1, 1, kw::INFECT | kw::TOXIC, 2),
            DOUBLE_TOXIC => (2, 2, kw::TOXIC, 3),
            _ => return Face::default(),
        };
        Face {
            types: 1 << 3,
            power,
            toughness,
            keywords,
            toxic,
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

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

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

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn life(&self, s: usize) -> i32 {
        self.g.seats[s].life
    }

    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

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

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }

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

    fn finish(&mut self, o: Outcome) {
        let armed = gx_alloc::check::arm();
        let _ = self.until(o, |w, d| {
            d.kind != DecisionKind::DeclareBlockers && w.rows_in_combat() == 0
        });
        assert_eq!(armed.disarm(), 0);
    }
}

fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

/// CR 702.164a, 702.164c, 120.3g: a 1/1 creature with toxic 2 dealing combat
/// damage to a player causes 1 life loss and 2 poison counters.
#[test]
fn creature_with_toxic_deals_combat_damage_and_gives_poison() {
    let mut w = W::new(1);
    let a = w.active();
    let def = next(a);
    let c = w.create(GNAWER, a);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 19);
    assert_eq!(w.g.seats[def as usize].poison, 2);

    // Total toxic value (3) gives 3 poison alongside 2 life loss (CR 702.164b).
    let mut w = W::new(2);
    let a = w.active();
    let def = next(a);
    let c = w.create(DOUBLE_TOXIC, a);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 18);
    assert_eq!(w.g.seats[def as usize].poison, 3);
}

/// CR 120.8, 702.164c: a 0-power creature with toxic deals no combat damage
/// and therefore gives no poison counters.
#[test]
fn toxic_with_no_damage_gives_no_poison() {
    let mut w = W::new(3);
    let a = w.active();
    let def = next(a);
    let c = w.create(ZERO_POWER_TOXIC, a);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 20);
    assert_eq!(w.g.seats[def as usize].poison, 0);
}

/// CR 120.3b, 120.3g, 702.90b, 702.164c: a 1/1 creature with both infect and
/// toxic 2 deals 1 combat damage as 1 poison (no life loss) plus 2 poison from
/// toxic, for 3 poison total.
#[test]
fn toxic_and_infect_give_poison_for_the_damage_and_for_the_toxic() {
    let mut w = W::new(4);
    let a = w.active();
    let def = next(a);
    let c = w.create(INFECT_TOXIC, a);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 20);
    assert_eq!(w.g.seats[def as usize].poison, 3);
}

/// CR 702.164c, 120.3g, 608.2h: noncombat damage from a toxic source (even
/// after it leaves the battlefield, reading LKI) deals life loss and gives no
/// poison counters.
#[test]
fn noncombat_damage_from_a_toxic_source_gives_no_poison() {
    let mut w = W::new(5);
    let a = w.active();
    let def = next(a);
    let src = w.create(GNAWER, a);

    // Put a stack ability whose source is `src`, then move `src` to the
    // graveyard through `act` so `act::lki` snapshots `src`'s pre-batch ChEntry.
    let ability_slot = w.next;
    w.next += 1;
    let push = Event::new(K::PushAbility, 0)
        .with_seat(a)
        .with_a(u32::from(ability_slot))
        .with_b(src.to_u32())
        .with_c(1);
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    act::act::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, &mut pcx, &[push], &[], &[])
        .unwrap();
    let leave = Event::zone_move(
        0,
        src.to_u32(),
        pack_dest(zone::graveyard(a as usize), Pos::Top),
        Cause::Destroy,
    );
    act::act::<Full, dyn FullLog, St>(
        &mut w.g,
        &mut w.d,
        &mut *w.log,
        &mut pcx,
        &[leave],
        &[],
        &[],
    )
    .unwrap();
    assert!(
        gx_state::store::resolve(&w.g.slots, src).is_none(),
        "source must have departed so damage reads LKI"
    );

    let armed = gx_alloc::check::arm();
    let dmg = exec::damage(src.to_u32(), u32::from(def), 2, false);
    act::act::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, &mut pcx, &[dmg], &[], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(def as usize), 18);
    assert_eq!(w.g.seats[def as usize].poison, 0);
}
