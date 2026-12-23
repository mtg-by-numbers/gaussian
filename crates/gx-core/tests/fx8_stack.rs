//! Stack-and-choose review fixes (fx8-stack). An APNAP choose survives a
//! seat that concedes after it picked: the leaver's pick is not delivered
//! (CR 800.4a, 101.4). Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, choose, step};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const DECK: [u16; 30] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30,
];

struct Log {
    ev: Box<[Event; 8192]>,
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.n < self.ev.len() {
            self.ev[self.n] = *ev;
            self.n += 1;
        }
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
}

impl World {
    fn new(seed: u64) -> World {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = World {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                ev: Box::new([Event::ZERO; 8192]),
                n: 0,
            },
        };
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        w.cx(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn cx<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn gx_state::journal::FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn gx_state::journal::FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Result<Outcome, gx_core::control::StepError> {
        step::<Full, dyn gx_state::journal::FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
        )
    }

    /// Answers `dec` with the legal entry whose code is `want`.
    fn answer(
        &mut self,
        dec: &Decision,
        want: u32,
    ) -> Result<Outcome, gx_core::control::StepError> {
        let i = self.cx(|cx| {
            let f = cx.frame(dec.frame).unwrap();
            (0..dec.count as u32)
                .find(|&i| gx_core::legal::nth(cx, f, dec.kind, i) == Some(want))
                .unwrap()
        });
        apply::<Full, dyn gx_state::journal::FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
            dec.tag,
            i as u16,
        )
    }

    /// Answers entry 0 until the first priority decision.
    fn at_priority(&mut self) -> Decision {
        let mut o = self.step().unwrap();
        for _ in 0..200 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = apply::<Full, dyn gx_state::journal::FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
                d.tag,
                0,
            )
            .unwrap();
        }
        panic!("no priority");
    }

    /// Moves a hand card of `seat` to the battlefield, controlled by `ctl`.
    fn permanent(&mut self, seat: usize, ctl: u8) -> u16 {
        let slot = self.g.zone_slots(zone::hand(seat))[0];
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let inc = cx.g.regions().slots[slot as usize].incarnation;
            let o = ObjRef {
                slot,
                incarnation: inc,
            };
            let to = pack_dest(zone::battlefield(4), Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[])
                .unwrap();
            cx.g.regions().slots[slot as usize].set_controller(ctl);
        });
        slot
    }

    fn discards(&self, from: usize) -> usize {
        self.log.ev[from..self.log.n]
            .iter()
            .filter(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Discard as u8)
            .count()
    }
}

fn expect_decision(o: Result<Outcome, gx_core::control::StepError>) -> Decision {
    match o {
        Ok(Outcome::Decision(d)) => d,
        other => panic!("expected a decision, got {other:?}"),
    }
}

/// Runs the scenario: seat 0 and seat 1 pick, seat 1 concedes while seat 2
/// decides, seats 2 and 3 pick; returns the discards delivered. `pick`
/// gives the card (slot) a seat picks.
fn run(w: &mut World, k: u8, pick: impl Fn(&World, u8) -> u16) -> usize {
    let first = w.at_priority();
    let from = w.log.n;
    w.cx(|cx| {
        let dest = cx.frame(first.frame).unwrap().below;
        cx.answer(first.frame, 0).unwrap();
        choose::push(
            cx,
            &choose::Spec {
                kind: k,
                seat: 0,
                min: 0,
                max: 1,
                apnap: true,
                dest,
                reg: 0,
            },
        )
        .unwrap();
    });
    use gx_core::legal::operand::OBJECT_BASE;
    use gx_core::legal::{class, code};
    let armed = gx_alloc::check::arm();
    let mut d = expect_decision(w.step());
    for _ in 0..8 {
        if d.kind != DecisionKind::Choose {
            break;
        }
        if d.seat == 2 {
            // Seat 1 has picked and concedes while seat 2 decides.
            assert!(
                w.cx(|cx| gx_core::control::game::leave(cx, 1 << 1))
                    .unwrap()
            );
            d = expect_decision(w.step());
            assert_eq!(d.seat, 2);
        }
        let c = pick(w, d.seat);
        let o = w.answer(&d, code(class::CHOOSE, OBJECT_BASE + c as u32));
        assert!(
            !matches!(o, Err(gx_core::control::StepError::BadFrame(_))),
            "{o:?}"
        );
        d = match o.unwrap() {
            Outcome::Decision(n) => n,
            other => panic!("{other:?}"),
        };
    }
    assert_eq!(armed.disarm(), 0);
    w.discards(from)
}

/// CR 800.4a, 101.4: a seat that picked and then conceded has its card
/// ceased; the delivery names only the remaining seats' cards.
#[test]
fn a_seat_that_conceded_after_picking_is_not_delivered_hand() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = World::new(31);
    let n = run(&mut w, choose::kind::HAND, |w, s| {
        w.g.zone_slots(zone::hand(s as usize))[0]
    });
    assert_eq!(n, 3, "seats 0, 2 and 3");
}

