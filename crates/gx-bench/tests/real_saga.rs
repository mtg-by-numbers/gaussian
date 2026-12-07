// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! Real Saga cards (CR 715): a lowered Saga's chapter rows and lore entry reach
//! the engine through [`RealBook`]'s [`Program`] methods (D-M2), and a Saga in
//! a real-card game runs its chapters: it enters with one lore counter and
//! chapter I resolves, the next precombat main phase adds a lore counter and
//! chapter II resolves, and after chapter III resolves it is sacrificed into
//! its owner's graveyard (CR 715.3, 715.4, 714.4). The game test needs the
//! engine's lore turn-based action, chapter firing and Saga state-based action.
//!
//! The Saga is the three-chapter one of Oracle id
//! `1ae54fe7-b1d3-4c13-a8ef-f502cf3eb1a0`: chapter II creates a token, so a
//! resolved chapter II is a new permanent on the battlefield.

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

const THREE: &str = "1ae54fe7-b1d3-4c13-a8ef-f502cf3eb1a0";
/// The lore counter's id (`gx_compile::routine::counter::LORE`).
const LORE: u32 = gx_compile::routine::counter::LORE as u32;

/// The lowered Saga and a lowered basic land, `None` (saying so) when the
/// release is absent.
fn saga() -> Option<Lowered> {
    cards().map(|c| c.0)
}

fn cards() -> Option<(Lowered, Lowered)> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_saga: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = gx_front::census::Schema::new(&rel.schema).expect("schema types");
    let (mut saga, mut plains) = (None, None);
    rel.faces(|f, _| {
        if f.oracle_id == THREE {
            saga = Some(lower::judge(&schema, f).expect("the Saga lowers"));
        } else if f.name == "Plains" && f.pool && plains.is_none() {
            plains = lower::judge(&schema, f).ok();
        }
    })
    .expect("faces read");
    Some((
        saga.expect("the Saga is in the release"),
        plains.expect("a basic land is in the release"),
    ))
}

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A two-seat game of the book's cards, passing every decision as the
/// harness in `real_flow` does.
struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(23));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 2] = [&deck, &deck];
        w.with(|cx| {
            gx_core::control::game::start(
                cx,
                &gx_core::control::game::Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = gx_core::legal::Sink::all(&mut out);
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// The entry this harness answers `d` with: keep a hand, else the first.
    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        match d.kind {
            DecisionKind::Mulligan => l[..n]
                .iter()
                .position(|&x| class_of(x) == class::KEEP)
                .unwrap_or(0) as u16,
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => l[..n]
                .iter()
                .position(|&x| class_of(x) == class::DONE)
                .unwrap_or(0)
                as u16,
            _ => 0,
        }
    }
    /// Steps to the first priority decision.
    #[allow(dead_code)]
    fn first_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..400 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no priority");
    }
    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if stop(self, &d) {
                return Outcome::Decision(d);
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no stop");
    }
    fn active(&mut self) -> u8 {
        self.g.regions().header.seat_fields[offset_of!(SeatHeader, active)]
    }
    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    /// Lore counters on slot `slot` (inline cells: kind in the low byte).
    fn lore(&self, slot: u16) -> u32 {
        let s = &self.g.slots[usize::from(slot)];
        [s.counters_0, s.counters_1, s.counters_2]
            .into_iter()
            .find(|c| *c != 0 && c & 0xff == LORE)
            .map_or(0, |c| c >> 8)
    }
    fn zone_of(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].zone
    }
    /// Puts one copy of card 1 (the Saga) into each seat's hand and two of card
    /// 2 (a basic land) onto its battlefield before the first step, as
    /// `real_casting` does, so the game's cast index sees them.
    fn hands(&mut self) {
        // Slots 400 and 401 hold the Sagas; the lands follow.
        let mut land = 402u32;
        for s in 0..2u8 {
            let slot = 400 + u32::from(s);
            self.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::hand(usize::from(s)), Pos::Bottom);
                let ev =
                    Event::zone_move(b, slot, to, Cause::Create).with_b(1 | u32::from(s) << 24);
                let r = cx.emit_with(&ev, &[]).unwrap();
                cx.g.slots[usize::from(r.slot)].set_controller(s);
                for _ in 0..2 {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
                    let ev =
                        Event::zone_move(b, land, to, Cause::Create).with_b(2 | u32::from(s) << 24);
                    land += 1;
                    let r = cx.emit_with(&ev, &[]).unwrap();
                    cx.g.slots[usize::from(r.slot)].set_controller(s);
                }
            });
        }
    }
    /// Answers entry 0 (casting the Saga when offered, with its cost in the
    /// pool, CR 601.2, 106.4) until a Saga is on the battlefield; returns its
    /// slot, its controller and the decision it stopped at. Its entry runs
    /// through the engine's own pipeline (CR 614.1c, 608.3b).
    fn cast(&mut self, mut o: Outcome) -> (u16, u8, Outcome) {
        let mut cast = false;
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            // Whichever Saga copy was cast: card 1 on the battlefield.
            let bf = zone::battlefield(n4::N);
            if let Some(slot) = (0..self.g.slots.len() as u16)
                .find(|&x| self.g.slots[usize::from(x)].card == 1 && self.zone_of(x) == bf)
            {
                let owner = self.g.slots[usize::from(slot)].controller();
                return (slot, owner, Outcome::Decision(d));
            }
            let (l, n) = self.list(&d);
            let pick = if d.kind == DecisionKind::Priority && !cast {
                l[..n].iter().position(|&x| class_of(x) == class::CAST)
            } else {
                None
            };
            cast |= pick.is_some();
            let at = pick.map_or_else(|| self.plain(&d), |p| p as u16);
            o = self.apply(&d, at);
        }
        panic!("the Saga was not cast onto the battlefield");
    }
}

