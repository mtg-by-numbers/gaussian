//! A copy's new targets (CR 707.10c) over one word "target" of two or three places lowered
//! in the filter form (#6522): no continuation bits, and each later place "not the earlier
//! target" for every earlier place. One object is named once for the word (CR 115.3), and no
//! change leaves a later place with no answer (CR 601.2c). Invented spells only: "N target
//! creatures" (and "target creature and another target creature", two words) and an instant
//! that copies a spell on the stack. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, cast, step};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, mana, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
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

/// Place `k` of the word: a creature, and "not target `j`" for each earlier place `j`, marked
/// as the word's own (`atom::WORD_PLACE`) when `word` (else "another target").
fn place(k: usize, word: bool) -> Target {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: u128::from(CREATURE) << sig::TYPES,
        want: u128::from(CREATURE) << sig::TYPES,
        patch: patch::NONE,
    };
    f.n = 1;
    for j in 0..k {
        f.atoms[j] = Atom {
            kind: atom::TARGET_REF,
            cmp: cmp::NE,
            value: j as i16 | if word { atom::WORD_PLACE } else { 0 },
            clauses: 1,
        };
    }
    f.atoms_n = k as u8;
    Target {
        zones: 1 << zone_code::BATTLEFIELD,
        types: CREATURE,
        players: false,
        filter: f.with_needs(),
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
}

impl Book {
    fn new(places: usize, word: bool) -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("RET", &mut ops).unwrap() + 1;
        let mut copy_ops = [Op::ZERO; 4];
        let copy_n = assemble("COPY_STACK_OBJECT r1, r0, ctx.controller\nRET", &mut copy_ops)
            .unwrap()
            + 1;
        let targets: Vec<Target> = (0..places).map(|k| place(k, word)).collect();
        Self {
            ops,
            n,
            copy_ops,
            copy_n,
            targets: Box::leak(targets.into_boxed_slice()),
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 2, 0, 0, 0, 0, 0],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            routine: ROUTINE,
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
    fn new(places: usize) -> Self {
        Self::with_book(Book::new(places, true))
    }
    /// "Target creature and another target creature": two words, the second filtered.
    fn another() -> Self {
        Self::with_book(Book::new(2, false))
    }
    fn with_book(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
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
    /// The objects a target decision offers, and whether it offers `DONE`.
    fn offered(&mut self, d: &Decision) -> (Vec<u16>, bool) {
        let (mut objs, mut done) = (Vec::new(), false);
        for i in 0..d.count {
            let c = self.code(d, i);
            if class_of(c) == class::DONE {
                done = true;
            } else if class_of(c) == class::CHOOSE {
                objs.push((arg_of(c) - OBJECT_BASE) as u16);
            }
        }
        (objs, done)
    }
    fn index(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        (0..d.count).find(|&i| want(self.code(d, i)))
    }
    fn pick(&mut self, d: &Decision, slot: u16) -> Decision {
        let want = OBJECT_BASE + u32::from(slot);
        let i = self
            .index(d, |c| class_of(c) == class::CHOOSE && arg_of(c) == want)
            .unwrap_or_else(|| panic!("slot {slot} not offered"));
        self.next(d, i)
    }
    fn keep(&mut self, d: &Decision) -> Decision {
        let i = self.index(d, |c| class_of(c) == class::DONE).expect("DONE keeps it");
        self.next(d, i)
    }
    fn add_mana(&mut self, n: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for seat in 0..4 {
                let key = mana::key(0, 2, mana::GENERIC);
                let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(mana::word(key, n));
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
    /// The first priority with mana in every pool, and the index of `card`'s cast.
    fn priority(&mut self, card: u16) -> (Decision, u16) {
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
                self.add_mana(40);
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
    /// The slots the targets of the stack object on top name.
    fn top_targets(&mut self, n: usize) -> Vec<u16> {
        self.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
            let o = ObjRef {
                slot: s,
                incarnation: r.slots[usize::from(s)].incarnation,
            };
            let ts = cast::targets_of(cx.g, o, n);
            ts[..n].iter().map(|&v| ObjRef::from_u32(v).slot).collect()
        })
    }
}

/// Casts the spell at `picks`, puts `gone` into the graveyard, and casts the copier at it:
/// the copy's first new-targets decision, or priority when it asks none.
fn copy_after(w: &mut World, picks: &[u16], gone: &[u16]) -> Decision {
    let (d, i) = w.priority(SPELL);
    let mut t = w.next(&d, i);
    for &s in picks {
        t = w.pick(&t, s);
    }
    assert_eq!(t.kind, DecisionKind::Priority);
    for &s in gone {
        w.destroy(s);
    }
    let i = w.cast_of(&t, COPIER).expect("copier castable");
    let aim = w.next(&t, i);
    let mut d = w.next(&aim, 0);
    for _ in 0..4 {
        d = w.next(&d, 0);
    }
    d
}

/// CR 115.3, 707.10c (#6522, the issue's repro): two places at the first and second of
/// three creatures, the first gone. The first place takes the second's creature, so the
/// second place may not keep it, and moves to the third.
#[test]
fn a_copys_place_may_not_keep_the_creature_an_earlier_place_took() {
    let mut w = World::new(2);
    let b = w.bears(3);
    let d = copy_after(&mut w, &b[..2], &b[..1]);
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(w.offered(&d), (vec![b[1], b[2]], true));
    let d = w.pick(&d, b[1]);
    assert_eq!(d.kind, DecisionKind::Choose, "the second place is asked");
    assert_eq!(w.offered(&d), (vec![b[2]], false));
    let d = w.pick(&d, b[2]);
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.top_targets(2), [b[1], b[2]]);
}

/// CR 115.3, 707.10c: three places, the first gone and one creature spare. The first takes
/// the second's creature, the displaced second takes the third's, and the displaced third
/// moves to the spare one.
#[test]
fn a_copys_displaced_places_move_down_the_word() {
    let mut w = World::new(3);
    let b = w.bears(4);
    let d = copy_after(&mut w, &b[..3], &b[..1]);
    let d = w.pick(&d, b[1]);
    assert_eq!(w.offered(&d), (vec![b[2], b[3]], false));
    let d = w.pick(&d, b[2]);
    assert_eq!(w.offered(&d), (vec![b[3]], false));
    let d = w.pick(&d, b[3]);
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.top_targets(3), [b[1], b[2], b[3]]);
}

