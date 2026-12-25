//! A run word past eight places (CR 601.2c, 107.3, 115.1d) under a copy's new targets
//! (CR 707.10, 707.10c) and at the run's ceiling (D6). Invented spells only: "X target
//! creatures" and "any number of target creatures", each one place and a run word, and an
//! instant that copies a spell on the stack. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, cast, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{arg_of, class, class_of, code};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana, stack_word};
use gx_state::journal::{Capacity, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const COPY_ROUTINE: u16 = 8;
const SPELL: u16 = 1;
const COPIER: u16 = 2;
const BEAR: u16 = 9;
const FIRST: u32 = 300;
/// "X target creatures": the place's X maximum and minimum.
const EXACT_X: u16 = 0b1 | 0b1 << 8;

fn creature() -> Target {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: u128::from(CREATURE) << sig::TYPES,
        want: u128::from(CREATURE) << sig::TYPES,
        patch: patch::NONE,
    };
    f.n = 1;
    Target {
        zones: 1 << zone_code::BATTLEFIELD,
        types: CREATURE,
        players: false,
        filter: f,
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    }
}

static ON_STACK: [Target; 1] = [Target {
    zones: gx_view::ce::part::zone_bit::STACK,
    types: 0,
    players: false,
    filter: Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
}];

struct Book {
    ops: [Op; 4],
    n: usize,
    copy_ops: [Op; 4],
    copy_n: usize,
    targets: &'static [Target],
    /// "Any number" (no X, no count bit) rather than "X target".
    any: bool,
    /// "N target creatures": N places of one word, no run word (0: a run word).
    places: usize,
    /// The places are mode 0 of "choose one" (the other mode targets nothing).
    modal: bool,
    /// "Up to X target creatures": X bounds the picks and sets no minimum.
    up_to: bool,
}

