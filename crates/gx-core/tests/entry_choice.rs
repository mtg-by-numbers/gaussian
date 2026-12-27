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
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step,
};
use gx_core::legal;
use gx_core::replace::OwnRepl;
use gx_prog::chosen::kind;
use gx_prog::enter::Entry;
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest};
use gx_view::ce::part::{Face, Part, Program};
use gx_view::derive::PullCx;
use gx_view::repl_index::{ReplDef, class as rclass, filter, qual, routine, stub};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card the deck names: a 2/2 creature.
const CARD: u16 = 301;
/// "Stand-in Type Flag": an artifact whose entry chooses a creature type.
const FLAG: u16 = 320;
/// "Stand-in Colour Flag": an artifact whose entry chooses a colour.
const TINT: u16 = 321;
/// "Stand-in Exile Gate": redirects any entering non-token permanent to exile.
const EXILE_GATE: u16 = 322;
/// "Stand-in Dusk Flag": an artifact whose entry chooses a colour other than black.
const DUSK: u16 = 323;
/// "Stand-in Reveal Land": its player reveals a card from their hand as it enters, or it enters tapped.
const REVEALER: u16 = 324;

const EXILE_GATE_DEFS: [ReplDef; 1] = [ReplDef {
    kind: K::ZoneMove,
    zq: 1 << ZoneClass::Enter as u16,
    qualifier: qual::NOT_CREATED,
    class: rclass::OTHER,
    flags: 0,
    routine: routine::code(routine::REDIRECT, 5),
    affected: filter::ANY,
    source: filter::ANY,
}];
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
            FLAG | TINT | DUSK | REVEALER => (gx_compile::layout::types::ARTIFACT, 0),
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
                choose: [kind::TYPE, 0],
                ..Entry::NONE
            },
            TINT => Entry {
                choose: [kind::COLOUR, 0],
                ..Entry::NONE
            },
            DUSK => Entry {
                choose: [kind::COLOUR, 0],
                // CR 105.1: black is index 2; the field holds the index plus 1.
                except: gx_core::chosen::colour::BLACK + 1,
                ..Entry::NONE
            },
            REVEALER => *REVEALS,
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
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        if card == EXILE_GATE {
            &EXILE_GATE_DEFS
        } else {
            &[]
        }
    }
}

