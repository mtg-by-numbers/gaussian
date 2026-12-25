//! Kicked-only targets (CR 702.33g, 601.2b, 601.2c, 707.10c; F24): an unkicked
//! spell is cast as if it did not have them, a kicked one chooses them, a kick
//! that would lead to a target with no candidate is not offered, and a copy
//! asks only the targets its kick flags allow. Every run is armed: zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::cast::{self, Asked};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::casting::{self, Casting};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Pips, Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const ROUTINE: u16 = 7;
const COPY_ROUTINE: u16 = 8;
const STUB_BOLT: u16 = 1;
const STUB_COPY: u16 = 2;

const PLAYER: Target = Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
};
const KICKED: Target = Target {
    kicked_only: true,
    ..PLAYER
};
/// A permanent target: no candidate while the battlefield is empty.
const KICKED_PERMANENT: Target = Target {
    zones: gx_view::ce::part::zone_bit::BATTLEFIELD,
    players: false,
    kicked_only: true,
    ..PLAYER
};
const UNKICKED_PERMANENT: Target = Target {
    zones: gx_view::ce::part::zone_bit::BATTLEFIELD,
    players: false,
    unkicked_only: true,
    ..PLAYER
};
const UNKICKED_PLAYER: Target = Target {
    unkicked_only: true,
    ..PLAYER
};
static TWO: [Target; 2] = [PLAYER, KICKED];
static TWO_NONE: [Target; 2] = [PLAYER, KICKED_PERMANENT];
static BAD_ORDER: [Target; 2] = [KICKED, PLAYER];
static BAD_UNKICKED_ORDER: [Target; 2] = [UNKICKED_PLAYER, PLAYER];
static UNKICKED_OR_ANY: [Target; 3] = [UNKICKED_PERMANENT, KICKED_PERMANENT, KICKED_PERMANENT];
const DRAIN: &str = "LOSE_LIFE r0, #1\nLOSE_LIFE r1, #2\nRET";
const KICK1: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];