impl Book {
    fn new(any: bool) -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("RET", &mut ops).unwrap() + 1;
        let mut copy_ops = [Op::ZERO; 4];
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
            targets: Box::leak(Box::new([creature()])),
            any,
            places: 0,
            modal: false,
            up_to: false,
        }
    }
    fn up_to_x() -> Self {
        Self {
            up_to: true,
            ..Self::new(false)
        }
    }
    fn places(modal: bool, n: usize) -> Self {
        Self {
            targets: Box::leak(vec![creature(); n].into_boxed_slice()),
            places: n,
            modal,
            ..Self::new(true)
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 2, 0, 0, 0, 0, 0],
            x: u8::from(!self.any && self.places == 0),
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            routine: ROUTINE,
            modes: if self.modal { 2 } else { 0 },
            ..Spell::EMPTY
        }
    }
    fn copier(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 1, 0, 0, 0, 0, 0],
            targets: &ON_STACK,
            timing: Timing::Instant,
            ops: &self.copy_ops[..self.copy_n],
            regs: 3,
            routine: COPY_ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if card == BEAR { CREATURE } else { INSTANT };
        Face {
            types,
            power: 2,
            toughness: 2,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        match card {
            SPELL => Some(self.spell()),
            COPIER => Some(self.copier()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            ROUTINE => Some(self.spell()),
            COPY_ROUTINE => Some(self.copier()),
            _ => None,
        }
    }
    /// The word's own place is "up to": never decided (the lowering's `UpTo(_, 0)`).
    /// Mode 0 holds every place; mode 1 none.
    fn mode_targets(&self, r: u16) -> &[u8] {
        match (r == ROUTINE && self.modal, self.places) {
            (true, 2) => &[0, 2, 2],
            (true, 3) => &[0, 3, 3],
            _ => &[],
        }
    }
    /// "N target creatures": each place past the first continues the first's word.
    fn up_to_targets(&self, r: u16) -> u16 {
        match (r == ROUTINE, self.places) {
            (true, n @ 1..) => (1..n).fold(0, |m, k| m | 1 << (8 + k)),
            (on, _) => u16::from(on),
        }
    }
    fn target_counts(&self, r: u16) -> u16 {
        match (r == ROUTINE && !self.any, self.up_to) {
            (true, false) => EXACT_X,
            (true, true) => 0b1,
            (false, _) => 0,
        }
    }
    /// The word's place is entry 0; its picks start at entry 1.
    fn run_word(&self, r: u16) -> u8 {
        if r == ROUTINE && self.places == 0 { 2 } else { 0 }
    }
    fn has_run_words(&self) -> bool {
        true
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    stalls: u32,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            stalls: 0,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let mut deck = [SPELL; 20];
        for c in deck.iter_mut().step_by(2) {
            *c = COPIER;
        }
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start(cx, &setup).unwrap();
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
    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let r = apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            d.tag,
            i,
        );
        self.stalls += env.stalls;
        r
    }
    fn next(&mut self, d: &Decision, i: u16) -> Decision {
        match self.try_apply(d, i).unwrap() {
            Outcome::Decision(d) => d,
            other => panic!("expected a decision: {other:?}"),
        }
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn index(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        (0..d.count).find(|&i| want(self.code(d, i)))
    }
    fn has_done(&mut self, d: &Decision) -> bool {
        self.index(d, |c| class_of(c) == class::DONE).is_some()
    }
    /// The answer that picks the object in `slot`.
    fn pick(&mut self, d: &Decision, slot: u16) -> u16 {
        let want = OBJECT_BASE + u32::from(slot);
        self.index(d, |c| class_of(c) == class::CHOOSE && arg_of(c) == want)
            .unwrap_or_else(|| panic!("slot {slot} not offered"))
    }
    fn add_black(&mut self, n: u16) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for seat in 0..4 {
                let key = mana::key(0, 2, mana::GENERIC);
                for n in [n.min(200) as u8, n.saturating_sub(200) as u8] {
                    let ev = Event::new(K::AddMana, b)
                        .with_seat(seat)
                        .with_c(mana::word(key, n));
                    cx.emit_with(&ev, &[]).unwrap();
                }
            }
        });
    }
    fn bears(&mut self, n: u32) -> Vec<u16> {
        (0..n)
            .map(|i| {
                self.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, FIRST + i, to, Cause::Create)
                        .with_b(u32::from(BEAR));
                    cx.emit_with(&ev, &[]).unwrap().slot
                })
            })
            .collect()
    }
    fn destroy(&mut self, slot: u16) {
        self.with(|cx| {
            let o = ObjRef {
                slot,
                incarnation: cx.g.regions().slots[usize::from(slot)].incarnation,
            };
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::graveyard(1), Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Destroy), &[])
                .unwrap();
        });
    }
    /// The first priority with mana in every pool, and the index of `card`'s cast.
    fn priority(&mut self, black: u16, card: u16) -> (Decision, u16) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap();
        let mut seeded = false;
        for _ in 0..400 {
            let Outcome::Decision(d) = o else {
                panic!("ended before priority: {o:?}");
            };
            if d.kind == DecisionKind::Priority {
                if seeded {
                    let i = self.cast_of(&d, card).expect("castable");
                    return (d, i);
                }
                self.add_black(black);
                seeded = true;
            }
            o = self.try_apply(&d, 0).unwrap();
        }
        panic!("never reached priority");
    }
    fn cast_of(&mut self, d: &Decision, card: u16) -> Option<u16> {
        (0..d.count).find(|&i| {
            let c = self.code(d, i);
            class_of(c) == class::CAST
                && self.g.slots[usize::from(cast::split(arg_of(c)).0)].card == card
        })
    }
    /// The run of the stack object on top.
    fn top_run(&mut self) -> Vec<u32> {
        self.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
            let o = ObjRef {
                slot: s,
                incarnation: r.slots[usize::from(s)].incarnation,
            };
            let (ts, n) = cast::targets_run(cx.g, o);
            ts[..n].to_vec()
        })
    }
}

/// Casts "X target creatures" with `x` at `picks`; the priority that follows.
fn cast_x(w: &mut World, x: u32, picks: &[u16]) -> Decision {
    let (d, i) = w.priority(x.max(38) as u16 + 2, SPELL);
    let dx = w.next(&d, i);
    let ix = w.index(&dx, |c| arg_of(c) == x).expect("X offered");
    let mut t = w.next(&dx, ix);
    for &s in picks {
        let i = w.pick(&t, s);
        t = w.next(&t, i);
    }
    t
}

/// Casts the copier at the spell on the stack and lets it resolve: the copy's first
/// new-targets decision, or priority when it asks none.
fn copy_it(w: &mut World, p: &Decision) -> Decision {
    let i = w.cast_of(p, COPIER).expect("copier castable");
    let aim = w.next(p, i);
    let mut d = w.next(&aim, 0);
    for _ in 0..4 {
        d = w.next(&d, 0);
    }
    d
}

fn slots(run: &[u32]) -> Vec<u16> {
    run.iter().map(|&v| ObjRef::from_u32(v).slot).collect()
}

