//! "As this enters, choose a creature type or a colour" (M1L-4a;
//! docs/hld/07-replacement.md "Entry choices"; CR 614.1c, 614.12, 607.2,
//! 205.3m, 105.1, 400.7, 800.4a): the choice is posed before the permanent is
//! on the battlefield, the mark is written in the same batch as the move (so
//! whatever watches the entry sees it), and a chooser who left the game
//! leaves no mark while the batch still runs. Four seats; every engine call
//! runs armed and allocates nothing.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::chosen::{chosen_colour, chosen_type};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::{Proposed, propose, stage};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_prog::enter::{Entry, flags};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// Every card the deck names: a 2/2 creature.
const CARD: u16 = 301;
/// "Stand-in Type Flag": an artifact whose entry chooses a creature type.
const FLAG: u16 = 320;
/// "Stand-in Colour Flag": an artifact whose entry chooses a colour.
const TINT: u16 = 321;
/// The subtype ids the program numbers: two creature types, then a
/// non-creature one (CR 205.3m).
const GOBLIN: u16 = 1;
const MERFOLK: u16 = 2;
const TRINKET: u16 = 3;
/// One past the highest subtype id (02 "Subtypes in faces and filters").
const SUBTYPES_END: u16 = 4;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = match card {
            FLAG | TINT => (gx_compile::layout::types::ARTIFACT, 0),
            _ => (gx_compile::layout::types::CREATURE, 2),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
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
        match card {
            FLAG => Entry {
                flags: flags::CHOOSE_TYPE,
                ..Entry::NONE
            },
            TINT => Entry {
                flags: flags::CHOOSE_COLOUR,
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            GOBLIN | MERFOLK => ty::CREATURE | ty::KINDRED,
            TRINKET => ty::ARTIFACT,
            _ => 0,
        }
    }
    fn subtype_id_end(&self) -> u16 {
        SUBTYPES_END
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

/// The full log: every emitted row, in order.
struct Log(Box<[Event; 8192]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
    }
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

impl Log {
    fn since(&self, at: usize) -> &[Event] {
        &self.0[at.min(self.1)..self.1.min(self.0.len())]
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game, dealt and ready to enter its first turn: nothing is
    /// posed yet, so a proposed batch's own decision is the first one.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 8192]), 0),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    /// Puts card `card` owned by `owner` into `to` and returns the object.
    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(to, Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit(&ev).unwrap()
    }

    /// Proposes one `ZoneMove` of `o` onto the battlefield through `act`, as
    /// a spell's resolution or an effect does (D4): the entry stage suspends
    /// the batch when the face's entry poses a choice.
    fn move_to_bf(&mut self, o: ObjRef) -> Acted {
        let bf = zone::battlefield(self.g.regions().n);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, Log, St>(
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

    /// Stages one event and proposes it as a one-row batch.
    fn propose_one(&mut self, ev: Event) -> Proposed {
        self.with(|cx| {
            stage(cx, 0, ev).unwrap();
            propose(cx, 0, 1).unwrap()
        })
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// The index of the first action of `d`'s legal list that `want` accepts.
    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }
}

/// CR 614.1c, 614.12, 607.2, 205.3m: a permanent whose entry chooses a
/// creature type asks its controller-to-be as the move is proposed — before
/// the permanent is on the battlefield — with one action per creature-type
/// subtype id of the program; the answer is a mark written in the same batch
/// as the move, so anything that watches the entry sees it already set.
#[test]
fn the_type_is_chosen_before_the_permanent_enters() {
    use gx_core::legal::{class, code};
    let mut w = W::new(7);
    let lib = zone::library(0);
    let flag = w.card(FLAG, 0, lib);
    let at = w.log.1;
    let acted = w.move_to_bf(flag);
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "the entry stage waits"
    );
    // Nothing is written before the answer: the card is still in the library
    // and no mark names the object the move would make (CR 614.12).
    assert_eq!(w.zone_of(flag), lib, "not on the battlefield yet");
    assert_eq!(
        chosen_type(&mut *w.g, flag.slot as usize),
        None,
        "no mark before the answer"
    );
    assert!(
        w.log
            .since(at)
            .iter()
            .all(|e| !matches!(e.event_kind(), Some(K::ZoneMove | K::LinkSet))),
        "no row of the batch is written before the answer"
    );

    let d = decision(w.step());
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 0, "the entering permanent's controller chooses");
    assert_eq!(d.count, 2, "one action per creature-type subtype id");
    assert_eq!(d.topic, gx_core::control::Topic::Plain);
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin is offered");
    assert!(
        w.index_where(&d, |c| c == code(class::CHOOSE, u32::from(TRINKET)))
            .is_none(),
        "a non-creature subtype is not a creature type"
    );

    let _ = w.apply(&d, i);
    let bf = zone::battlefield(w.g.regions().n);
    assert_eq!(w.zone_of(flag), bf, "the batch ran");
    let slot = flag.slot as usize;
    assert_eq!(chosen_type(&mut *w.g, slot), Some(GOBLIN));
    // The mark is one row of the move's own batch, after the move, so a
    // trigger's look at the entering permanent finds the choice (CR 614.12).
    let rows = w.log.since(at);
    let mv = rows
        .iter()
        .position(|e| e.event_kind() == Some(K::ZoneMove))
        .expect("the move");
    let mark = rows
        .iter()
        .position(|e| e.event_kind() == Some(K::LinkSet))
        .expect("the mark");
    assert!(mv < mark, "the mark follows the move");
    assert_eq!(rows[mv].batch, rows[mark].batch, "one batch");
}

/// CR 614.1c, 614.12, 105.1: a colour choice offers exactly the five colours,
/// W U B R G ascending, and the mark holds the chosen one.
#[test]
fn the_colour_is_chosen_from_the_five() {
    use gx_core::legal::{class, code};
    let mut w = W::new(11);
    let lib = zone::library(0);
    let tint = w.card(TINT, 0, lib);
    assert!(matches!(w.move_to_bf(tint), Acted::Suspended { .. }));
    let d = decision(w.step());
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.count, 5, "W U B R G");
    let u = w
        .index_where(&d, |c| {
            c == code(class::CHOOSE, u32::from(gx_core::chosen::colour::BLUE))
        })
        .expect("U is offered");
    let _ = w.apply(&d, u);
    assert_eq!(chosen_colour(&mut *w.g, tint.slot as usize), Some(1));
    assert_eq!(
        chosen_type(&mut *w.g, tint.slot as usize),
        None,
        "not a type"
    );
}

/// CR 800.4a: a player who leaves the game while choosing makes no choice:
/// the entering permanent still enters (the batch is not dropped), and no
/// mark is written for it.
#[test]
fn a_chooser_who_left_makes_no_choice() {
    let mut w = W::new(13);
    let lib = zone::library(1);
    let flag = w.card(FLAG, 1, lib);
    let at = w.log.1;
    assert!(matches!(w.move_to_bf(flag), Acted::Suspended { .. }));
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1));
    // p2 leaves the game with the decision open.
    w.with(|cx| {
        cx.emit(&Event::new(K::SeatLeaves, 0).with_b(1u32 << 1))
            .unwrap()
    });
    // Answering for the departed seat is not a choice: the mark row is
    // dropped and the batch runs.
    let i = w.index_where(&d, |_| true).unwrap_or(0);
    let _ = w.apply(&d, i);
    assert_eq!(
        chosen_type(&mut *w.g, flag.slot as usize),
        None,
        "a departed chooser leaves no mark"
    );
    assert!(
        w.log
            .since(at)
            .iter()
            .any(|e| e.event_kind() == Some(K::ZoneMove)),
        "the move still happens"
    );
}

/// CR 400.7: a permanent that leaves and comes back is a new object with no
/// choice: the mark names the object, so the new one is unmarked until its
/// own entry chooses.
#[test]
fn the_mark_goes_with_the_object() {
    use gx_core::legal::{class, code};
    let mut w = W::new(17);
    let lib = zone::library(0);
    let flag = w.card(FLAG, 0, lib);
    assert!(matches!(w.move_to_bf(flag), Acted::Suspended { .. }));
    let d = decision(w.step());
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .unwrap();
    let _ = w.apply(&d, i);
    let slot = flag.slot as usize;
    assert_eq!(chosen_type(&mut *w.g, slot), Some(GOBLIN));
    // The permanent leaves the battlefield: the object is gone, so the slot's
    // new object has no choice of its own.
    let gy = zone::graveyard(0);
    let o = ObjRef {
        slot: flag.slot,
        incarnation: w.g.slots[slot].incarnation,
    };
    assert!(matches!(
        w.propose_one(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(gy, Pos::Top),
            Cause::Effect
        )),
        Proposed::Done(_)
    ));
    assert_eq!(w.zone_of(o), gy);
    assert_eq!(
        chosen_type(&mut *w.g, slot),
        None,
        "the new object has no choice (CR 400.7)"
    );
}