struct Book {
    ops: [Op; 12],
    n: usize,
    copy_ops: [Op; 8],
    copy_n: usize,
    cost: Pips,
    targets: &'static [Target],
    modes: u8,
    x: bool,
    castings: [Casting; 3],
    n_castings: usize,
    face_types: u16,
    up_to: u16,
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 12];
        let n = assemble(text, &mut ops).unwrap() + 1;
        let mut copy_ops = [Op::ZERO; 8];
        let copy_n = assemble(
            "COPY_STACK_OBJECT r1, r0, ctx.controller\nRET",
            &mut copy_ops,
        )
        .unwrap()
            + 1;
        Self {
            ops,
            n,
            copy_ops,
            copy_n,
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets,
            modes: 0,
            x: false,
            castings: [Casting::NONE; 3],
            n_castings: 0,
            face_types: types::INSTANT,
            up_to: 0,
        }
    }

    fn with_up_to(mut self, up_to: u16) -> Self {
        self.up_to = up_to;
        self
    }

    fn with_kicker(mut self, pips: Pips) -> Self {
        self.castings[self.n_castings] = Casting {
            flags: casting::flag::KICK,
            pips,
            ..Default::default()
        };
        self.n_castings += 1;
        self
    }

    fn with_multikicker(mut self, pips: Pips) -> Self {
        self.castings[self.n_castings] = Casting {
            flags: casting::flag::MULTI,
            pips,
            ..Default::default()
        };
        self.n_castings += 1;
        self
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            additional: [0; 8],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 4,
            routine: ROUTINE,
            modes: self.modes,
            x: u8::from(self.x),
            divide: 0,
            gift: false,
        }
    }

    fn copy_spell(&self) -> Spell<'_> {
        static STACK_TGT: [Target; 1] = [Target {
            zones: gx_view::ce::part::zone_bit::STACK,
            types: 0,
            players: false,
            filter: gx_prog::filter::Filter::ANY,
            gift_only: false,
            kicked_only: false,
            unkicked_only: false,
        }];
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            additional: [0; 8],
            targets: &STACK_TGT,
            timing: Timing::Instant,
            ops: &self.copy_ops[..self.copy_n],
            consts: &[],
            regs: 3,
            routine: COPY_ROUTINE,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == STUB_COPY {
            Face {
                types: types::INSTANT,
                ..Face::default()
            }
        } else {
            Face {
                types: self.face_types,
                power: 2,
                toughness: 2,
                ..Face::default()
            }
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_casting(&self) -> bool {
        self.n_castings > 0
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == STUB_COPY {
            &[]
        } else {
            &self.castings[..self.n_castings]
        }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card == STUB_COPY {
            Some(self.copy_spell())
        } else {
            Some(self.spell())
        }
    }
    fn up_to_targets(&self, r: u16) -> u16 {
        if r == ROUTINE { self.up_to } else { 0 }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            ROUTINE => Some(self.spell()),
            COPY_ROUTINE => Some(self.copy_spell()),
            _ => None,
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

const DECK: [u16; 20] = [STUB_BOLT; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        Self::with_deck(book, &DECK)
    }

    fn with_deck(book: Book, deck: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }

    /// The position after answer `i`. Which mana pays the cost is taken as the engine would
    /// (CR 118.3a).
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut o = self.apply_one(d, i);
        while let Outcome::Decision(q) = o
            && q.kind == DecisionKind::Choose
            && self.with(|cx| cx.frame(q.frame)).is_some_and(|f| {
                f.kind == FrameKind::Cast && f.pc == gx_core::control::cast::stage::PAY
            })
        {
            o = self.apply_one(&q, 0);
        }
        o
    }
    fn apply_one(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn asked(&mut self, d: &Decision) -> Option<Asked> {
        cast::asked(&mut *self.g, &self.book, d.frame)
    }

    fn add_mana(&mut self, seat: u8, entries: &[(u8, u8)]) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for &(ty, n) in entries {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    /// Passes until a priority decision lists a cast, seeding `mana` per seat.
    fn until_cast(&mut self, mana_entries: &[(u8, u8)]) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_mana(s, mana_entries);
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn top_stack(w: &mut World) -> ObjRef {
    w.with(|cx| {
        let r = cx.g.regions();
        let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
        ObjRef {
            slot: s,
            incarnation: r.slots[s as usize].incarnation,
        }
    })
}

fn pass_round(w: &mut World, p: Decision) -> Decision {
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    decision(o)
}

fn find_cast(w: &mut World, d: &Decision, want_card: u16) -> u16 {
    for i in 0..d.count {
        let c = w.code(d, i);
        if class_of(c) == class::CAST {
            let (slot, _, _) = cast::split(arg_of(c));
            if w.g.slots[slot as usize].card == want_card {
                return i;
            }
        }
    }
    panic!("card {want_card} not castable");
}

/// Passes one decision (a target answer): the next is a target decision, or
/// priority.
fn tgt(w: &mut World, d: &Decision, seat: usize) -> Decision {
    assert_eq!(w.asked(d), Some(Asked::Other), "a target is asked");
    decision(w.apply(d, seat as u16))
}

/// CR 702.33g: an unkicked cast announces one target and resolves on it.
#[test]
fn an_unkicked_spell_announces_one_target() {
    let book = Book::new(DRAIN, &TWO).with_kicker(KICK1);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let (seat, t) = (prio.seat as usize, (prio.seat as usize + 1) % 4);
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, 1));
    assert_eq!(w.asked(&d_kick), Some(Asked::Kick(KICK1, false)));
    let d_tgt = decision(w.apply(&d_kick, 0));
    let p = tgt(&mut w, &d_tgt, t);
    assert_eq!(p.kind, DecisionKind::Priority, "no second target");
    assert_eq!(w.pool_units(seat), 2);
    let _ = pass_round(&mut w, p);
    assert_eq!(w.life(t), 19);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33g, 601.2c: a kicked cast announces both targets, after the kick.
#[test]
fn a_kicked_spell_announces_both_targets() {
    let book = Book::new(DRAIN, &TWO).with_kicker(KICK1);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let (t0, t1) = ((prio.seat as usize + 1) % 4, (prio.seat as usize + 2) % 4);
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, 1));
    let d_a = decision(w.apply(&d_kick, 1));
    let d_b = tgt(&mut w, &d_a, t0);
    assert_eq!(d_b.kind, DecisionKind::Choose, "the kicked-only target");
    let p = tgt(&mut w, &d_b, t1);
    assert_eq!(p.kind, DecisionKind::Priority);
    let _ = pass_round(&mut w, p);
    assert_eq!((w.life(t0), w.life(t1)), (19, 18));
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33g, 702.33c: a multikicker count of two is kicked: both targets.
#[test]
fn a_multikicked_spell_announces_both_targets() {
    let book = Book::new(DRAIN, &TWO).with_multikicker(KICK1);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let (t0, t1) = ((prio.seat as usize + 1) % 4, (prio.seat as usize + 2) % 4);
    let armed = gx_alloc::check::arm();
    let d_mk = decision(w.apply(&prio, 1));
    let d_a = decision(w.apply(&d_mk, 2));
    let d_b = tgt(&mut w, &d_a, t0);
    let p = tgt(&mut w, &d_b, t1);
    assert_eq!(p.kind, DecisionKind::Priority);
    let _ = pass_round(&mut w, p);
    assert_eq!((w.life(t0), w.life(t1)), (19, 18));
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33g, 702.33b: the second of two kickers alone kicks the spell.
#[test]
fn a_second_kicker_alone_announces_both_targets() {
    let book = Book::new(DRAIN, &TWO)
        .with_kicker(KICK1)
        .with_kicker([0, 0, 0, 0, 1, 0, 0, 0]);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (4, 1), (5, 1)]);
    let (t0, t1) = ((prio.seat as usize + 1) % 4, (prio.seat as usize + 2) % 4);
    let armed = gx_alloc::check::arm();
    let d_k0 = decision(w.apply(&prio, 1));
    let d_k1 = decision(w.apply(&d_k0, 0));
    let d_a = decision(w.apply(&d_k1, 1));
    let d_b = tgt(&mut w, &d_a, t0);
    let p = tgt(&mut w, &d_b, t1);
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33g, F24: with no legal candidate for the kicked-only target the
/// kick is not offered, and the spell is still cast unkicked.
#[test]
fn a_kick_with_no_candidate_for_its_target_is_not_offered() {
    let book = Book::new(DRAIN, &TWO_NONE).with_kicker(KICK1);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let t = (prio.seat as usize + 1) % 4;
    let armed = gx_alloc::check::arm();
    let d = decision(w.apply(&prio, 1));
    assert_eq!(w.asked(&d), Some(Asked::Other), "no kick is asked");
    let p = tgt(&mut w, &d, t);
    assert_eq!(p.kind, DecisionKind::Priority);
    let o = top_stack(&mut w);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        0
    );
    let _ = pass_round(&mut w, p);
    assert_eq!(w.life(t), 19);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33g, 601.2c: a kicked-only target before an always target is a
/// program error: the cast is abandoned.
#[test]
fn a_kicked_only_target_before_an_always_target_is_abandoned() {
    let book = Book::new(DRAIN, &BAD_ORDER).with_kicker(KICK1);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let r = apply::<J, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut NoLog, &mut env, prio.tag, 1);
    // The frame is pushed by the answer; the program error surfaces when it runs.
    let r =
        r.and_then(|_| step::<J, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut NoLog, &mut env));
    assert!(r.is_err(), "{r:?}");
}

