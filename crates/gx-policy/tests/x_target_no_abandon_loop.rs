//! The fixed policy never casts and abandons the same card twice in one turn
//! (CR 601.2b, 601.2c, 734). A spell whose target reads the announced X
//! ("target creature with mana value X") used to be listed castable although no
//! X left a target; the policy announced an X, found no target and the cast was
//! reversed, every priority, forever. Castability now offers it only if some
//! payable X leaves a target. Invented cards: card 1 is an `{X}` instant (no
//! other cost, so X is 0 with an empty pool), creatures have the mana value
//! their card number names.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{self, class, class_of};
use gx_policy::{Fixed, Policy};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::Event;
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
/// A battlefield creature of mana value `card - BASE`.
const BASE: u16 = 100;
const DECISIONS: u32 = 200;

struct Book {
    ops: [Op; 8],
    n: usize,
    targets: [Target; 1],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble("RET", &mut ops).unwrap() + 1;
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::MANA_VALUE,
            cmp: cmp::EQ | cmp::X,
            value: 0,
            clauses: 0,
        };
        f.atoms_n = 1;
        let mut t = Target::plain(1 << 2, CREATURE, false);
        t.filter = f.with_reads();
        Self {
            ops,
            n,
            targets: [t],
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 1,
            routine: ROUTINE,
            modes: 0,
            x: true,
            divide: 0,
            gift: false,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card < BASE {
            return Face::default();
        }
        Face {
            types: CREATURE,
            mana_value: (card - BASE) as u8,
            power: 1,
            toughness: 1,
            name: 1,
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
        (card < BASE).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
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
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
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
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        if let Some(c) = legal::posed(&*self.x, &*self.g, d) {
            return c.to_vec();
        }
        self.with(|cx| {
            let Some(f) = cx.frame(d.frame) else {
                return Vec::new();
            };
            let mut out = vec![0u32; usize::from(d.count)];
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            out
        })
    }
    /// A creature of mana value `mv` on the battlefield, seat 0's.
    fn creature(&mut self, slot: u32, mv: u16) {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(BASE + mv));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(0);
    }
    fn in_hand(&mut self, slot: u16, seat: u8) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::hand(usize::from(seat))
    }
}

/// Plays `DECISIONS` decisions with the fixed policy over a battlefield with
/// one creature of mana value `mv`. Returns the casts begun and the most any
/// one card was cast and found back in hand (reversed) in one turn.
fn play(mv: u16) -> (u32, u32) {
    let mut w = World::new();
    w.creature(300, mv);
    let mut fixed = Fixed::plain();
    fixed.reset(1, 0);
    let mut o = w.step();
    let (mut casts, mut worst) = (0, 0);
    let mut seen: Vec<(u32, u16, u32)> = Vec::new();
    let mut last: Option<(u32, u16, u8)> = None;
    for n in 0..DECISIONS {
        let Outcome::Decision(d) = o else { break };
        let turn = w.g.turn_plan.turn_no;
        if d.kind == DecisionKind::Priority {
            // The reversal of the cast begun at the last priority: the card is
            // back in the hand it left.
            if let Some((t, slot, seat)) = last.take()
                && w.in_hand(slot, seat)
            {
                let at = seen.iter().position(|e| (e.0, e.1) == (t, slot));
                match at {
                    Some(i) => seen[i].2 += 1,
                    None => seen.push((t, slot, 1)),
                }
                worst = worst.max(seen.iter().map(|e| e.2).max().unwrap_or(0));
            }
        }
        let codes = w.codes(&d);
        let cx = gx_policy::Ctx {
            seed: 1,
            seat: d.answerer,
            ordinal: n,
            turn,
        };
        let i = gx_policy::answer(&mut fixed, &mut *w.g, None, &d, &codes, &cx);
        if d.kind == DecisionKind::Priority
            && let Some(&c) = codes.get(usize::from(i))
            && class_of(c) == class::CAST
            && let Action::Cast { slot, .. } = decode(c)
        {
            casts += 1;
            last = Some((turn, slot, d.answerer));
        }
        o = w.apply(&d, i);
    }
    (casts, worst)
}

/// CR 601.2b, 601.2c, 734: the only creature has a mana value above any X the
/// caster can pay (0), so the spell is never listed and nothing is cast.
#[test]
fn an_unfittable_x_target_is_never_cast_and_reversed() {
    let (casts, worst) = play(3);
    assert_eq!(casts, 0, "a cast no X can complete was offered");
    assert!(
        worst < 2,
        "one card cast and reversed {worst} times in a turn"
    );
}

/// A creature at the payable X = 0: the spell is listed and the policy casts it;
/// none is reversed.
#[test]
fn a_fittable_x_target_is_cast_and_not_reversed() {
    let (casts, worst) = play(0);
    assert!(casts > 0, "the policy cast nothing");
    assert!(
        worst < 2,
        "one card cast and reversed {worst} times in a turn"
    );
}
