//! An amount divided over a run word past eight places (CR 601.2c, 601.2d, 608.2b; #4344
//! design B, slice 5). Invented sorcery only: "N damage divided as you choose among any
//! number of target creatures", one place and a run word, whose routine is the one the
//! compile step gives it (`RUN_WORD`, a loop, `RUN_SHARE`, `DEAL_DAMAGE`). Its resolution runs
//! armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, cast, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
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
const SPELL: u16 = 1;
const BEAR: u16 = 9;
const FIRST: u32 = 300;

/// The routine `gx-compile` gives the word: the picks into `s1`, each dealt its share.
const BODY: &str = "RUN_WORD s1, #1\nBATCH_OPEN\nFOR_EACH_IN r0, s1, #6\nRUN_SHARE r1, r0, #1\n\
                    DEAL_DAMAGE ctx.self, r0, r1\nNEXT #2\nBATCH_CLOSE\nRET";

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

struct Book {
    ops: [Op; 12],
    n: usize,
    targets: &'static [Target],
    /// The amount divided (CR 601.2d).
    divide: u16,
}

impl Book {
    fn new(divide: u16) -> Self {
        let mut ops = [Op::ZERO; 12];
        let n = assemble(BODY, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            targets: Box::leak(Box::new([creature()])),
            divide,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 2, 0, 0, 0, 0, 0],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 0x22,
            routine: ROUTINE,
            divide: self.divide,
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
        (card == SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
    /// The word's own place is "up to": never decided.
    fn up_to_targets(&self, r: u16) -> u16 {
        u16::from(r == ROUTINE)
    }
    /// "Any number": no X bounds the word.
    fn target_counts(&self, _: u16) -> u16 {
        0
    }
    /// The word's place is entry 0; its picks start at entry 1.
    fn run_word(&self, r: u16) -> u8 {
        if r == ROUTINE { 2 } else { 0 }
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
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let deck = [SPELL; 20];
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
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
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
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }
    fn index(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        (0..d.count).find(|&i| want(self.code(d, i)))
    }
    fn has_done(&mut self, d: &Decision) -> bool {
        self.index(d, |c| class_of(c) == class::DONE).is_some()
    }
    fn offers(&mut self, d: &Decision, slot: u16) -> bool {
        let want = OBJECT_BASE + u32::from(slot);
        self.index(d, |c| class_of(c) == class::CHOOSE && arg_of(c) == want)
            .is_some()
    }
    fn pick(&mut self, d: &Decision, slot: u16) -> u16 {
        let want = OBJECT_BASE + u32::from(slot);
        self.index(d, |c| class_of(c) == class::CHOOSE && arg_of(c) == want)
            .unwrap_or_else(|| panic!("slot {slot} not offered"))
    }
    /// The answer that gives a share of `v`.
    fn share(&mut self, d: &Decision, v: u32) -> u16 {
        self.index(d, |c| class_of(c) == class::CHOOSE && arg_of(c) == v)
            .unwrap_or_else(|| panic!("share {v} not offered"))
    }
    fn add_mana(&mut self, n: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for seat in 0..4 {
                let key = mana::key(0, 2, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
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
    /// The spell's first target decision.
    fn cast(&mut self) -> Decision {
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
                    let i = (0..d.count)
                        .find(|&i| class_of(self.code(&d, i)) == class::CAST)
                        .expect("castable");
                    return self.next(&d, i);
                }
                self.add_mana(10);
                seeded = true;
            }
            o = self.try_apply(&d, 0).unwrap();
        }
        panic!("never reached priority");
    }
    /// The stack object on top.
    fn top(&mut self) -> ObjRef {
        self.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
            ObjRef {
                slot: s,
                incarnation: r.slots[usize::from(s)].incarnation,
            }
        })
    }
    fn shares(&mut self, o: ObjRef, n: usize) -> Vec<u16> {
        self.with(|cx| (0..n).map(|e| cast::share_of(cx.g, o, e)).collect())
    }
    fn stack_len(&mut self) -> usize {
        self.with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::stack(4)).len()
        })
    }
    /// Passes until the stack is empty.
    fn resolve(&mut self, mut d: Decision) {
        for _ in 0..40 {
            if self.stack_len() == 0 {
                return;
            }
            assert_eq!(d.kind, DecisionKind::Priority);
            let pass = self
                .index(&d, |c| class_of(c) == class::PASS)
                .expect("pass");
            d = self.next(&d, pass);
        }
        panic!("the stack never emptied");
    }
    fn on_battlefield(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::battlefield(4)
    }
    fn damage(&self, slot: u16) -> u32 {
        u32::from(self.g.slots[usize::from(slot)].damage)
    }
}

/// Picks `picks` in order, then `DONE` when the word is still open; the first share decision.
fn choose(w: &mut World, picks: &[u16]) -> Decision {
    let mut d = w.cast();
    for (k, &s) in picks.iter().enumerate() {
        assert!(w.offers(&d, s), "pick {k} offers its creature");
        let i = w.pick(&d, s);
        d = w.next(&d, i);
    }
    if w.has_done(&d) {
        let i = w.index(&d, |c| class_of(c) == class::DONE).unwrap();
        d = w.next(&d, i);
    }
    d
}

/// Answers every share decision with the lowest share it offers but the first's `first`.
fn divide(w: &mut World, mut d: Decision, first: u32) -> Decision {
    let mut k = 0;
    while d.kind == DecisionKind::Choose {
        let i = if k == 0 { w.share(&d, first) } else { 0 };
        d = w.next(&d, i);
        k += 1;
    }
    d
}