/// Casts the spell kicked or not, lets the copy spell copy it, and counts the
/// target decisions the copy asks before priority returns.
fn copy_targets(kicked: bool) -> usize {
    let book = Book::new(DRAIN, &TWO).with_kicker(KICK1);
    let mut deck = [STUB_BOLT; 20];
    for c in deck.iter_mut().step_by(2) {
        *c = STUB_COPY;
    }
    let mut w = World::with_deck(book, &deck);
    let prio = w.until_cast(&[(3, 2), (5, 2)]);
    let (t0, t1) = ((prio.seat as usize + 1) % 4, (prio.seat as usize + 2) % 4);
    let i_bolt = find_cast(&mut w, &prio, STUB_BOLT);
    let d_kick = decision(w.apply(&prio, i_bolt));
    let mut d = decision(w.apply(&d_kick, u16::from(kicked)));
    d = tgt(&mut w, &d, t0);
    if kicked {
        d = tgt(&mut w, &d, t1);
    }
    assert_eq!(d.kind, DecisionKind::Priority);
    let i_copy = find_cast(&mut w, &d, STUB_COPY);
    let d_ctgt = decision(w.apply(&d, i_copy));
    let p2 = decision(w.apply(&d_ctgt, 0));
    // Resolve the copy spell: the copy of the bolt asks its new targets.
    let mut o = Outcome::Decision(p2);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    let mut asked = 0;
    while let Outcome::Decision(d) = o {
        if d.kind != DecisionKind::Choose {
            break;
        }
        asked += 1;
        o = w.apply(&d, 0);
    }
    asked
}

