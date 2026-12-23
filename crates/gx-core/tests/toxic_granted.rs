//! A toxic granted by a layer-6 effect counts: the total is rebuilt from the
//! `ce` entries at the damage event, as ward's is (CR 702.164a-b, 613.1f).
//!
//! Every engine step runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::{act, exec};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::chars::{self, TOXIC_ARG, kw};
use gx_view::derive::{Buffer, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const PLAIN: u16 = 200;
const GNAWER: u16 = 201;
const DOUBLE: u16 = 202;
const FLYER: u16 = 203;

const BANNER1: u16 = 10;
const BANNER2: u16 = 11;
const BANNER0: u16 = 12;
const STRIP_TOXIC: u16 = 13;
const STRIP_ALL: u16 = 14;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_BANNER1: [Static; 1] = st(100);
const S_BANNER2: [Static; 1] = st(101);
const S_BANNER0: [Static; 1] = st(102);
const S_STRIP_TOXIC: [Static; 1] = st(103);
const S_STRIP_ALL: [Static; 1] = st(104);

/// Invented creatures and Aura-like enchantments granting toxic.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (power, toughness, keywords, toxic) = match card {
            PLAIN => (2, 2, 0, 0),
            GNAWER => (1, 1, kw::TOXIC, 1),
            DOUBLE => (2, 2, kw::TOXIC, 2),
            FLYER => (2, 2, kw::FLYING, 0),
            BANNER1 | BANNER2 | BANNER0 | STRIP_TOXIC | STRIP_ALL => return aura(),
            _ => return Face::default(),
        };
        Face {
            types: CREATURE,
            power,
            toughness,
            keywords,
            toxic,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            BANNER1 => &S_BANNER1,
            BANNER2 => &S_BANNER2,
            BANNER0 => &S_BANNER0,
            STRIP_TOXIC => &S_STRIP_TOXIC,
            STRIP_ALL => &S_STRIP_ALL,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let (op, arg) = match routine {
            100 => (Op::AddKeywords, kw::TOXIC | (1u64 << TOXIC_ARG)),
            101 => (Op::AddKeywords, kw::TOXIC | (2u64 << TOXIC_ARG)),
            102 => (Op::AddKeywords, kw::TOXIC),
            103 => (Op::RemoveKeywords, kw::TOXIC),
            104 => (Op::RemoveAll, 0),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L6,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
}

fn aura() -> Face {
    Face {
        types: ENCHANTMENT,
        attach: attach::AURA,
        enchant: CREATURE,
        ..Face::default()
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

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(host.to_u32());
        self.em(ev);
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
                gx_core::legal::class_of(c) == gx_core::legal::class::ATTACK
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

    fn entry(&mut self, slot: usize) -> gx_state::store::d06_layers::ChEntry {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        cx.pull(ViewId::Chars).unwrap();
        let v = cx.d.view();
        chars::get(&v, slot).expect("chars entry")
    }
}

fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

/// CR 702.164a-b, 613.1f: a printed toxic 1 creature with a layer-6 grant of
/// toxic 2 has total toxic value 3, so its combat damage gives 3 poison.
#[test]
fn granted_toxic_adds_to_printed() {
    let mut w = W::new(11);
    let a = w.active();
    let def = next(a);
    let c = w.create(GNAWER, a);
    let banner = w.create(BANNER2, a);
    w.attach(banner, c);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 19);
    assert_eq!(w.g.seats[def as usize].poison, 3);
}

/// CR 702.164b, 613.1f: two grants add, with no printed toxic.
#[test]
fn two_grants_add() {
    let mut w = W::new(12);
    let a = w.active();
    let def = next(a);
    let c = w.create(PLAIN, a);
    let one = w.create(BANNER1, a);
    let two = w.create(BANNER2, a);
    w.attach(one, c);
    w.attach(two, c);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 18);
    assert_eq!(w.g.seats[def as usize].poison, 3);
}