/// CR 707.10, 707.10c, 601.2c: a copy of "X target creatures" cast with X = 9 asks each of
/// its nine picks anew, past the eight places, none open; the first and ninth change.
#[test]
fn a_copy_of_a_nine_pick_x_spell_asks_every_pick() {
    let mut w = World::new(Book::new(false));
    let b = w.bears(12);
    let p = cast_x(&mut w, 9, &b[..9]);
    assert_eq!(p.kind, DecisionKind::Priority);
    let mut d = copy_it(&mut w, &p);
    for k in 0..9 {
        assert_eq!(d.kind, DecisionKind::Choose, "pick {k} asked");
        assert!(!w.has_done(&d), "no pick of a copy is open");
        let to = match k {
            0 => b[9],
            8 => b[10],
            _ => b[k],
        };
        let i = w.pick(&d, to);
        d = w.next(&d, i);
    }
    assert_eq!(d.kind, DecisionKind::Priority);
    let run = w.top_run();
    assert_eq!(run.len(), 10);
    let want = [b[9], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[10]];
    assert_eq!(slots(&run[1..]), want);
}

/// CR 707.10c, 608.2b: a pick whose target left the battlefield is not listed, and `DONE`
/// keeps it as it is.
#[test]
fn a_copys_pick_whose_target_left_is_kept_by_done() {
    let mut w = World::new(Book::new(false));
    let b = w.bears(12);
    let p = cast_x(&mut w, 9, &b[..9]);
    let gone = w.top_run()[4];
    w.destroy(b[3]);
    let mut d = copy_it(&mut w, &p);
    for k in 0..9 {
        assert_eq!(d.kind, DecisionKind::Choose, "pick {k} asked");
        let i = if k == 3 {
            let want = OBJECT_BASE + u32::from(b[3]);
            assert!(w.index(&d, |c| arg_of(c) == want).is_none());
            w.index(&d, |c| class_of(c) == class::DONE).expect("DONE keeps it")
        } else {
            assert!(!w.has_done(&d));
            w.pick(&d, b[k])
        };
        d = w.next(&d, i);
    }
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.top_run()[4], gone);
}

/// CR 707.10c: a pick whose one answer is the target it has is not asked: with nine
/// creatures, the ninth pick has no other.
#[test]
fn a_copys_pick_with_nothing_else_to_choose_is_not_asked() {
    let mut w = World::new(Book::new(false));
    let b = w.bears(9);
    let p = cast_x(&mut w, 9, &b);
    let mut d = copy_it(&mut w, &p);
    let mut asked = 0;
    while d.kind == DecisionKind::Choose {
        let i = w.pick(&d, b[asked]);
        d = w.next(&d, i);
        asked += 1;
    }
    assert_eq!(asked, 8);
    assert_eq!(slots(&w.top_run()[1..]), b);
}

/// CR 601.2c, 107.3 (#6670): an X at and past the short run's 32 entries takes every pick.
#[test]
fn an_x_past_thirty_two_entries_takes_every_pick() {
    for x in [31, 32, 33, 70] {
        let mut w = World::new(Book::new(false));
        let b = w.bears(x + 1);
        let b = &b[..x as usize];
        let p = cast_x(&mut w, x, b);
        assert_eq!(p.kind, DecisionKind::Priority);
        assert_eq!(slots(&w.top_run()[1..]), b);
        assert_eq!(w.stalls, 0);
    }
}

/// CR 601.2c, D6 (#6670): the largest X a run holds is 254; one more is offered, and
/// announcing it is a counted capacity stall, never a shorter run.
#[test]
fn an_x_past_what_a_run_holds_is_a_counted_stall() {
    let most = stack_word::MAX_TARGETS as u32 - 1;
    let mut w = World::new(Book::new(false));
    let b = w.bears(most + 1);
    cast_x(&mut w, most, &b[..1]);
    assert_eq!((w.top_run().len(), w.stalls), (stack_word::MAX_TARGETS, 0));
    let mut w = World::new(Book::new(false));
    w.bears(most + 1);
    let (d, i) = w.priority(most as u16 + 3, SPELL);
    let dx = w.next(&d, i);
    let ix = w.index(&dx, |c| arg_of(c) == most + 1).expect("X offered");
    let r = w.try_apply(&dx, ix);
    assert!(
        matches!(r, Err(StepError::Stall(c)) if c.what == Capacity::Pool),
        "{r:?}"
    );
    assert_eq!(w.stalls, 1);
}