/// The permanent kind: seat 1 picks a permanent seat 0 owns and seat 1
/// controls, then concedes; 800.4a exiles it and the pick is not delivered.
#[test]
fn a_seat_that_conceded_after_picking_is_not_delivered_permanent() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = World::new(33);
    let first = w.at_priority();
    let _ = first;
    let borrowed = w.permanent(0, 1);
    let two = w.permanent(2, 2);
    let three = w.permanent(3, 3);
    let n = run(&mut w, choose::kind::PERMANENT, |_, s| match s {
        1 => borrowed,
        2 => two,
        _ => three,
    });
    assert_eq!(n, 2, "seats 2 and 3");
}

mod trig {
    use gx_core::act;
    use gx_core::control::{self, Ctx, Env, StoreRng};
    use gx_state::event::{Event, open_mark};
    use gx_state::journal::{NoJournal, Undo};
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::{ObjRef, n4};
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_view::ce::part::{Face, Part, Program, Static};
    use gx_view::derive::PullCx;
    use gx_view::trig_index::stub;

    use super::{Dv, St};

    /// Every card is a 3/3 creature. Compiled routine 0 is a trigger with
    /// one battlefield target of a type no card has: nothing satisfies it.
    pub struct Prog;

    impl Program for Prog {
        fn face(&self, card: u16, _face: u8) -> Face {
            if card == stub::NO_CREATURES {
                return Face::default();
            }
            Face {
                types: 1 << 3,
                power: 3,
                toughness: 3,
                name: u32::from(card),
                ..Face::default()
            }
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn trigger_by_routine(&self, r: u16) -> Option<gx_prog::spell::Trigger<'_>> {
            static T: [gx_prog::spell::Target; 1] =
                [gx_prog::spell::Target::plain(1 << 2, 1 << 0, false)];
            (r == 0).then_some(gx_prog::spell::Trigger {
                on: gx_prog::spell::On::Draw,
                seat: gx_prog::spell::seat::ANY,
                this: gx_prog::spell::this::ANY,
                filter: gx_prog::filter::Filter::ANY,
                effect: gx_prog::spell::Spell {
                    targets: &T,
                    ..gx_prog::spell::Spell::EMPTY
                },
            })
        }
    }

    pub struct World {
        pub g: Box<St>,
        pub d: Box<Dv>,
        pub x: Box<Scratch>,
        pub log: (),
    }

    pub fn world(active: u8) -> World {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        g.header.seat_fields[2] = active;
        World {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: (),
        }
    }

    impl World {
        pub fn create(&mut self, owner: u8, card: u16) -> ObjRef {
            let slot = {
                let r = gx_state::event::EmitStore::regions(&mut *self.g);
                (0..r.slots.len())
                    .find(|&i| zone::bit(r.free, i))
                    .expect("a free slot")
            };
            let ev = Event::zone_move(
                0,
                slot as u32,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            self.act(&[ev]);
            ObjRef {
                slot: slot as u16,
                incarnation: self.g.slots[slot].incarnation,
            }
        }

        pub fn act(&mut self, evs: &[Event]) {
            let mut pcx = PullCx::new(&Prog, &mut *self.x);
            act::act::<NoJournal, (), St>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut pcx,
                evs,
                &[],
                &[],
            )
            .expect("act");
        }

        pub fn stack(&self) -> usize {
            zone::segment(
                &self.g.order,
                &self.g.zones,
                &n4::ZONE_HEADER_IDX,
                zone::stack(4),
            )
            .len()
        }

        pub fn pending(&self) -> usize {
            (0..self.g.pending.len())
                .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
                .count()
        }

        /// Puts the pending trigger row (the order frame's one put).
        pub fn put_all(&mut self) -> Result<control::Outcome, control::StepError> {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &Prog, &mut *self.x);
            {
                let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                );
                assert!(control::trigger::hook(&mut cx).unwrap().is_some());
            }
            control::step::<NoJournal, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
            )
        }
    }

    pub fn destroy(o: ObjRef, owner: u8) -> Event {
        Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(owner as usize), Pos::Top),
            Cause::Destroy,
        )
    }

    #[allow(dead_code)]
    pub fn mark(w: &mut World) {
        open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    }
}

/// CR 603.3d: a stub trigger row (ability index 0, no `PROGRAM` bit) is
/// never read as the compiled routine 0: it has no target stage, is viable,
/// and reaches the stack even when routine 0's target has no candidate.
#[test]
fn a_stub_trigger_row_is_not_read_as_a_compiled_routine() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = trig::world(1);
    let _watch = w.create(1, gx_view::trig_index::stub::OWN_DEATH_WATCH);
    let dies = w.create(1, gx_view::trig_index::stub::VANILLA);
    w.act(&[trig::destroy(dies, 1)]);
    assert_eq!(w.pending(), 1);
    let armed = gx_alloc::check::arm();
    let out = w.put_all();
    assert_eq!(armed.disarm(), 0);
    assert!(
        matches!(out, Err(gx_core::control::StepError::NoGame)),
        "{out:?}"
    );
    assert_eq!((w.pending(), w.stack()), (0, 1), "put, not dropped");
}