/// CR 613.1f, 613.7: a `RemoveKeywords` that names toxic clears the printed
/// value, and a newer grant applies after it.
#[test]
fn remove_keywords_toxic_resets_the_total() {
    let mut w = W::new(13);
    let a = w.active();
    let def = next(a);
    let c = w.create(DOUBLE, a);
    let strip = w.create(STRIP_TOXIC, a);
    w.attach(strip, c);
    let banner = w.create(BANNER1, a);
    w.attach(banner, c);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.g.seats[def as usize].poison, 1);
}

/// CR 613.6, 613.7: an older grant, then `RemoveAll`, then a newer grant: the
/// total is the newer grant alone.
#[test]
fn remove_all_then_newer_grant() {
    let mut w = W::new(14);
    let a = w.active();
    let def = next(a);
    let c = w.create(PLAIN, a);
    let older = w.create(BANNER2, a);
    w.attach(older, c);
    let strip = w.create(STRIP_ALL, a);
    w.attach(strip, c);
    let newer = w.create(BANNER1, a);
    w.attach(newer, c);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 18);
    assert_eq!(w.g.seats[def as usize].poison, 1);
}

/// CR 702.164a: a grant with value 0 adds nothing, though it does grant the
/// keyword bit.
#[test]
fn a_grant_with_value_zero_adds_nothing() {
    let mut w = W::new(15);
    let a = w.active();
    let def = next(a);
    let c = w.create(PLAIN, a);
    let banner = w.create(BANNER0, a);
    w.attach(banner, c);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 18);
    assert_eq!(w.g.seats[def as usize].poison, 0);
}

/// CR 702.164c: a creature without toxic gives no poison counters, with no
/// replay and no allocation.
#[test]
fn a_creature_without_toxic_runs_no_replay() {
    let mut w = W::new(16);
    let a = w.active();
    let def = next(a);
    let c = w.create(PLAIN, a);
    // Layer-6 entries exist on the board (attached to another creature), so
    // the fast path must still be the one that skips the replay.
    let other = w.create(PLAIN, a);
    let banner = w.create(BANNER2, a);
    w.attach(banner, other);
    let o = w.attack(c, def);
    w.finish(o);
    assert_eq!(w.life(def as usize), 18);
    assert_eq!(w.g.seats[def as usize].poison, 0);
}

/// CR 702.164a: the value byte of an `AddKeywords` part lives above the
/// signature's 48 keyword bits and never reaches them.
#[test]
fn toxic_arg_bits_do_not_reach_the_signature() {
    let mut w = W::new(17);
    let a = w.active();
    let c = w.create(FLYER, a);
    let banner = w.create(BANNER2, a);
    w.attach(banner, c);
    let e = w.entry(usize::from(c.slot));
    assert!(chars::has(&e, kw::TOXIC));
    assert_eq!(chars::keywords(&e), kw::FLYING | kw::TOXIC);
}

/// CR 608.2h: a combat damage row from a departed source is refused, not
/// resolved from last known information: the combat-damage seat record needs
/// the live source. Combat is staged from live units and its results are
/// computed before any staged move resolves, so no real game reaches the
/// printed-only fallback.
#[test]
fn a_departed_sources_combat_damage_is_refused() {
    let mut w = W::new(18);
    let a = w.active();
    let def = next(a);
    let src = w.create(DOUBLE, a);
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
    assert!(gx_state::store::resolve(&w.g.slots, src).is_none());
    let armed = gx_alloc::check::arm();
    let dmg = exec::damage(src.to_u32(), u32::from(def), 2, true);
    let r = act::act::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, &mut pcx, &[dmg], &[], &[]);
    assert!(
        matches!(
            r,
            Err(act::ActError::Emit {
                err: gx_state::event::EmitError::Stale(_),
                ..
            })
        ),
        "{r:?}"
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(def as usize), 20);
    assert_eq!(w.g.seats[def as usize].poison, 0);
}