/// CR 601.2c, 601.2d, 608.2b: nine picks past the eight places, the amount of 10 divided 2
/// and 1 each; each pick's share is kept at its entry and dealt to it on resolution.
#[test]
fn nine_picks_take_their_own_shares_past_eight_places() {
    let mut w = World::new(Book::new(10));
    let b = w.bears(12);
    let d = choose(&mut w, &b[..9]);
    // The first share: at least 1, and 1 left for each of the eight after it.
    assert_eq!(w.codes(&d).iter().map(|&c| arg_of(c)).collect::<Vec<_>>(), [1, 2]);
    let p = divide(&mut w, d, 2);
    assert_eq!(p.kind, DecisionKind::Priority);
    let o = w.top();
    assert_eq!(w.shares(o, 11), [0, 2, 1, 1, 1, 1, 1, 1, 1, 1, 0]);
    let armed = gx_alloc::check::arm();
    w.resolve(p);
    assert_eq!(armed.disarm(), 0);
    assert!(!w.on_battlefield(b[0]), "the first pick is dealt 2");
    for &s in &b[1..9] {
        assert!(w.on_battlefield(s) && w.damage(s) == 1, "slot {s} is dealt its 1");
    }
    for &s in &b[9..] {
        assert!(w.on_battlefield(s) && w.damage(s) == 0, "slot {s} was not chosen");
    }
}

/// CR 601.2c, 601.2d: each target takes at least 1, so an amount of 9 ends the word at its
/// ninth pick though creatures are left: the next decision is the first share, forced to 1.
#[test]
fn the_amount_ends_the_picks_past_eight_places() {
    let mut w = World::new(Book::new(9));
    let b = w.bears(12);
    let mut d = w.cast();
    for &s in &b[..9] {
        let i = w.pick(&d, s);
        d = w.next(&d, i);
    }
    assert_eq!(d.kind, DecisionKind::Choose);
    assert!(!w.has_done(&d) && !w.offers(&d, b[9]), "no tenth pick");
    assert_eq!(w.codes(&d).iter().map(|&c| arg_of(c)).collect::<Vec<_>>(), [1]);
}

/// CR 608.2b: a pick gone before resolution loses its share, and the others keep theirs:
/// the share is the one written at each pick's entry, not one taken in order.
#[test]
fn a_pick_gone_before_resolution_loses_only_its_share() {
    let mut w = World::new(Book::new(10));
    let b = w.bears(12);
    let d = choose(&mut w, &b[..9]);
    let p = divide(&mut w, d, 2);
    w.destroy(b[0]);
    w.resolve(p);
    for &s in &b[1..9] {
        assert!(w.on_battlefield(s) && w.damage(s) == 1, "slot {s} is dealt its 1, not 2");
    }
}

/// CR 601.2c, 601.2d: 40 and 61 picks, the most whose shares the choice run holds, each take
/// their own share; the picks past the first 31 are in a run that has grown. With 61 no other
/// creature is there: a 62nd pick would have no room (below).
#[test]
fn picks_past_thirty_two_entries_take_their_own_shares() {
    for n in [31usize, 32, 40, 61] {
        let mut w = World::new(Book::new(n as u16 + 1));
        let b = w.bears(if n == 61 { 61 } else { 70 });
        let d = choose(&mut w, &b[..n]);
        assert_eq!(w.codes(&d).iter().map(|&c| arg_of(c)).collect::<Vec<_>>(), [1, 2]);
        let p = divide(&mut w, d, 2);
        assert_eq!(p.kind, DecisionKind::Priority, "{n} picks");
        let o = w.top();
        let mut want = vec![0, 2];
        want.resize(n + 1, 1);
        assert_eq!(w.shares(o, n + 1), want, "{n} picks");
        let armed = gx_alloc::check::arm();
        w.resolve(p);
        assert_eq!(armed.disarm(), 0);
        assert!(!w.on_battlefield(b[0]), "the first pick is dealt 2");
        for (k, &s) in b.iter().enumerate().skip(1) {
            let dealt = u32::from(k < n);
            assert!(w.on_battlefield(s) && w.damage(s) == dealt, "{n} picks, creature {k}");
        }
    }
}

/// CR 601.2d: an amount equal to the number of picks ends the word there, past 32 entries too.
#[test]
fn the_amount_ends_the_picks_past_thirty_two_entries() {
    let mut w = World::new(Book::new(45));
    let b = w.bears(60);
    let mut d = w.cast();
    for &s in &b[..45] {
        let i = w.pick(&d, s);
        d = w.next(&d, i);
    }
    assert!(!w.has_done(&d) && !w.offers(&d, b[45]), "no 46th pick");
    assert_eq!(w.codes(&d).iter().map(|&c| arg_of(c)).collect::<Vec<_>>(), [1]);
}

/// With 61 picks taken, one more to choose and enough to divide, the choice run has no room for
/// its share: a counted stall, never a word cut short (D6).
#[test]
fn a_share_past_the_choice_run_is_a_counted_stall() {
    let mut w = World::new(Book::new(70));
    let b = w.bears(70);
    let mut d = w.cast();
    for &s in &b[..60] {
        let i = w.pick(&d, s);
        d = w.next(&d, i);
    }
    let i = w.pick(&d, b[60]);
    match w.try_apply(&d, i) {
        Err(StepError::Stall(e)) => {
            assert_eq!((e.what, e.need, e.free), (Capacity::Pool, 63, 62));
        }
        other => panic!("{other:?}"),
    }
}