/// CR 707.10, 707.10c, 702.33g: a copy of a kicked spell keeps both targets
/// (asks both); a copy of an unkicked one asks no kicked-only target.
#[test]
fn a_copy_asks_the_targets_its_kicks_allow() {
    assert_eq!(copy_targets(true), 2);
    assert_eq!(copy_targets(false), 1);
}

/// CR 702.33d, 601.2c: with no permanent, an unkicked-only + optional
/// kicked-only spell is castable only when the kicker is payable; kick=1 only,
/// target ask is `DONE` only, and it resolves with zero allocations.
#[test]
fn unkicked_only_with_no_candidate_is_castable_only_when_kicker_payable() {
    let mk = || {
        Book::new("RET", &UNKICKED_OR_ANY)
            .with_kicker(KICK1)
            .with_up_to(0b0000_0100_0000_0110)
    };
    let mut w0 = World::new(mk());
    let mut o = w0.step();
    let seat = loop {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            w0.add_mana(d.seat, &[(3, 1)]);
            break d.seat;
        }
        o = w0.apply(&d, 0);
    };
    assert!(!w0.with(|cx| {
        (0..cx.g.regions().slots.len() as u16)
            .any(|si| cast::castable(cx, seat, si).unwrap_or(false))
    }));
    let mut w = World::new(mk());
    let prio = w.until_cast(&[(3, 1), (5, 1)]);
    let cast_idx = (0..prio.count)
        .find(|&i| class_of(w.code(&prio, i)) == class::CAST)
        .expect("castable kicked");
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, cast_idx));
    assert_eq!((d_kick.count, arg_of(w.code(&d_kick, 0))), (1, 1));
    // CR 601.2c: the optional target with no candidate is not asked.
    let p = decision(w.apply(&d_kick, 0));
    assert_eq!(p.kind, DecisionKind::Priority);
    let _ = pass_round(&mut w, p);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn an_unkicked_only_target_before_a_plain_target_is_abandoned() {
    let mut w = World::new(Book::new(DRAIN, &BAD_UNKICKED_ORDER).with_kicker(KICK1));
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let r = apply::<J, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut NoLog, &mut env, prio.tag, 1)
        .and_then(|_| step::<J, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut NoLog, &mut env));
    assert!(r.is_err(), "{r:?}");
}