/// 329-F11 (CR 603.3): putting a trigger with no mark open opens no
/// savepoint, so the three writes journal nothing: the undo buffer's head
/// is where it was, and the put still lands.
#[test]
fn a_put_with_no_mark_open_writes_no_undo_bytes() {
    gx_alloc::alone!();
    use gx_core::control::{self, Ctx, Env, StoreRng};
    use gx_state::journal::Undo;
    let _s = serial();
    let mut w = trig::world(1);
    let _watch = w.create(1, gx_view::trig_index::stub::OWN_DEATH_WATCH);
    let dies = w.create(1, gx_view::trig_index::stub::VANILLA);
    w.act(&[trig::destroy(dies, 1)]);
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &trig::Prog, &mut *w.x);
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        assert!(control::trigger::hook(&mut cx).unwrap().is_some());
    }
    let head = w.g.mark_buffer.head();
    let armed = gx_alloc::check::arm();
    let out = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &trig::Prog, &mut *w.x);
        control::step::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
    };
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(out, Err(control::StepError::NoGame)), "{out:?}");
    assert_eq!((w.pending(), w.stack()), (0, 1));
    assert_eq!(w.g.mark_buffer.head(), head, "no undo bytes");
}

mod copy {
    use gx_core::control::cast::begin_new_targets;
    use gx_core::control::game::{self, Setup};
    use gx_core::control::{Ctx, Env, StoreRng};
    use gx_prog::spell::{Spell, Target, Timing};
    use gx_state::event::{EmitStore, Event, emit};
    use gx_state::journal::Undo;
    use gx_state::rng::Xoshiro256;
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::ObjRef;
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_view::ce::part::{Face, Part, Program, Static};

    use super::{Dv, Log, St, serial};

    const JAB: u16 = 1;
    const HEX: u16 = 2;
    const ANY_PLAYER: [Target; 1] = [Target::plain(0, 0, true)];
    /// A battlefield object of a type no card has: no candidate exists.
    const NOBODY: [Target; 1] = [Target::plain(1 << 2, 1 << 0, false)];

    struct Book;

    impl Program for Book {
        fn face(&self, _: u16, _: u8) -> Face {
            Face::default()
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
            let targets: &[Target] = match card {
                JAB => &ANY_PLAYER,
                HEX => &NOBODY,
                _ => return None,
            };
            Some(Spell {
                targets,
                timing: Timing::Instant,
                regs: 2,
                routine: 7,
                ..Spell::EMPTY
            })
        }
    }

    fn world() -> (Box<St>, Box<Dv>, Box<Scratch>, Log) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(5));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut log = Log {
            ev: Box::new([Event::ZERO; 8192]),
            n: 0,
        };
        let deck = [JAB; 20];
        let decks: [&[u16]; 4] = [&deck; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &Book, &mut *x);
            let mut cx = Ctx::<Undo, dyn gx_state::journal::FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        }
        (g, d, x, log)
    }

    /// A copy of `card` on the stack under seat 1.
    fn copy_of(g: &mut St, d: &mut Dv, log: &mut Log, card: u16) -> ObjRef {
        let slot = {
            let r = g.regions();
            (0..r.slots.len()).find(|&i| zone::bit(r.free, i)).unwrap()
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::stack(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | 1 << 24);
        emit::<Undo, dyn gx_state::journal::FullLog, St>(g, d, log, &ev, &[]).unwrap()
    }

    fn call(
        g: &mut St,
        d: &mut Dv,
        x: &mut Scratch,
        log: &mut Log,
        copy: ObjRef,
    ) -> Result<(), gx_core::control::StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, x);
        let mut cx = Ctx::<Undo, dyn gx_state::journal::FullLog, St, StoreRng>::new(g, d, log, &mut env);
        begin_new_targets(&mut cx, 1, copy)
    }

    /// CR 707.10c, 608.2b: a copy with no legal target has nothing to
    /// choose: no `Cast` frame is pushed, no mark is opened, and the store
    /// is as it was.
    #[test]
    fn a_copy_with_no_legal_target_poses_no_choice() {
        gx_alloc::alone!();
        let _s = serial();
        let (mut g, mut d, mut x, mut log) = world();
        let c = copy_of(&mut g, &mut d, &mut log, HEX);
        let before = Box::new(*g);
        let armed = gx_alloc::check::arm();
        let r = call(&mut g, &mut d, &mut x, &mut log, c);
        assert_eq!(armed.disarm(), 0);
        assert_eq!(r, Ok(()));
        assert!(*g == *before, "no frame, no mark");
    }
}
