// card-data: none of its own (a harness the real_* tests share)
//! A four-seat game over a small [`RealBook`], with cards placed and the
//! legal decisions listed and applied: the harness `real_faces`,
//! `real_adventure` and `real_split` share.

#![allow(dead_code)]

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::filter::Supertype;
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub type J = NoJournal;

pub struct W {
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub x: Box<Scratch>,
    pub book: RealBook,
    /// The slot of each (card id, seat) placed by [`W::place`].
    pub slots: Vec<(u16, u8, u16)>,
}

impl W {
    /// Four seats; each library 40 cards cycling the first card ids. With
    /// `autopay` off, mana abilities are listed (CR 605.3a).
    pub fn new(book: RealBook, autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            slots: Vec::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start_with(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                Options { autopay },
            )
            .unwrap();
        });
        w
    }
    pub fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    pub fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    pub fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// Puts a new copy of `card` into zone `to` of seat `s`, as owned and
    /// controlled by `s`, before the first step; returns its slot.
    pub fn place(&mut self, s: u8, card: u16, to: u8) -> u16 {
        let slot = 400 + self.slots.len() as u32;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let dest = pack_dest(to, Pos::Bottom);
            let ev = Event::zone_move(b, slot, dest, Cause::Create)
                .with_b(u32::from(card) | u32::from(s) << 24);
            let r = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(r.slot)].set_controller(s);
            r.slot
        });
        self.slots.push((card, s, r));
        r
    }
    pub fn slot_of(&self, card: u16, seat: u8) -> u16 {
        self.slots
            .iter()
            .find(|x| x.0 == card && x.1 == seat)
            .expect("placed")
            .2
    }
    /// The entry that keeps a hand, passes a declaration, or else the first.
    pub fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        let want = match d.kind {
            DecisionKind::Mulligan => class::KEEP,
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => class::DONE,
            _ => return 0,
        };
        l[..n]
            .iter()
            .position(|&x| class_of(x) == want)
            .unwrap_or(0) as u16
    }
    /// Answers plainly until a priority decision whose list holds an entry
    /// `want` accepts; returns the decision and that entry's index.
    pub fn until_listed(&mut self, mut o: Outcome, want: impl Fn(u32) -> bool) -> (Decision, u16) {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                let (l, n) = self.list(&d);
                if let Some(i) = l[..n].iter().position(|&x| want(x)) {
                    return (d, i as u16);
                }
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("the entry was never listed");
    }
    /// Passes priority (answering anything else plainly) until `done` holds;
    /// returns the outcome at that point.
    pub fn pass_until(&mut self, mut o: Outcome, done: impl Fn(&W) -> bool) -> Outcome {
        for _ in 0..4000 {
            if done(self) {
                return o;
            }
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let at = if d.kind == DecisionKind::Priority {
                let (l, n) = self.list(&d);
                l[..n]
                    .iter()
                    .position(|&x| class_of(x) == class::PASS)
                    .unwrap_or(0) as u16
            } else {
                self.plain(&d)
            };
            o = self.apply(&d, at);
        }
        panic!("the condition never held");
    }
    /// Two of each basic land card id in `cards` for seat `s`, on its battlefield.
    pub fn lands_of(&mut self, s: u8, cards: std::ops::RangeInclusive<u16>) {
        for card in cards {
            for _ in 0..2 {
                self.place(s, card, zone::battlefield(n4::N));
            }
        }
    }
    /// Five basic lands of each kind (card ids 4 to 8) for seat `s` on its battlefield.
    pub fn lands(&mut self, s: u8) {
        self.lands_of(s, 4..=8);
    }
}

/// `x` is a `SPECIAL` land play of `slot` with face `face` (CR 305.1, 712.9).
pub fn is_play(x: u32, slot: u16, face: u8) -> bool {
    class_of(x) == class::SPECIAL && gx_core::control::land::split(arg_of(x)) == (slot, face)
}

/// The pinned release, `None` (saying so, labelled `name`) when it is absent.
pub fn release(name: &str) -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("{name}: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// The lowered cards of `ids` (Oracle ids) among `all` followed by the five
/// basic lands (WUBRG), so the basics are card ids `ids.len() + 1` to
/// `ids.len() + 5`. Each test reads `all` from the shared census itself.
pub fn pool_from(all: &[Lowered], ids: &[&str]) -> Vec<Lowered> {
    let mut v: Vec<Lowered> = ids
        .iter()
        .map(|id| {
            all.iter()
                .find(|l| l.oracle_id == *id)
                .unwrap_or_else(|| panic!("{id} is in the release"))
                .clone()
        })
        .collect();
    for t in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let basic = all
            .iter()
            .find(|l| {
                l.card.supertypes.contains(&Supertype::Basic)
                    && l.card.subtypes.iter().any(|s| s == t)
                    && l.card.abilities.len() == 1
            })
            .unwrap_or_else(|| panic!("a basic land of subtype {t}"));
        v.push(basic.clone());
    }
    v
}

/// `x` is a cast of `slot` as face `face` in cast-as mode `mode` (CR 601.2a).
pub fn is_cast(x: u32, slot: u16, face: u8, mode: u8) -> bool {
    class_of(x) == class::CAST && gx_core::control::cast::split(arg_of(x)) == (slot, face, mode)
}

/// `x` is a cast of `slot` as any face.
pub fn is_cast_of(x: u32, slot: u16) -> bool {
    class_of(x) == class::CAST && gx_core::control::cast::split(arg_of(x)).0 == slot
}