/// "As this enters, you may reveal a card from your hand": any card.
static REVEALS: LazyLock<Entry> = LazyLock::new(|| {
    use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
    use gx_ir::flow::Cond;
    use gx_ir::value::{Cmp, Value};
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let e = gx_ir::enter::Entry {
        reveal: Some(Cond::Compare(
            Value::Count(Box::new(hand)),
            Cmp::Ge,
            Value::Fixed(1),
        )),
        ..Default::default()
    };
    let mut rows = gx_compile::enter::Rows::default();
    gx_compile::enter::row(&e, &gx_compile::filter::Subtypes::default(), &mut rows)
        .expect("compiles");
    rows.entry()
});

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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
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
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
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
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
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
        self.act_with(&[ev], &[])
    }

    /// Proposes `events` with self-replacements `own` through `act`, armed.
    fn act_with(&mut self, events: &[Event], own: &[OwnRepl]) -> Acted {
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            events,
            own,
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

/// CR 614.1c, 105.1: "choose a colour other than black" offers the four other
/// colours, each at its own number (W 0, U 1, R 3, G 4), never black (2), and
/// the mark holds the one chosen.
#[test]
fn the_excluded_colour_is_not_offered() {
    use gx_core::chosen::colour;
    use gx_core::legal::{class, code};
    let mut w = W::new(12);
    let lib = zone::library(0);
    let dusk = w.card(DUSK, 0, lib);
    assert!(matches!(w.move_to_bf(dusk), Acted::Suspended { .. }));
    let d = decision(w.step());
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.count, 4, "W U R G");
    let offered = |w: &mut W, c: u8| {
        w.index_where(&d, |x| x == code(class::CHOOSE, u32::from(c)))
            .is_some()
    };
    assert!(offered(&mut w, colour::WHITE));
    assert!(offered(&mut w, colour::BLUE));
    assert!(!offered(&mut w, colour::BLACK), "black is not offered");
    assert!(offered(&mut w, colour::RED));
    assert!(offered(&mut w, colour::GREEN));
    let r = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(colour::RED)))
        .expect("R is offered");
    let _ = w.apply(&d, r);
    assert_eq!(
        chosen_colour(&mut *w.g, dusk.slot as usize),
        Some(colour::RED)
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

/// #1427 item 19 (CR 614.17c, 614.12): a `"can't enter the battlefield"`
/// replacement drops the entering move before any `"as this enters, choose"`
/// decision is posed.
#[test]
fn cant_enter_skips_entry_choice() {
    let mut w = W::new(19);
    let bf = zone::battlefield(w.g.regions().n);
    let lib = zone::library(0);
    let _blocker = w.card(stub::CANT_ENTER, 1, bf);
    let flag = w.card(FLAG, 0, lib);
    let acted = w.move_to_bf(flag);
    assert!(
        matches!(acted, Acted::Done { emitted: 0, .. }),
        "CANT_ENTER must drop the move without posing Choose(TYPE), got {acted:?}"
    );
    assert_eq!(w.zone_of(flag), lib, "permanent did not enter");
    assert_eq!(chosen_type(&mut *w.g, flag.slot as usize), None);
}

/// #1427 item 19 (CR 614.12, 616.1): a replacement redirecting an entering
/// move to exile that is applied first leaves no `Choose(TYPE)` decision; an optional redirect that is declined still poses `Choose(TYPE)`.
#[test]
fn redirect_to_exile_skips_entry_choice() {
    use gx_core::legal::{class, code};
    let mut w = W::new(23);
    let bf = zone::battlefield(w.g.regions().n);
    let exile = zone::exile(w.g.regions().n);
    let lib = zone::library(0);
    let _gate = w.card(EXILE_GATE, 1, bf);
    let flag = w.card(FLAG, 0, lib);
    // CR 616.1e: the redirect and the type choice are ordered; the redirect first asks no type.
    assert!(matches!(w.move_to_bf(flag), Acted::Suspended { .. }));
    let order = decision(w.step());
    assert_eq!((order.topic, order.count), (Topic::Replacement, 2));
    let own = u32::from(gx_core::replace::OWN_ENTRY);
    let gate = w.index_where(&order, |c| gx_core::legal::arg_of(c) != own);
    let after = w.apply(&order, gate.expect("the redirect"));
    assert!(
        !matches!(
            after,
            Outcome::Decision(Decision {
                kind: DecisionKind::Choose,
                ..
            })
        ),
        "mandatory redirect to exile must not pose Choose(TYPE), got {after:?}"
    );
    assert_eq!(w.zone_of(flag), exile, "card went to exile");
    assert_eq!(chosen_type(&mut *w.g, flag.slot as usize), None);

    // Optional redirect (`MAY_EXILE_ENTERING`): CR 616.1 choice runs first,
    // then `carry_on` skips `ENTRY` when redirected or suspends `ENTRY` when
    // declined.
    let mut w2 = W::new(24);
    let _may = w2.card(stub::MAY_EXILE_ENTERING, 1, bf);
    let f_exile = w2.card(FLAG, 0, lib);
    assert!(matches!(w2.move_to_bf(f_exile), Acted::Suspended { .. }));
    let d_repl = decision(w2.step());
    assert_eq!(d_repl.kind, DecisionKind::Choose);
    let apply_idx = w2
        .index_where(&d_repl, |c| {
            gx_core::legal::arg_of(c) & u32::from(gx_core::replace::DECLINE) == 0
        })
        .expect("apply MAY_EXILE_ENTERING");
    let after_apply = w2.apply(&d_repl, apply_idx);
    assert!(
        !matches!(
            after_apply,
            Outcome::Decision(Decision {
                kind: DecisionKind::Choose,
                ..
            })
        ),
        "accepting redirect to exile must not pose Choose(TYPE), got {after_apply:?}"
    );
    assert_eq!(w2.zone_of(f_exile), exile);
    assert_eq!(chosen_type(&mut *w2.g, f_exile.slot as usize), None);

    let mut w3 = W::new(25);
    let _may2 = w3.card(stub::MAY_EXILE_ENTERING, 1, bf);
    let f_enter = w3.card(FLAG, 0, lib);
    assert!(matches!(w3.move_to_bf(f_enter), Acted::Suspended { .. }));
    let d_repl2 = decision(w3.step());
    let decline_idx = w3
        .index_where(&d_repl2, |c| {
            gx_core::legal::arg_of(c) & u32::from(gx_core::replace::DECLINE) != 0
        })
        .expect("decline MAY_EXILE_ENTERING");
    let d_entry = decision(w3.apply(&d_repl2, decline_idx));
    assert_eq!(
        (d_entry.kind, d_entry.seat, d_entry.count),
        (DecisionKind::Choose, 0, 2),
        "declining optional redirect poses Choose(TYPE)"
    );
    let gob = w3
        .index_where(&d_entry, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .unwrap();
    let _ = w3.apply(&d_entry, gob);
    assert_eq!(w3.zone_of(f_enter), bf);
    assert_eq!(chosen_type(&mut *w3.g, f_enter.slot as usize), Some(GOBLIN));
}

/// #1427 item 19 (CR 614.15, 616.1a, 614.12): a self-replacement (`p.own`)
/// that drops the entering move must not leave `Replace(ENTRY)` suspended.
#[test]
fn own_first_drop_skips_entry_choice() {
    let mut w = W::new(29);
    let bf = zone::battlefield(w.g.regions().n);
    let lib = zone::library(0);
    let flag = w.card(FLAG, 0, lib);
    let ev = Event::zone_move(0, flag.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let own = [OwnRepl {
        kind: K::ZoneMove,
        routine: routine::code(routine::DROP, 0),
    }];
    let acted = w.act_with(&[ev], &own);
    assert!(
        matches!(acted, Acted::Done { emitted: 0, .. }),
        "own_first drop must not pose Choose(TYPE), got {acted:?}"
    );
    assert_eq!(w.zone_of(flag), lib, "permanent did not enter");
    assert_eq!(chosen_type(&mut *w.g, flag.slot as usize), None);
}

/// #1427 item 17 (CR 800.4a, 800.4b): when the chooser concedes through
/// `control::leave` while `Choose(TYPE)` sits atop `Replace(ENTRY)`, the
/// `Replace(ENTRY)` frame is pruned and torn down cleanly without
/// `EmitError::StaleObject`.
#[test]
fn chooser_conceding_via_control_leave_prunes_entry_choice_without_stale_object() {
    let mut w = W::new(31);
    let lib = zone::library(1);
    let flag = w.card(FLAG, 1, lib);
    assert!(matches!(w.move_to_bf(flag), Acted::Suspended { .. }));
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1));

    let left = w.with(|cx| game::leave(cx, 1 << 1).unwrap());
    assert!(left, "seat 1 departed");
    assert_eq!(
        w.zone_of(flag),
        zone::NONE,
        "seat 1's permanent ceased on departure"
    );

    // Stepping after departure must not fail with StaleObject or re-pose the
    // ceased object's entry choice.
    let next = w.step();
    assert!(
        !matches!(
            next,
            Outcome::Decision(Decision {
                kind: DecisionKind::Choose,
                ..
            })
        ),
        "no lingering Choose after chooser departed, got {next:?}"
    );
    assert_eq!(chosen_type(&mut *w.g, flag.slot as usize), None);
}

/// #1427 item 17 (CR 800.4a, 800.4b, 101.4): in a simultaneous entering batch
/// with Seat 0's and Seat 1's `CHOOSE_TYPE` permanents, Seat 1 departing via
/// `control::leave` while Seat 0 is answering prunes Seat 1's entry so Seat 0
/// is never asked for Seat 1's ceased object and no `StaleObject` occurs.
#[test]
fn bystander_conceding_during_simultaneous_entry_choices_prunes_their_entry() {
    use gx_core::legal::{class, code};
    let mut w = W::new(37);
    w.g.turn_plan.active = 0;
    let bf = zone::battlefield(w.g.regions().n);
    let flag0 = w.card(FLAG, 0, zone::library(0));
    let flag1 = w.card(FLAG, 1, zone::library(1));
    let ev0 = Event::zone_move(0, flag0.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let ev1 = Event::zone_move(0, flag1.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    assert!(matches!(
        w.act_with(&[ev0, ev1], &[]),
        Acted::Suspended { .. }
    ));

    let d0 = decision(w.step());
    assert_eq!(
        (d0.kind, d0.seat),
        (DecisionKind::Choose, 0),
        "active seat 0 chooses first"
    );

    // Bystander seat 1 leaves while seat 0's Choose(TYPE) is open.
    let left = w.with(|cx| game::leave(cx, 1 << 1).unwrap());
    assert!(left, "seat 1 departed");
    assert_eq!(w.zone_of(flag1), zone::NONE, "seat 1's permanent ceased");

    // Rebuilt Replace(ENTRY) asks seat 0 for flag0 only.
    let d1 = decision(w.step());
    assert_eq!((d1.kind, d1.seat), (DecisionKind::Choose, 0));
    let gob = w
        .index_where(&d1, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin is offered");
    let after = w.apply(&d1, gob);
    assert!(
        !matches!(
            after,
            Outcome::Decision(Decision {
                kind: DecisionKind::Choose,
                ..
            })
        ),
        "seat 0 must never be asked for seat 1's ceased permanent, got {after:?}"
    );
    assert_eq!(w.zone_of(flag0), bf, "seat 0's permanent entered");
    assert_eq!(
        chosen_type(&mut *w.g, flag0.slot as usize),
        Some(GOBLIN),
        "seat 0's permanent kept its chosen type"
    );
    assert_eq!(w.zone_of(flag1), zone::NONE);
    assert_eq!(chosen_type(&mut *w.g, flag1.slot as usize), None);
}

/// CR 800.4a, 701.20a, 607.2a: a batch that waits on seat 0's choice also shows, looks at, conceals
/// or links a card of seat 1. Seat 1 leaves and the card with them: that row goes, and seat 0's
/// permanent enters.
#[test]
fn a_row_that_names_a_leavers_card_goes_with_the_card() {
    use gx_core::legal::{class, code};
    for kind in [K::Reveal, K::LookAt, K::Conceal, K::LinkSet] {
        let mut w = W::new(41);
        w.g.turn_plan.active = 0;
        let bf = zone::battlefield(w.g.regions().n);
        let flag = w.card(FLAG, 0, zone::library(0));
        let theirs = w.card(CARD, 1, zone::hand(1));
        let enters = Event::zone_move(0, flag.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let names = Event::new(kind, 0).with_a(theirs.to_u32()).with_b(1);
        assert!(matches!(
            w.act_with(&[enters, names], &[]),
            Acted::Suspended { .. }
        ));
        assert_eq!(decision(w.step()).seat, 0, "{kind:?}");
        assert!(w.with(|cx| game::leave(cx, 1 << 1).unwrap()));
        let d = decision(w.step());
        assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0), "{kind:?}");
        let gob = w
            .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
            .expect("Goblin is offered");
        w.apply(&d, gob);
        assert_eq!(w.zone_of(flag), bf, "{kind:?}: the permanent entered");
    }
}

/// CR 800.4a, 701.20a, 614.12a: an effect puts seat 1's reveal land onto the battlefield under seat 0, in one
/// batch with a permanent of seat 2 that asks for a creature type. The land, its question and its
/// reveal go together, whoever of the two leaves and whether or not seat 0 has answered; seat 2's
/// permanent enters with its type.
#[test]
fn a_reveal_goes_with_its_land_and_its_question() {
    use gx_core::legal::{class, code};
    LazyLock::force(&REVEALS);
    // Who leaves, whether after seat 0 has chosen to reveal, and whether the card is shown.
    let cases = [
        (0b0000, false, true),
        (0b0001, false, false),
        (0b0010, false, false),
        (0b0011, false, false),
        (0b0010, true, false),
        (0b0001, true, false),
        (0b0011, true, false),
        (0b1000, true, true),
        (0b1000, false, true),
    ];
    for (leavers, answered, shown) in cases {
        let what = format!("{leavers:04b} {answered}");
        let mut w = W::new(43);
        w.g.turn_plan.active = 0;
        let bf = zone::battlefield(w.g.regions().n);
        let land = w.card(REVEALER, 1, zone::graveyard(1));
        let flag = w.card(FLAG, 2, zone::library(2));
        let card = w.card(CARD, 0, zone::hand(0));
        let mv = |o: ObjRef, s: u8| {
            Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect).with_seat(s)
        };
        let acted = w.act_with(&[mv(land, 0), mv(flag, 2)], &[]);
        assert!(matches!(acted, Acted::Suspended { .. }));
        let mut d = decision(w.step());
        assert_eq!(d.seat, 0, "{what}");
        let at = w.log.1;
        let reveal = |w: &mut W, d: &Decision| {
            let i = w
                .index_where(d, |c| c != code(class::CHOOSE, u32::from(gx_core::chosen::REVEAL_DECLINE)))
                .expect("reveal");
            decision(w.apply(d, i))
        };
        if answered {
            d = reveal(&mut w, &d);
            assert_eq!(d.seat, 2, "{what}");
        }
        if leavers != 0 {
            assert!(w.with(|cx| game::leave(cx, leavers).unwrap()));
            d = decision(w.step());
        }
        if d.seat == 0 && d.kind == DecisionKind::Choose {
            d = reveal(&mut w, &d);
        }
        assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 2), "{what}");
        let gob = w
            .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
            .expect("Goblin is offered");
        w.apply(&d, gob);
        assert_eq!(w.zone_of(flag), bf, "{what}");
        let ty = chosen_type(&mut *w.g, usize::from(flag.slot));
        assert_eq!(ty, Some(GOBLIN), "{what}");
        let show = |e: &Event| e.event_kind() == Some(K::Reveal) && e.a == card.to_u32();
        assert_eq!(w.log.since(at).iter().any(show), shown, "{what}");
    }
}