/// CR 601.2c, 707.10c: three places with the first gone and no creature spare. A change at
/// the first would leave a displaced place with no answer, so it is kept unasked; the second
/// and third may still trade creatures.
#[test]
fn a_copys_gone_place_is_kept_when_no_creature_is_spare() {
    let mut w = World::new(3);
    let b = w.bears(3);
    let d = copy_after(&mut w, &b[..3], &b[..1]);
    assert_eq!(d.kind, DecisionKind::Choose, "the second place is asked");
    assert_eq!(w.offered(&d), (vec![b[1], b[2]], false));
    let d = w.pick(&d, b[2]);
    assert_eq!(w.offered(&d), (vec![b[1]], false));
    let d = w.pick(&d, b[1]);
    assert_eq!(d.kind, DecisionKind::Priority);
    let gone = w.top_targets(3)[0];
    assert_eq!(gone, b[0]);
    assert_eq!(w.top_targets(3)[1..], [b[2], b[1]]);
}

/// CR 707.10c, 115.7: three places with the second and third gone and one creature spare.
/// The first may take the spare one, since each later place may keep its gone creature;
/// the second then keeps its own, and the third keeps its own too.
#[test]
fn a_copys_first_place_may_take_a_spare_while_later_places_keep_gone_targets() {
    let mut w = World::new(3);
    let b = w.bears(4);
    let d = copy_after(&mut w, &b[..3], &b[1..3]);
    assert_eq!(w.offered(&d), (vec![b[0], b[3]], false));
    let d = w.pick(&d, b[3]);
    assert_eq!(w.offered(&d), (vec![b[0]], true));
    let d = w.keep(&d);
    assert_eq!(w.offered(&d), (vec![b[0]], true));
    let d = w.keep(&d);
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.top_targets(3), [b[3], b[1], b[2]]);
}

/// CR 707.10c, 115.3 (#6522): "target creature and another target creature" is two words. The
/// copy's first target takes the second's creature, and the second may still be left
/// unchanged though "another" now makes it illegal, so it is offered keeping it.
#[test]
fn a_copys_another_target_may_keep_the_creature_the_first_target_took() {
    let mut w = World::another();
    let b = w.bears(3);
    let d = copy_after(&mut w, &b[..2], &[]);
    assert_eq!(w.offered(&d), (vec![b[0], b[1], b[2]], false));
    let d = w.pick(&d, b[1]);
    assert_eq!(w.offered(&d), (vec![b[0], b[2]], true));
    let d = w.keep(&d);
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.top_targets(2), [b[1], b[1]]);
}