/// The real program serves the Saga's chapters (CR 715.2b, 715.2d).
#[test]
fn the_real_program_serves_the_saga_chapters() {
    let Some(l) = saga() else { return };
    let book = RealBook::of(&[&l]).expect("the Saga enters the real program");
    assert!(book.has_sagas());
    assert_ne!(book.saga_subtype(), 0, "Saga has a subtype id");
    assert_eq!(book.final_chapter(1, 0), 3);
    let chapters: Vec<u8> = (0..3).map(|i| book.trigger_chapter(1, 0, i)).collect();
    assert_eq!(chapters, [1, 2, 3]);
    assert_eq!(book.trigger_chapter(1, 0, 3), 0, "no fourth trigger");
    assert_eq!(book.final_chapter(2, 0), 0, "no such card");
    let entry = book.entry(1, 0);
    assert!(
        entry
            .counters
            .contains(&(gx_compile::routine::counter::LORE, 1)),
        "enters with one lore counter: {entry:?}"
    );
}

/// CR 702.155a, 715.3b: a hand-built Saga with read ahead is served through
/// the program: `read_ahead` holds, there are entries though it has no counters
/// of its own, and its entry carries no lore counter (it chooses one as it
/// enters, CR 702.155b).
#[test]
fn the_real_program_serves_read_ahead() {
    use gx_front::ir::ability::{Ability, TriggerEvent};
    use gx_front::ir::card::Card;
    use gx_front::ir::effect::{Body, Effect};
    use gx_front::ir::filter::{CardType, PlayerRef, PlayerSet};
    use gx_front::ir::keyword::Keyword;
    use gx_front::ir::value::Value;
    let chapter = |n| Ability::Triggered {
        event: TriggerEvent::Chapter(n),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        },
    };
    let mk = |ahead: bool| {
        let mut abilities = vec![chapter(1), chapter(2)];
        if ahead {
            abilities.insert(0, Ability::Keyword(Keyword::ReadAhead));
        }
        lower::Lowered {
            card: Card {
                types: vec![CardType::Enchantment],
                subtypes: vec!["Saga".into()],
                abilities,
                ..Card::default()
            },
            ..lower::Lowered::default()
        }
    };
    let (ahead, plain) = (mk(true), mk(false));
    let book = RealBook::of(&[&ahead, &plain]).expect("both enter the real program");
    assert!(book.read_ahead(1, 0) && !book.read_ahead(2, 0));
    assert!(!book.read_ahead(3, 0), "no such card");
    assert!(book.has_entries());
    assert_eq!((book.final_chapter(1, 0), book.final_chapter(2, 0)), (2, 2));
    assert!(
        book.entry(1, 0).counters.iter().all(|c| c.0 == 0),
        "no lore"
    );
    assert!(
        book.entry(2, 0)
            .counters
            .contains(&(gx_compile::routine::counter::LORE, 1))
    );
    let only = RealBook::of(&[&ahead]).expect("enters");
    assert!(only.has_entries(), "read ahead alone makes entries");
    // Neither read ahead nor an entry of its own: no entries at all.
    let bare = lower::Lowered {
        card: Card {
            types: vec![CardType::Enchantment],
            ..Card::default()
        },
        ..lower::Lowered::default()
    };
    let none = RealBook::of(&[&bare]).expect("enters");
    assert!(!none.has_entries(), "no read ahead and no entry");
}

/// A Saga on its controller's battlefield enters with a lore counter and chapter
/// I resolves; its next precombat main phase puts a lore counter and chapter II
/// resolves; after chapter III resolves it is in its owner's graveyard.
/// (Engine half: lore turn-based action, chapter firing, Saga SBA.)
#[test]
fn a_real_saga_runs_its_chapters_and_is_sacrificed() {
    let Some((l, plains)) = cards() else { return };
    let mut w = W::new(RealBook::of(&[&l, &plains]).expect("the cards enter the real program"));
    w.hands();
    let battlefield = || usize::from(zone::battlefield(n4::N));
    let before = w.g.zones[battlefield()].len;
    let o = w.step();
    let (saga, me, o) = w.cast(o);
    assert_eq!(w.lore(saga), 1, "it enters with one lore counter");
    // Chapter I goes on the stack and resolves.
    let o = w.until(o, |w, _| w.stack_len() > 0);
    let o = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    });
    assert_eq!(w.lore(saga), 1, "chapter I resolved with the one counter");
    // The next precombat main phase: a second lore counter, chapter II.
    let o = w.until(o, |w, _| w.lore(saga) == 2);
    let o = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    });
    assert_eq!(w.active(), me, "its controller's turn");
    assert_eq!(
        w.g.zones[battlefield()].len,
        before + 2,
        "the Saga and chapter II's token"
    );
    // The turn after: chapter III, then the Saga is sacrificed.
    let o = w.until(o, |w, _| w.lore(saga) == 3);
    w.until(o, |w, _| {
        usize::from(w.zone_of(saga)) == usize::from(zone::graveyard(usize::from(me)))
    });
}