/// CR 800.4a, 400.7: a batch that waits on seat 1's choice also exiles a card of seat 0, and a row
/// after that move names the card as it will be in exile: the mark of madness, of "when you do",
/// foretell or plot, a reveal, a look or a conceal. Seat 3 leaves and has nothing to do with it, so
/// the row stays. Seat 0 leaves, and it goes with the card.
#[test]
fn a_row_that_names_a_card_as_it_will_be_in_exile_goes_only_with_the_card() {
    use gx_core::legal::{class, code};
    use gx_core::marks::link;
    let marks = [
        link::MADNESS,
        link::REPL_REFLEX,
        link::FORETOLD,
        link::PLOTTED,
    ];
    let mark = |l: u16| Event::new(K::LinkSet, 0).with_b(u32::from(l) | 1 << 16);
    let mut names: Vec<Event> = marks.into_iter().map(mark).collect();
    names.extend([K::Reveal, K::LookAt, K::Conceal].map(|k| Event::new(k, 0).with_b(1)));
    for row in names {
        for (leaver, stays) in [(3u8, true), (0, false)] {
            let what = format!("{:?} {:x}, seat {leaver}", row.event_kind(), row.b);
            let mut w = W::new(47);
            w.g.turn_plan.active = 0;
            let n = w.g.regions().n;
            let (bf, exile) = (zone::battlefield(n), zone::exile(n));
            let flag = w.card(FLAG, 1, zone::library(1));
            let card = w.card(CARD, 0, zone::hand(0));
            let mv = |o: ObjRef, to: u8| {
                Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect)
            };
            let after = ObjRef {
                slot: card.slot,
                incarnation: zone::next_incarnation(card.incarnation),
            };
            let named = row.with_a(after.to_u32());
            let acted = w.act_with(&[mv(card, exile), named, mv(flag, bf)], &[]);
            assert!(matches!(acted, Acted::Suspended { .. }), "{what}");
            assert_eq!(decision(w.step()).seat, 1, "{what}");
            let at = w.log.1;
            assert!(w.with(|cx| game::leave(cx, 1 << leaver).unwrap()));
            let d = decision(w.step());
            assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1), "{what}");
            let gob = w
                .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
                .expect("Goblin is offered");
            w.apply(&d, gob);
            assert_eq!(w.zone_of(flag), bf, "{what}");
            let same = |e: &Event| {
                e.event_kind() == row.event_kind() && e.a == after.to_u32() && e.b == row.b
            };
            assert_eq!(w.log.since(at).iter().any(same), stays, "{what}");
        }
    }
}
