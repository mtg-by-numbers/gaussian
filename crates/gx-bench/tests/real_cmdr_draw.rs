//! A commander drawn in the draw step on the program real games use (`RealBook`), not the
//! scenario runner's wrapper: its owner is asked, and taking the offer puts it into the
//! command zone instead of the hand (CR 903.9b, 121.1). A real card, by Oracle id. Skips,
//! saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_state::event::{EmitStore, Event, EventKind, designation};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone;
use gx_view::derive::PullCx;

type J = NoJournal;

/// A legendary creature, every card of every deck.
const IDS: [&str; 1] = ["cfb756dd-6fe1-430a-8f04-8b10cac62a86"];

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), n4::Store, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut out = vec![0u32; 512];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = gx_core::legal::Sink::all(&mut out);
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        out.truncate(n);
        out
    }
    fn decision(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap() {
            Outcome::Decision(d) => d,
            o => panic!("{o:?}"),
        }
    }
    fn answer(&mut self, at: u16) {
        let d = self.decision();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env, d.tag, at).unwrap();
    }
    fn zone_len(&self, z: u8) -> u32 {
        self.g.zones[usize::from(z)].len.into()
    }
    /// Passes, declares nothing and answers the other seats' choices (the discard to
    /// hand size) until `seat` has a `Choose` decision.
    fn until_choose(&mut self, seat: u8) -> Decision {
        for _ in 0..100 {
            let d = self.decision();
            if d.kind == DecisionKind::Choose && d.seat == seat {
                return d;
            }
            let l = self.list(&d);
            let declares = matches!(
                d.kind,
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
            );
            let at = l.iter().position(|&c| !declares || class_of(c) == class::DONE);
            self.answer(at.expect("a pass") as u16);
        }
        panic!("no choice was asked");
    }
}

#[test]
fn a_commander_drawn_in_the_draw_step_is_offered_the_command_zone() {
    let Some(rel) = pinned_cards::release("real_cmdr_draw") else {
        return;
    };
    let cards = pinned_cards::lower_ids(&rel, &IDS);
    let mut w = W {
        g: Box::new(n4::Store::EMPTY),
        d: Box::new(n4::Derived::ZERO),
        x: Box::new(Scratch::ZERO),
        book: RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("links"),
    };
    w.g.set_rng(&Xoshiro256::from_seed(7));
    let deck = [1u16; 40];
    let format = gx_prog::format::FORMATS
        .iter()
        .position(|f| f.name == "Commander")
        .expect("the row") as u8;
    let setup = Setup {
        decks: &[&deck[..]; 4],
        life: 0,
        format,
    };
    w.with(|cx| game::start(cx, &setup).unwrap());
    // Mulligans are kept, then the active seat has priority.
    let me = loop {
        let d = w.decision();
        if d.kind == DecisionKind::Priority {
            break d.seat;
        }
        w.answer(0);
    };
    // The next seat's top card becomes its commander, so its draw step draws it.
    let next = (me + 1) % 4;
    let (hand, library, command) = (
        zone::hand(usize::from(next)),
        zone::library(usize::from(next)),
        zone::command(4),
    );
    let slot = {
        let r = w.g.regions();
        zone::drawn(zone::cards(r.order, r.zones, r.index, r.slots, (library, r.n)), 0).expect("a card")
    };
    let top = Ref {
        slot,
        incarnation: w.g.slots[usize::from(slot)].incarnation,
    };
    let mark = Event::new(EventKind::Designate, 0)
        .with_a(top.to_u32())
        .with_c(u32::from(designation::COMMANDER) | 1 << 8);
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    gx_core::act::act::<J, (), _>(&mut *w.g, &mut *w.d, &mut (), &mut pcx, &[mark], &[], &[])
        .expect("act");
    let held = w.zone_len(hand);

    let d = w.until_choose(next);
    assert_eq!(w.zone_len(hand), held, "nothing is drawn before the answer");
    let l = w.list(&d);
    assert_eq!(l.len(), 2, "take it or decline: {l:x?}");
    w.answer(0);
    assert_eq!(w.g.slots[usize::from(slot)].zone, command);
    let after = w.decision();
    assert_eq!(after.kind, DecisionKind::Priority, "asked once");
    assert_eq!(w.zone_len(hand), held, "it is not drawn");
}
