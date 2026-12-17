//! Optional ("up to N") target specs whose filter reads X must not block
//! casting or withhold X values when zero candidates match (CR 107.3a, 115.6,
//! 601.2b, 601.2c). Invented spells only. Every engine call runs armed with
//! zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, cast, step};
use gx_core::exec::zone_code;
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, needs, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const BEAR: u16 = 9;
const IN_PLAY: u8 = 1 << zone_code::BATTLEFIELD;
const FIRST: u32 = 300;

/// Creature on the battlefield with toughness <= X (CR 107.3a).
fn creature_toughness_le_x() -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: u128::from(CREATURE) << sig::TYPES,
        want: u128::from(CREATURE) << sig::TYPES,
        patch: patch::NONE,
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::TOUGHNESS,
        cmp: cmp::LE | cmp::OPND0,
        value: 0,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.needs = needs::X;
    f
}

/// "Destroy up to three target creatures with toughness X or less."
fn up_to_three_targets() -> &'static [Target] {
    let f = creature_toughness_le_x();
    let t = Target {
        zones: IN_PLAY,
        types: CREATURE,
        players: false,
        filter: f,
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    };
    Box::leak(Box::new([t, t, t]))
}

/// A creature on the battlefield, no atom reading X.
fn any_creature() -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: u128::from(CREATURE) << sig::TYPES,
        want: u128::from(CREATURE) << sig::TYPES,
        patch: patch::NONE,
    };
    f.n = 1;
    f
}

/// "Destroy X target creatures": a word of three places.
fn three_targets() -> &'static [Target] {
    let t = Target {
        zones: IN_PLAY,
        types: CREATURE,
        players: false,
        filter: any_creature(),
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    };
    Box::leak(Box::new([t, t, t]))
}

struct Book {
    ops: [Op; 4],
    n: usize,
    targets: &'static [Target],
    up_to: u16,
    counts: u16,
}

impl Book {
    fn new(up_to: u16) -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("RET", &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            targets: up_to_three_targets(),
            up_to,
            counts: 0,
        }
    }
    /// A word of three creatures whose number the announced X bounds.
    fn counted(up_to: u16, counts: u16) -> Self {
        Self {
            targets: three_targets(),
            counts,
            ..Self::new(up_to)
        }
    }
    fn spell(&self) -> Spell<'_> {
        // {X}{B}{B}
        Spell {
            cost: [0, 0, 2, 0, 0, 0, 0, 0],
            x: 1,
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == BEAR {
            Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            }
        } else {
            Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card != BEAR).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
    fn up_to_targets(&self, routine: u16) -> u16 {
        if routine == ROUTINE { self.up_to } else { 0 }
    }
    fn target_counts(&self, routine: u16) -> u16 {
        if routine == ROUTINE { self.counts } else { 0 }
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

const DECK: [u16; 20] = [1; 20];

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
        let decks: [&[u16]; 4] = [&DECK; 4];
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
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn add_black(&mut self, seat: u8, n: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let key = mana::key(0, 2, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    fn put_bear(&mut self, slot: u32, seat: u8) {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(BEAR));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
    }
    fn first_priority_with_mana(&mut self, black_mana: u8) -> Decision {
        let mut o = self.step();
        let mut seeded = false;
        for _ in 0..400 {
            let Outcome::Decision(d) = o else {
                panic!("ended before priority: {o:?}");
            };
            if d.kind == DecisionKind::Priority {
                if seeded {
                    return d;
                }
                for s in 0..4 {
                    self.add_black(s, black_mana);
                }
                seeded = true;
            }
            o = self.apply(&d, 0);
        }
        panic!("never reached priority");
    }
    fn find_cast(&mut self, d: &Decision) -> Option<u16> {
        for i in 0..d.count {
            let c = self.code(d, i);
            if class_of(c) == class::CAST {
                let (slot, _, _) = cast::split(arg_of(c));
                if self.g.slots[slot as usize].card == 1 {
                    return Some(i);
                }
            }
        }
        None
    }
    fn options_args(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| arg_of(self.code(d, i))).collect()
    }
}

/// CR 107.3a, 115.6, 601.2c: an `{X}{B}{B}` "up to three target creatures with
/// toughness X or less" sorcery is castable on an empty battlefield with `{B}{B}`
/// (X = 0, zero targets).
#[test]
fn up_to_x_target_castable_on_empty_battlefield() {
    let mut w = World::new(Book::new(0b111));
    let d = w.first_priority_with_mana(2);
    let armed = gx_alloc::check::arm();
    let cast_opt = w.find_cast(&d);
    assert!(
        cast_opt.is_some(),
        "up-to-N X-reading spell must be castable on an empty battlefield"
    );
    let d_x = match w.apply(&d, cast_opt.unwrap()) {
        Outcome::Decision(d) => d,
        other => panic!("expected X announcement: {other:?}"),
    };
    assert_eq!(d_x.kind, DecisionKind::Choose);
    assert_eq!(d_x.count, 1, "only X = 0 is payable with BB");
    assert_eq!(arg_of(w.code(&d_x, 0)), 0);
    assert_eq!(armed.disarm(), 0);
}

