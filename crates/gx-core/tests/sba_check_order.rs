//! Staging order of state-based actions: non-destroy checks (CR 704.5d,
//! 704.5e, 704.5f, 704.5i, 704.5j, 704.5m, 704.5v, 704.5w, 704.5x, 704.5y,
//! 704.6d) must stage before the destroy checks (CR 704.5g, 704.5h) so a
//! destroy-only replacement cannot intercept a permanent that is also leaving
//! by a non-destroy SBA in the same pass (CR 704.3). Every engine call runs
//! armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, PLANESWALKER};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const DESTROY_SELF_TO_EXILE: u16 = stub::DESTROY_SELF_TO_EXILE;
const DESTROY_TO_EXILE: u16 = stub::DESTROY_TO_EXILE;
const NOT_DESTROYED: u16 = stub::NOT_DESTROYED;
const LEGEND_FOE: u16 = 101;
const AURA_FOE: u16 = 102;

/// Invented cards: creature-planeswalkers carrying destroy-only replacements,
/// a global destroy-to-exile artifact, a legendary 2/2, and an unattached
/// creature-Aura.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            DESTROY_SELF_TO_EXILE | NOT_DESTROYED => Face {
                types: CREATURE | PLANESWALKER,
                power: 2,
                toughness: 2,
                name: card as u32,
                ..Face::default()
            },
            DESTROY_TO_EXILE => Face {
                types: ARTIFACT,
                name: card as u32,
                ..Face::default()
            },
            LEGEND_FOE => Face {
                types: CREATURE,
                supertypes: 1 << 1,
                power: 2,
                toughness: 2,
                name: card as u32,
                ..Face::default()
            },
            AURA_FOE => Face {
                types: CREATURE | ENCHANTMENT,
                power: 2,
                toughness: 2,
                attach: attach::AURA,
                enchant: CREATURE,
                name: card as u32,
                ..Face::default()
            },
            _ => Face {
                types: ARTIFACT,
                name: card as u32,
                ..Face::default()
            },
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

fn damage(o: ObjRef, n: u32) -> Event {
    Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n)
}

/// CR 704.3, 704.5g, 704.5i: a creature-planeswalker with 0 loyalty and lethal
/// damage carrying `Stub Destroy Self To Exile` must go to the graveyard by
/// 704.5i (cause `Sba`), not exile via the destroy replacement.
#[test]
fn zero_loyalty_beats_lethal_damage_destroy_replacement() {
    let mut w = W::new(101);
    let o = w.create(DESTROY_SELF_TO_EXILE, 0, 0);
    w.em(damage(o, 2));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.zone(o),
        zone::graveyard(0),
        "704.5i puts it into the graveyard, not exile"
    );
    let mv = w
        .rows(from, K::ZoneMove)
        .find(|e| e.a & 0xffff == u32::from(o.slot))
        .copied()
        .expect("a ZoneMove for the permanent");
    assert_eq!(mv.cause, Cause::Sba as u8, "non-destroy SBA must win");
}

/// CR 704.3, 704.5h, 704.5i: a creature-planeswalker with 0 loyalty and
/// deathtouch damage carrying `Stub Not Destroyed` still goes to the graveyard
/// by 704.5i (cause `Sba`) in the same pass.
#[test]
fn zero_loyalty_beats_deathtouch_not_destroyed() {
    let mut w = W::new(102);
    let o = w.create(NOT_DESTROYED, 0, 0);
    // Flag bit 0 of `MarkDamage` marks deathtouch damage (CR 704.5h).
    w.em(damage(o, 1).with_flags(1));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.zone(o),
        zone::graveyard(0),
        "704.5i puts it into the graveyard despite destroy prevention"
    );
    let seen = w
        .rows(from, K::DeathtouchSeen)
        .find(|e| e.a & 0xffff == u32::from(o.slot))
        .copied()
        .expect("DeathtouchSeen in the first pass");
    let mv = w
        .rows(from, K::ZoneMove)
        .find(|e| e.a & 0xffff == u32::from(o.slot))
        .copied()
        .expect("a ZoneMove for the permanent");
    assert_eq!(mv.cause, Cause::Sba as u8);
    assert_eq!(
        mv.batch, seen.batch,
        "704.3: 704.5i must move it in the same pass as DeathtouchSeen"
    );
}

/// CR 704.3, 704.5g, 704.5j: a legendary creature with lethal damage that is
/// not kept under the legend rule goes to the graveyard by 704.5j (cause
/// `Sba`), not exile via `Stub Destroy To Exile`.
#[test]
fn legend_rule_beats_lethal_damage_destroy_replacement() {
    let mut w = W::new(103);
    w.create(DESTROY_TO_EXILE, 1, 0);
    let keep = w.create(LEGEND_FOE, 0, 0);
    let drop = w.create(LEGEND_FOE, 0, 0);
    w.em(damage(drop, 2));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let o = w.next_check();
    let Outcome::Decision(d) = o else {
        panic!("expected legend choice: {o:?}");
    };
    assert_eq!(w.posing(&d), Some(FrameKind::Sba));
    // Entry 0 keeps the first legend (`keep`), so `drop` leaves by 704.5j.
    let o = w.apply(&d, 0);
    w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(keep), zone::battlefield(n4::N));
    assert_eq!(
        w.zone(drop),
        zone::graveyard(0),
        "704.5j puts the unkept legend into the graveyard, not exile"
    );
    let mv = w
        .rows(from, K::ZoneMove)
        .find(|e| e.a & 0xffff == u32::from(drop.slot))
        .copied()
        .expect("a ZoneMove for the unkept legend");
    assert_eq!(mv.cause, Cause::Sba as u8);
}

/// CR 704.3, 704.5g, 704.5m: an unattached creature-Aura with lethal damage
/// goes to the graveyard by 704.5m (cause `Sba`), not exile via
/// `Stub Destroy To Exile`.
#[test]
fn unattached_aura_beats_lethal_damage_destroy_replacement() {
    let mut w = W::new(104);
    w.create(DESTROY_TO_EXILE, 1, 0);
    let aura = w.create(AURA_FOE, 0, 0);
    w.em(damage(aura, 2));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.zone(aura),
        zone::graveyard(0),
        "704.5m puts the unattached Aura into the graveyard, not exile"
    );
    let mv = w
        .rows(from, K::ZoneMove)
        .find(|e| e.a & 0xffff == u32::from(aura.slot))
        .copied()
        .expect("a ZoneMove for the unattached Aura");
    assert_eq!(mv.cause, Cause::Sba as u8);
}