/// CR 601.2c (#6670): "up to X" with X one past the run's room is cast with fewer
/// targets: two of two candidates, or two of many and `DONE`. No stall.
#[test]
fn an_up_to_x_run_past_its_room_takes_fewer_targets() {
    let past = stack_word::MAX_RUN as u32;
    let mut w = World::new(Book::up_to_x());
    let b = w.bears(2);
    let p = cast_x(&mut w, past, &b);
    assert_eq!((p.kind, w.stalls), (DecisionKind::Priority, 0));
    assert_eq!(slots(&w.top_run()[1..3]), b);
    let mut w = World::new(Book::up_to_x());
    let b = w.bears(33);
    let d = cast_x(&mut w, past, &b[..2]);
    let done = w.index(&d, |c| class_of(c) == class::DONE).expect("may stop");
    assert_eq!(w.next(&d, done).kind, DecisionKind::Priority);
    assert_eq!(w.stalls, 0);
}

/// CR 601.2c, 115.1d: an "any number" run with more candidates than its room, ended by
/// `DONE`, is the caster's choice, not a full run: no stall.
#[test]
fn done_ends_an_any_number_run_with_more_candidates_than_room() {
    let mut w = World::new(Book::new(true));
    let b = w.bears(33);
    let (p, i) = w.priority(40, SPELL);
    let mut d = w.next(&p, i);
    let i = w.pick(&d, b[0]);
    d = w.next(&d, i);
    let done = w.index(&d, |c| class_of(c) == class::DONE).expect("may stop");
    assert_eq!(w.next(&d, done).kind, DecisionKind::Priority);
    assert_eq!(w.stalls, 0);
}

/// CR 601.2c (#6670): an "up to X" word that fills its first 32 entries asks on while X and
/// the candidates allow it, and ends at X.
#[test]
fn an_up_to_x_run_filled_past_its_room_asks_on() {
    let x = stack_word::MAX_RUN;
    for bears in [x - 1, x, x + 2] {
        let mut w = World::new(Book::up_to_x());
        let b = w.bears(bears as u32);
        let b = &b[..bears.min(x)];
        let p = cast_x(&mut w, x as u32, b);
        assert_eq!((p.kind, w.stalls), (DecisionKind::Priority, 0), "{bears}");
        assert_eq!(slots(&w.top_run()[1..]), b);
    }
}

/// CR 601.2c, 115.1d: `DONE` ends a run that grew; what it did not take stays unchosen.
#[test]
fn done_ends_a_run_that_grew() {
    let mut w = World::new(Book::up_to_x());
    let b = w.bears(60);
    let d = cast_x(&mut w, 60, &b[..40]);
    let done = w.index(&d, |c| class_of(c) == class::DONE).expect("may stop");
    assert_eq!(w.next(&d, done).kind, DecisionKind::Priority);
    let run = w.top_run();
    assert_eq!(slots(&run[1..41]), b[..40]);
    assert!(run[41..].iter().all(|&v| v == stack_word::UNCHOSEN));
}

/// Picks the first listed creature of an "any number" run until it ends or stalls.
fn take_all(w: &mut World, bears: u32) -> (Result<Outcome, StepError>, usize) {
    let b = w.bears(bears);
    let (d, i) = w.priority(40, SPELL);
    let mut d = w.next(&d, i);
    for (k, &s) in b.iter().enumerate() {
        assert_eq!(w.code(&d, 1), code(class::CHOOSE, OBJECT_BASE + u32::from(s)));
        match w.try_apply(&d, 1) {
            Ok(Outcome::Decision(n)) if n.kind == DecisionKind::Choose => d = n,
            r => {
                assert_eq!(slots(&w.top_run()[1..k + 2]), b[..=k]);
                return (r, k + 1);
            }
        }
    }
    panic!("the run never ended");
}

/// CR 601.2c, 115.1d, D6 (#6670): an "any number" run takes every candidate, also past its
/// first 32 entries, up to the 254 picks a run holds; full there with a candidate left it is
/// a counted stall, not a word cut short.
#[test]
fn an_any_number_run_takes_every_candidate_a_run_holds() {
    let most = stack_word::MAX_TARGETS as u32 - 1;
    for bears in [31, 32, 33, 64, 100, most] {
        let mut w = World::new(Book::new(true));
        let (r, picked) = take_all(&mut w, bears);
        assert!(
            matches!(r, Ok(Outcome::Decision(d)) if d.kind == DecisionKind::Priority),
            "{bears}: {r:?}"
        );
        assert_eq!((picked, w.stalls), (bears as usize, 0));
    }
    let mut w = World::new(Book::new(true));
    let (r, picked) = take_all(&mut w, most + 1);
    assert!(
        matches!(r, Err(StepError::Stall(c)) if c.what == Capacity::Pool),
        "{r:?}"
    );
    assert_eq!((picked, w.stalls), (most as usize, 1));
}