/// CR 107.3a, 115.6, 601.2b: when a 2/2 creature is on the battlefield and
/// `{2}{B}{B}` is available, X = 0 and X = 1 must still be offered alongside
/// X = 2 because zero targets is legal for an "up to N" target spec.
#[test]
fn up_to_x_target_offers_x_values_with_zero_matching_targets() {
    let mut w = World::new(Book::new(0b111));
    w.put_bear(FIRST, 1);
    let d = w.first_priority_with_mana(4);
    let cast_opt = w.find_cast(&d).expect("cast must be listed");
    let d_x = match w.apply(&d, cast_opt) {
        Outcome::Decision(d) => d,
        other => panic!("expected X announcement: {other:?}"),
    };
    assert_eq!(
        w.options_args(&d_x),
        vec![0, 1, 2],
        "X = 0, 1, 2 must all be offered"
    );
}

/// Control: when the same X-reading target is required (not "up to"), an empty
/// battlefield still withholds the cast and a 2/2 creature withholds X = 0, 1.
#[test]
fn required_x_target_still_blocks_zero_matches() {
    let mut w = World::new(Book::new(0));
    let d = w.first_priority_with_mana(2);
    assert!(
        w.find_cast(&d).is_none(),
        "required X-reading target must not be castable on an empty battlefield"
    );

    let mut w2 = World::new(Book::new(0));
    w2.put_bear(FIRST, 1);
    let d2 = w2.first_priority_with_mana(4);
    let cast_opt = w2
        .find_cast(&d2)
        .unwrap_or_else(|| panic!("cast not listed; d2.count={} seat={}", d2.count, d2.seat));
    let d_x = match w2.apply(&d2, cast_opt) {
        Outcome::Decision(d) => d,
        other => panic!("expected X announcement: {other:?}"),
    };
    assert_eq!(
        w2.options_args(&d_x),
        vec![2],
        "required target with toughness 2 allows only X = 2"
    );
}

/// Three places continuing one word, each optional.
const WORD: u16 = 0b111 | 0b110 << 8;
/// "X target creatures": at most and at least X.
const EXACT_X: u16 = 0b111 | 0b111 << 8;

fn announce_x(w: &mut World, mana: u8, bears: u32) -> Decision {
    for i in 0..bears {
        w.put_bear(FIRST + i, 1);
    }
    let d = w.first_priority_with_mana(mana);
    let i = w.find_cast(&d).expect("cast must be listed");
    match w.apply(&d, i) {
        Outcome::Decision(d) => d,
        other => panic!("expected X announcement: {other:?}"),
    }
}

fn has_done(w: &mut World, d: &Decision) -> bool {
    (0..d.count).any(|i| class_of(w.code(d, i)) == class::DONE)
}

fn only_done(w: &mut World, d: &Decision) -> bool {
    d.count == 1 && class_of(w.code(d, 0)) == class::DONE
}

fn next(w: &mut World, d: &Decision, i: u16) -> Decision {
    match w.apply(d, i) {
        Outcome::Decision(d) => d,
        other => panic!("expected a decision: {other:?}"),
    }
}

/// CR 601.2c, 734: "X target creatures" offers X only up to the legal
/// targets: two creatures offer 0, 1 and 2, never 3, though 3 is payable.
#[test]
fn x_is_offered_only_up_to_the_legal_targets() {
    let mut w = World::new(Book::counted(WORD, EXACT_X));
    let d_x = announce_x(&mut w, 5, 2);
    assert_eq!(w.options_args(&d_x), vec![0, 1, 2]);
}

/// CR 601.2c, 107.3a: with X = 2 no `DONE` is offered at the first two
/// targets, and after the second only `DONE` is (the word holds X).
#[test]
fn x_two_takes_two_targets_then_only_done() {
    let mut w = World::new(Book::counted(WORD, EXACT_X));
    let d_x = announce_x(&mut w, 5, 3);
    let x2 = (0..d_x.count).find(|&i| arg_of(w.code(&d_x, i)) == 2).unwrap();
    let t0 = next(&mut w, &d_x, x2);
    assert!(!has_done(&mut w, &t0), "no DONE below X");
    let t1 = next(&mut w, &t0, 0);
    assert!(!has_done(&mut w, &t1), "no DONE below X");
    let t2 = next(&mut w, &t1, 0);
    assert!(only_done(&mut w, &t2), "at X only DONE");
}
