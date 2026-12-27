//! A choice between two words with no rules meaning (CR 614.12b, 607.2f) and
//! the abilities anchored to one of them (CR 607.2m, 614.12b): the choice is
//! posed as the permanent enters, its index is written as a mark in the move's
//! own batch, a controller-to-be who left the game leaves `MARK_NONE` as for a
//! colour (CR 800.4a), and the trigger-time condition
//! (`cond::CHOSEN_WORD`) reads the mark of the anchoring object and nothing
//! else. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::chosen::{chosen_colour, chosen_type, chosen_word};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_prog::chosen::kind;
use gx_prog::enter::Entry;
use gx_prog::filter::Filter;
use gx_prog::spell::{Cond, On, Spell, Trigger, cond, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// Every card in the deck: a 2/2 creature.
const CARD: u16 = 301;
/// "Stand-in Siege": an enchantment whose entry chooses between two words.
const SIEGE: u16 = 320;
/// The anchored trigger's routine.
const TRIG: u16 = 42;

struct Book {
    /// The trigger-time condition of [`TRIG`].
    cond: Cond,
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = match card {
            SIEGE => (gx_compile::layout::types::ENCHANTMENT, 0),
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
    fn statics(&self, _: u16, _: u8) -> &[Static] {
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
            SIEGE => Entry {
                choose: [kind::WORD, 0],
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == SIEGE && i == 0).then_some(Trigger {
            on: On::Die,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                routine: TRIG,
                ..Spell::EMPTY
            },
        })
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == TRIG).then(|| self.trigger(SIEGE, 0, 0))?
    }
    fn trigger_cond(&self, routine: u16) -> Cond {
        if routine == TRIG {
            self.cond
        } else {
            Cond::NONE
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book { cond: Cond::NONE });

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

/// One four-seat game and the scratch it runs on.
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

    /// Proposes one `ZoneMove` of `o` onto the battlefield through `act`: the
    /// entry stage suspends the batch when the face's entry poses a choice.
    fn move_to_bf(&mut self, o: ObjRef) -> Acted {
        let bf = zone::battlefield(self.g.regions().n);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap()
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

/// CR 614.12b, 607.2f: a permanent whose entry chooses between two words asks
/// its controller-to-be as the move is proposed, offering exactly the two
/// indexes, and writes the answer as a mark in the same batch as the move, so
/// anything that watches the entry finds the choice (CR 614.12) and the
/// abilities anchored to the other word do not function (CR 607.2m).
#[test]
fn the_word_is_chosen_before_the_permanent_enters() {
    use gx_core::legal::{class, code};
    let mut w = W::new(7);
    let lib = zone::library(0);
    let siege = w.card(SIEGE, 0, lib);
    let at = w.log.1;
    assert!(
        matches!(w.move_to_bf(siege), Acted::Suspended { .. }),
        "the entry stage waits"
    );
    assert_eq!(w.zone_of(siege), lib, "not on the battlefield yet");
    assert_eq!(
        chosen_word(&mut *w.g, siege.slot as usize),
        None,
        "no mark before the answer"
    );

    let d = decision(w.step());
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 0, "the entering permanent's controller chooses");
    assert_eq!(d.count, 2, "one action per word");
    let first = w
        .index_where(&d, |c| c == code(class::CHOOSE, 0))
        .expect("word 0 is offered");
    assert!(
        w.index_where(&d, |c| c == code(class::CHOOSE, 2)).is_none(),
        "a two-word choice offers two answers"
    );

    let _ = w.apply(&d, first);
    let bf = zone::battlefield(w.g.regions().n);
    assert_eq!(w.zone_of(siege), bf, "the batch ran");
    let slot = siege.slot as usize;
    assert_eq!(chosen_word(&mut *w.g, slot), Some(0));
    assert_eq!(chosen_type(&mut *w.g, slot), None, "not a type");
    assert_eq!(chosen_colour(&mut *w.g, slot), None, "not a colour");
    // The mark is one row of the move's own batch, after the move (CR 614.12).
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

/// CR 800.4a: a player who leaves the game while choosing makes no choice, so
/// the entering permanent has no word (as a colour choice leaves none).
#[test]
fn a_chooser_who_left_makes_no_word_choice() {
    let mut w = W::new(13);
    let lib = zone::library(1);
    let siege = w.card(SIEGE, 1, lib);
    let at = w.log.1;
    assert!(matches!(w.move_to_bf(siege), Acted::Suspended { .. }));
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1));
    w.with(|cx| {
        cx.emit(&Event::new(K::SeatLeaves, 0).with_b(1u32 << 1))
            .unwrap()
    });
    let i = w.index_where(&d, |_| true).unwrap_or(0);
    let _ = w.apply(&d, i);
    assert_eq!(
        chosen_word(&mut *w.g, siege.slot as usize),
        None,
        "a departed chooser leaves no word"
    );
    assert!(
        w.log
            .since(at)
            .iter()
            .any(|e| e.event_kind() == Some(K::ZoneMove)),
        "the move still happens"
    );
}

/// CR 607.2m, 614.12b: the anchored trigger's condition reads the mark of the
/// object that carries the ability — its own word, not another object's — and
/// costs no allocation at the trigger step.
#[test]
fn the_anchored_condition_reads_its_own_mark() {
    use gx_core::legal::{class, code};
    // The word the object chose, the word its ability is anchored to, and
    // whether the trigger pends (CR 607.2m): its own word only.
    for (word, anchor, want) in [(0u8, 0u8, 1usize), (0, 1, 0), (1, 1, 1), (1, 0, 0)] {
        let mut w = W::new(21);
        let lib = zone::library(0);
        let siege = w.card(SIEGE, 0, lib);
        assert!(matches!(w.move_to_bf(siege), Acted::Suspended { .. }));
        let d = decision(w.step());
        let i = w
            .index_where(&d, |c| c == code(class::CHOOSE, u32::from(word)))
            .expect("the word is offered");
        let _ = w.apply(&d, i);
        assert_eq!(chosen_word(&mut *w.g, siege.slot as usize), Some(word));

        // The source dies with the condition set to `want`: the observe step
        // tests the trigger's trigger-time condition against the mark the
        // object carries, and pends the trigger only when they agree.
        let book = Book {
            cond: Cond {
                kind: cond::CHOSEN_WORD,
                value: i16::from(anchor),
                ..Cond::NONE
            },
        };
        let gy = zone::graveyard(0);
        let now = ObjRef {
            slot: siege.slot,
            incarnation: w.g.slots[siege.slot as usize].incarnation,
        };
        let ev = Event::zone_move(0, now.to_u32(), pack_dest(gy, Pos::Top), Cause::Destroy);
        let mut pcx = PullCx::new(&book, &mut *w.x);
        let armed = gx_alloc::check::arm();
        act::act::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, &mut pcx, &[ev], &[], &[])
            .unwrap();
        assert_eq!(armed.disarm(), 0, "the condition allocated");
        let r = w.g.regions();
        let pending = (0..r.pending.len())
            .filter(|&i| r.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .count();
        assert_eq!(pending, want, "chose {word}, anchored to {anchor}");
    }
}