/// CR 707.10, 707.10c (#6670): a copy of a spell with 40 targets has all 40, and asks each
/// of them anew.
#[test]
fn a_copy_of_a_forty_target_spell_asks_every_pick() {
    let mut w = World::new(Book::new(true));
    let b = w.bears(41);
    let (d, i) = w.priority(40, SPELL);
    let mut d = w.next(&d, i);
    for &s in &b[..40] {
        let i = w.pick(&d, s);
        d = w.next(&d, i);
    }
    let done = w.index(&d, |c| class_of(c) == class::DONE).expect("may stop");
    let p = w.next(&d, done);
    let d = copy_it(&mut w, &p);
    let asked = walk(&mut w, d, |k| Some(if k == 39 { b[40] } else { b[k] }));
    assert_eq!(asked, 40);
    let run = slots(&w.top_run()[1..41]);
    assert_eq!((&run[..39], run[39]), (&b[..39], b[40]));
}

/// Answers a copy's new targets until priority: at each decision the object `want` gives
/// for the decision's number, when offered, else `DONE`, else the first answer. Every
/// decision posed must list an answer. The number of decisions asked.
fn walk(w: &mut World, mut d: Decision, want: impl Fn(usize) -> Option<u16>) -> usize {
    let mut asked = 0;
    while d.kind == DecisionKind::Choose {
        assert!(d.count > 0, "decision {asked} of the copy is posed with no option");
        let to = want(asked).map(|s| OBJECT_BASE + u32::from(s));
        let i = w
            .index(&d, |c| class_of(c) == class::CHOOSE && Some(arg_of(c)) == to)
            .or_else(|| w.index(&d, |c| class_of(c) == class::DONE))
            .unwrap_or(0);
        d = w.next(&d, i);
        asked += 1;
    }
    assert_eq!(d.kind, DecisionKind::Priority);
    asked
}

/// CR 707.10c, 115.3, 601.2c (#6491): nine picks at nine creatures, the first creature
/// gone. Changing the first pick to the second's creature would leave the last pick of the
/// chain that follows nothing to take, so the first may only keep its target and is not
/// asked. The others may still trade creatures: each takes the next one's, and the last
/// moves to the second's.
#[test]
fn a_copys_pick_never_takes_a_target_a_later_pick_cannot_replace() {
    let mut w = World::new(Book::new(false));
    let b = w.bears(9);
    let p = cast_x(&mut w, 9, &b);
    w.destroy(b[0]);
    let d = copy_it(&mut w, &p);
    assert!(!w.has_done(&d), "the first pick is kept unasked");
    let asked = walk(&mut w, d, |k| b.get(k + 2).copied());
    assert_eq!(asked, 8);
    let want = [b[0], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[1]];
    assert_eq!(slots(&w.top_run()[1..]), want);
}

/// CR 707.10c, 115.3, 601.2c (#6491): nine picks at nine of ten creatures, the first and
/// the sixth gone. The first pick may change (one creature is spare), and takes the
/// second's; the second moves to the spare. The sixth pick then has no spare left and is
/// kept as it is, unasked.
#[test]
fn a_copys_pick_with_a_gone_target_changes_only_while_a_target_is_spare() {
    let mut w = World::new(Book::new(false));
    let b = w.bears(10);
    let p = cast_x(&mut w, 9, &b[..9]);
    let gone = w.top_run()[6];
    w.destroy(b[0]);
    w.destroy(b[5]);
    let mut d = copy_it(&mut w, &p);
    assert!(w.has_done(&d), "the first pick may keep its gone target");
    for (k, to) in [b[1], b[9], b[2], b[3], b[4], b[6], b[7]].into_iter().enumerate() {
        assert_eq!(d.kind, DecisionKind::Choose, "decision {k}");
        if k == 5 {
            assert!(!w.has_done(&d), "the sixth pick is kept unasked");
        }
        let i = w.pick(&d, to);
        d = w.next(&d, i);
    }
    assert_eq!(d.kind, DecisionKind::Priority);
    let run = w.top_run();
    let want = [b[1], b[9], b[2], b[3], b[4], b[5], b[6], b[7], b[8]];
    assert_eq!(slots(&run[1..]), want);
    assert_eq!(run[6], gone);
}

