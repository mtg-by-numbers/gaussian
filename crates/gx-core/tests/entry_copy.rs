//! A permanent that may enter as a copy (docs/hld/07-replacement.md "Entering as a copy"; CR 614.1c,
//! 616.1c): asked before it is on the battlefield; none and no candidate enter it as printed.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_prog::enter::Entry;
use gx_prog::filter::Filter;
use gx_prog::spell::{Cond, cond};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, copy_val};
use gx_view::derive::{Buffer as _, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 301;
const MIMIC: u16 = 330;
const HULK: u16 = 331;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _: u8) -> Entry {
        let copy = Cond {
            kind: cond::COUNT,
            filter: Filter::ANY,
            ..Cond::NONE
        };
        Entry {
            copy: if card == MIMIC { copy } else { Cond::NONE },
            ..Entry::NONE
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: (),
    next: u16,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: (),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&[CARD; 12]; 4];
        let s = Setup {
            decks: &decks,
            life: 40,
            format: 0,
        };
        w.with(|cx| game::start(cx, &s).unwrap());
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        self.with(|cx| step::<Full, (), St, StoreRng>(cx.g, cx.d, cx.log, cx.env).unwrap())
    }

    fn apply(&mut self, d: &Decision, i: u16) {
        let armed = gx_alloc::check::arm();
        let o = self.with(|cx| {
            apply::<Full, (), St, StoreRng>(cx.g, cx.d, cx.log, cx.env, d.tag, i).unwrap()
        });
        assert_eq!(armed.disarm(), 0, "apply allocated");
        let _ = o;
    }

    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = u32::from(self.next);
        self.next += 1;
        let dest = pack_dest(to, Pos::Bottom);
        let ev = Event::zone_move(0, slot, dest, Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        self.with(|cx| cx.emit(&ev).unwrap())
    }

    fn move_to_bf(&mut self, o: ObjRef) -> Acted {
        let bf = zone::battlefield(self.g.regions().n);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, (), St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn copy_of(&mut self, o: ObjRef) -> u32 {
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        pcx.pull(&*self.g, &mut *self.d, ViewId::Chars).unwrap();
        gx_view::chars::get(&self.d.view(), o.slot as usize).unwrap().copy
    }

    fn enter_mimic(&mut self) -> (ObjRef, Acted) {
        let m = self.card(MIMIC, 0, zone::library(0));
        let acted = self.move_to_bf(m);
        (m, acted)
    }
}

fn answer(w: &mut W, want: Option<ObjRef>) {
    use gx_core::legal::{class, code};
    let d = decision(w.step());
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 0, "the entering permanent's controller chooses");
    let c = want.map_or(code(class::CHOOSE, 0), |o| {
        code(class::CHOOSE, gx_core::legal::operand::OBJECT_BASE + u32::from(o.slot))
    });
    let i = w.index_where(&d, |x| x == c).expect("the answer is offered");
    w.apply(&d, i);
}

/// CR 614.1c, 616.1c: a permanent on the battlefield is offered with "copy nothing", before the
/// Mimic is on the battlefield; the chosen one is copied by a layer-1a record of the move's batch.
#[test]
fn a_chosen_permanent_is_copied() {
    let mut w = W::new(5);
    let hulk = w.card(HULK, 1, zone::library(1));
    let _ = w.move_to_bf(hulk);
    let (m, acted) = w.enter_mimic();
    assert!(matches!(acted, Acted::Suspended { .. }), "the entry stage asks");
    let d = decision(w.step());
    assert_eq!(d.count, 2, "copy nothing, or the Hulk");
    answer(&mut w, Some(hulk));
    let bf = zone::battlefield(w.g.regions().n);
    assert_eq!(w.zone_of(m), bf, "the batch ran");
    assert_eq!(copy_val::card(w.copy_of(m)), HULK, "the Mimic is a copy of the Hulk");
}

/// CR 614.1c: none chosen, the Mimic enters as printed and no record is written.
#[test]
fn copying_nothing_enters_as_printed() {
    let mut w = W::new(6);
    let hulk = w.card(HULK, 1, zone::library(1));
    let _ = w.move_to_bf(hulk);
    let (m, _) = w.enter_mimic();
    answer(&mut w, None);
    assert_eq!(w.zone_of(m), zone::battlefield(w.g.regions().n));
    assert_eq!(copy_val::card(w.copy_of(m)), MIMIC);
}

/// CR 614.1c: with no permanent to copy nothing is asked and the Mimic enters as printed.
#[test]
fn no_candidate_asks_nothing() {
    let mut w = W::new(7);
    let (m, _) = w.enter_mimic();
    let d = decision(w.step());
    assert_ne!(d.kind, DecisionKind::Choose, "no question");
    assert_eq!(w.zone_of(m), zone::battlefield(w.g.regions().n));
    assert_eq!(copy_val::card(w.copy_of(m)), MIMIC);
}