/// CR 707.10c, 115.3, 601.2c: "two target creatures" at two creatures, the first gone. A
/// copy of it is asked nothing when no creature is spare (it takes no new targets, as the
/// word has one legal target for two places); with a spare, the first place takes the
/// second's creature and the second moves to the spare. No place is posed with no answer,
/// with or without the joint lookahead (a modal spell has none).
#[test]
fn a_copys_place_never_takes_a_target_a_later_place_cannot_replace() {
    for (modal, spare) in [(false, false), (true, false), (false, true), (true, true)] {
        copy_of_places(modal, spare);
    }
}

/// [`a_copys_place_never_takes_a_target_a_later_place_cannot_replace`] for "two target
/// creatures", alone or as mode 0 of "choose one", with or without a third creature.
fn copy_of_places(modal: bool, spare: bool) {
    let mut w = World::new(Book::places(modal, 2));
    let b = w.bears(2 + u32::from(spare));
    let t = cast_places(&mut w, modal, &b[..2]);
    let run = w.top_run();
    w.destroy(b[0]);
    let d = copy_it(&mut w, &t);
    let asked = walk(&mut w, d, |k| b.get(k + 1).copied());
    if spare {
        assert_eq!((asked, slots(&w.top_run())), (2, vec![b[1], b[2]]), "{modal}");
    } else {
        assert_eq!((asked, w.top_run()), (0, run), "{modal}");
    }
}

/// Casts "N target creatures", alone or as mode 0 of "choose one", at `picks`; the
/// priority that follows.
fn cast_places(w: &mut World, modal: bool, picks: &[u16]) -> Decision {
    let (d, i) = w.priority(40, SPELL);
    let mut t = w.next(&d, i);
    if modal {
        assert_eq!(t.kind, DecisionKind::Choose, "the mode");
        t = w.next(&t, 0);
    }
    for &s in picks {
        let i = w.pick(&t, s);
        t = w.next(&t, i);
    }
    assert_eq!(t.kind, DecisionKind::Priority);
    t
}

/// CR 707.10c, 115.7 (#6506): "two target creatures" at two creatures, both gone, and a
/// third on the battlefield. The copy is asked: its first place may take the third
/// creature or keep its gone target. Once the first takes it, the second has nothing else
/// and is kept unasked; once the first is kept, the second may take it.
#[test]
fn a_copys_place_whose_target_is_gone_may_take_a_spare_creature() {
    for (modal, first) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut w = World::new(Book::places(modal, 2));
        let b = w.bears(3);
        let p = cast_places(&mut w, modal, &b[..2]);
        let run = w.top_run();
        w.destroy(b[0]);
        w.destroy(b[1]);
        let d = copy_it(&mut w, &p);
        assert_eq!(d.kind, DecisionKind::Choose, "the copy is asked ({modal})");
        assert!(w.has_done(&d), "the first place may keep its gone target");
        let asked = walk(&mut w, d, |k| (first == (k == 0)).then_some(b[2]));
        let now = w.top_run();
        if first {
            assert_eq!((asked, slots(&now)[0], now[1]), (1, b[2], run[1]), "{modal}");
        } else {
            assert_eq!((asked, now[0], slots(&now)[1]), (2, run[0], b[2]), "{modal}");
        }
    }
}

/// CR 707.10c, 115.3, 601.2c (#6506): "three target creatures" at three creatures, the
/// first gone and none spare. Were the first place to take the second's creature, the
/// second would take the third's and the third would have nothing left. So the first may
/// only keep its gone target and is not asked; the second and third may still trade.
#[test]
fn a_copys_place_with_a_gone_target_is_kept_when_no_creature_is_spare() {
    for modal in [false, true] {
        let mut w = World::new(Book::places(modal, 3));
        let b = w.bears(3);
        let p = cast_places(&mut w, modal, &b);
        w.destroy(b[0]);
        let d = copy_it(&mut w, &p);
        assert_eq!(d.kind, DecisionKind::Choose, "the copy is asked ({modal})");
        assert!(!w.has_done(&d), "the first place is kept unasked");
        let asked = walk(&mut w, d, |k| [b[2], b[1]].get(k).copied());
        let want = vec![b[0], b[2], b[1]];
        assert_eq!((asked, slots(&w.top_run())), (2, want), "{modal}");
    }
}
