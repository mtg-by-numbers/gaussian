//! The zone replacements of M1P-8b (CR 614.1a, 614.1c, 614.12, 113.6, 401.3,
//! 701.20a), as the real compiled definitions serve them: a battlefield card
//! that makes opponents' creatures enter tapped, one that exiles every instant
//! and sorcery card bound for a graveyard, and a card that, from any zone it is
//! in, is revealed and shuffled into its owner's library instead of being put
//! into a graveyard. Each definition is what `gx-compile` builds from the IR
//! the front lowers the matching Oracle ids to (`gx-front`'s
//! `zone_replacements` test). Every engine call that is measured runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as c;
use gx_core::act::shuffle::{ShuffleSource, Via};
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Filter, Relation};
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{EmitStore, Event, EventKind as K, SourceFlag, designation, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{Recorder, Tape, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{ReplDef, filter, routine};

type St = n4::Store;
type Dv = n4::Derived;

// The codes this lane adds, equal in both tables (gx-bench's own asserts hold
// the older codes).
const _: () = assert!(c::filter::ENTERING_OPPONENT_CREATURE == filter::ENTERING_OPPONENT_CREATURE);
const _: () = assert!(c::filter::SPELL_CARD == filter::SPELL_CARD);
const _: () = assert!(c::filter::SELF_ANYWHERE == filter::SELF_ANYWHERE);
const _: () = assert!(c::routine::ZONE_REPL == routine::ZONE_REPL);
const _: () = assert!(c::routine::REDIRECT == routine::REDIRECT);
// Madness's codes (CR 702.35a; `gx_compile::cycling::madness`).
const _: () = assert!(gx_compile::cycling::madness::MADNESS == routine::MADNESS);
const _: () =
    assert!(gx_compile::cycling::madness::DISCARDED == gx_view::repl_index::qual::DISCARDED);
const _: () = assert!(
    gx_compile::cycling::madness::TO_GRAVEYARD
        == 1 << gx_state::zone::ZoneClass::ToGraveyard as u16
);

const BOLT: u16 = 1;
const RITUAL: u16 = 2;
const BEAR: u16 = 3;
const SHUFFLER: u16 = 4;
const EXILER: u16 = 5;
const TAPPER: u16 = 6;
const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// The definition `gx-compile` builds for `r` (a card with the one
/// replacement), mapped onto the view's.
fn def_of(r: Repl) -> ReplDef {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Replacement(r)],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("the card compiles");
    let [d] = row.repl.as_slice() else {
        panic!("one definition")
    };
    assert_eq!(d.kind, c::kind::ZONE_MOVE);
    ReplDef {
        kind: K::ZoneMove,
        zq: d.zq,
        qualifier: d.qualifier,
        class: d.class,
        flags: d.flags,
        routine: d.routine,
        affected: d.affected,
        source: d.source,
    }
}

struct Cards {
    shuffle: [ReplDef; 1],
    exile: [ReplDef; 1],
    tap: [ReplDef; 1],
    /// Whether the cards above are served at all (the control games serve none).
    served: bool,
}

impl Cards {
    fn new(served: bool) -> Cards {
        Cards {
            shuffle: [def_of(Repl::SelfToLibraryShuffled { reveal: true })],
            exile: [def_of(Repl::ToGraveyardInstead {
                objects: Filter::AllOf(vec![
                    Filter::AnyOf(vec![
                        Filter::Type(CardType::Instant),
                        Filter::Type(CardType::Sorcery),
                    ]),
                    Filter::Any,
                    Filter::Not(Box::new(Filter::Token)),
                ]),
                to: Destination::Exile,
            })],
            tap: [def_of(Repl::EntersTapped(Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::Opponent),
            ])))],
            served,
        }
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            BOLT => types::INSTANT,
            RITUAL => types::SORCERY,
            BEAR | SHUFFLER | EXILER => types::CREATURE,
            TAPPER => types::ENCHANTMENT,
            _ => 0,
        };
        Face {
            types,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        self.served
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        match card {
            SHUFFLER if self.served => &self.shuffle,
            EXILER if self.served => &self.exile,
            TAPPER if self.served => &self.tap,
            _ => &[],
        }
    }
}

struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    prog: Cards,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

impl W {
    fn new(seed: u64, served: bool) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            prog: Cards::new(served),
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.prog, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let mut o = w.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("no decision")
            };
            if d.kind == DecisionKind::Priority {
                return w;
            }
            o = w.apply(&d, 0);
        }
        panic!("no priority")
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// The live object of card `card` owned by `owner`.
    fn find(&self, card: u16, owner: u8) -> ObjRef {
        let (i, s) = self
            .g
            .slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.card == card && s.owner() == owner && s.zone != zone::NONE)
            .expect("the card is in the game");
        ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        }
    }

    /// Puts `card` of `owner` into zone `to`, without any rule (setup).
    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let o = self.find(card, owner);
        if self.g.slots[usize::from(o.slot)].zone == to {
            return o;
        }
        let r = self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        r
    }

    /// A token of card `card` under `owner`'s control on the battlefield.
    fn token(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24)
        .with_flags(CREATE_TOKEN);
        let r = self.em(ev);
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        r
    }

    /// Proposes one move through the replacement rules, armed with zero
    /// allocations; returns the log's rows from before it.
    fn act(&mut self, ev: Event) -> Vec<Event> {
        let first = self.log.n;
        let rows = [ev];
        let p = Proposal {
            events: &rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let out = act::act_observed::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            p,
            &mut NoObserve,
        )
        .expect("act");
        assert_eq!(armed.disarm(), 0, "no allocation");
        assert!(matches!(out, Acted::Done { .. }));
        self.log.ev[first..self.log.n].to_vec()
    }

    fn zone(&self, card: u16, owner: u8) -> u8 {
        self.g.slots[usize::from(self.find(card, owner).slot)].zone
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].status & status::TAPPED != 0
    }
}

fn to_graveyard(o: ObjRef, owner: u8, cause: Cause) -> Event {
    Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::graveyard(usize::from(owner)), Pos::Top),
        cause,
    )
}

/// CR 113.6, 614.1a, 401.3, 701.20a: from the hand (discarded), the library
/// (milled), the stack (countered) and the battlefield (destroyed), the card is
/// revealed, put into its owner's library and the library is shuffled; it is
/// not put into a graveyard.
#[test]
fn it_is_revealed_and_shuffled_instead_from_every_zone() {
    let n = n4::N;
    let cases = [
        ("hand", zone::hand(1), Cause::Discard),
        ("library", zone::library(1), Cause::Mill),
        ("stack", zone::stack(n), Cause::Counter),
        ("battlefield", zone::battlefield(n), Cause::Destroy),
    ];
    for (name, from, cause) in cases {
        let mut w = W::new(11, true);
        let o = w.put(SHUFFLER, 1, from);
        let rows = w.act(to_graveyard(o, 1, cause));
        assert_eq!(
            w.zone(SHUFFLER, 1),
            zone::library(1),
            "{name}: in the library"
        );
        // The reveal names the object where it was, before the move; the
        // shuffle of the owner's library follows it.
        let at = |k: K| rows.iter().position(|e| e.event_kind() == Some(k));
        let (reveal, moved, shuffled) = (at(K::Reveal), at(K::ZoneMove), at(K::Shuffle));
        assert!(
            matches!((reveal, moved, shuffled), (Some(r), Some(m), Some(s)) if r < m && m < s),
            "{name}: reveal, move, shuffle: {rows:?}"
        );
        assert_eq!(
            rows[reveal.unwrap()].a,
            o.to_u32(),
            "{name}: revealed where it was"
        );
        assert_eq!(
            rows[shuffled.unwrap()].seat(),
            1,
            "{name}: its owner's library"
        );
    }
}

/// The same moves with no such card served go to the graveyard.
#[test]
fn without_the_definition_it_goes_to_the_graveyard() {
    let n = n4::N;
    for (from, cause) in [
        (zone::hand(1), Cause::Discard),
        (zone::library(1), Cause::Mill),
        (zone::stack(n), Cause::Counter),
        (zone::battlefield(n), Cause::Destroy),
    ] {
        let mut w = W::new(12, false);
        let o = w.put(SHUFFLER, 1, from);
        w.act(to_graveyard(o, 1, cause));
        assert_eq!(w.zone(SHUFFLER, 1), zone::graveyard(1), "{cause:?}");
    }
}

/// CR 614.6: the definition is the card's own: another card going to a
/// graveyard is put there.
#[test]
fn another_card_is_put_into_the_graveyard() {
    let mut w = W::new(13, true);
    w.put(SHUFFLER, 1, zone::hand(1));
    let o = w.put(BEAR, 1, zone::hand(1));
    w.act(to_graveyard(o, 1, Cause::Discard));
    assert_eq!(w.zone(BEAR, 1), zone::graveyard(1));
    assert_eq!(w.zone(SHUFFLER, 1), zone::hand(1), "untouched");
}

/// CR 400.7: a card that was shuffled away is a new object, and its
/// definition still applies the next time it would be put into a graveyard.
#[test]
fn it_applies_again_as_a_new_object() {
    let mut w = W::new(14, true);
    let o = w.put(SHUFFLER, 1, zone::hand(1));
    w.act(to_graveyard(o, 1, Cause::Discard));
    let again = w.put(SHUFFLER, 1, zone::hand(1));
    w.act(to_graveyard(again, 1, Cause::Discard));
    assert_eq!(w.zone(SHUFFLER, 1), zone::library(1));
}

/// CR 614.1a: an instant or sorcery card, not a token, that would be put into
/// a graveyard from anywhere is exiled instead: discarded from the hand,
/// countered on the stack, whichever owner.
#[test]
fn instants_and_sorceries_are_exiled_instead() {
    let n = n4::N;
    let cases = [
        (BOLT, 0, zone::hand(0), Cause::Discard),
        (BOLT, 1, zone::hand(1), Cause::Discard),
        (RITUAL, 1, zone::stack(n), Cause::Counter),
        (RITUAL, 0, zone::library(0), Cause::Mill),
    ];
    for (card, owner, from, cause) in cases {
        let mut w = W::new(21, true);
        w.put(EXILER, 0, zone::battlefield(n));
        let o = w.put(card, owner, from);
        w.act(to_graveyard(o, owner, cause));
        assert_eq!(w.zone(card, owner), zone::exile(n), "{card} {cause:?}");
    }
}

/// CR 614.6: a creature card, or a token, is put into the graveyard; and
/// without the definition's source on the battlefield so is an instant.
#[test]
fn other_objects_are_put_into_the_graveyard() {
    let n = n4::N;
    // A creature card.
    let mut w = W::new(22, true);
    w.put(EXILER, 0, zone::battlefield(n));
    let o = w.put(BEAR, 1, zone::hand(1));
    w.act(to_graveyard(o, 1, Cause::Discard));
    assert_eq!(w.zone(BEAR, 1), zone::graveyard(1));
    // A token, even one with an instant's face (it is not a card, CR 111.1).
    let mut w = W::new(23, true);
    w.put(EXILER, 0, zone::battlefield(n));
    let t = w.token(BOLT, 1);
    w.act(to_graveyard(t, 1, Cause::Destroy));
    let s = &w.g.slots[usize::from(t.slot)];
    assert_ne!(s.zone, zone::exile(n), "a token is not exiled");
    // The source in the hand does nothing: it functions on the battlefield.
    let mut w = W::new(24, true);
    w.put(EXILER, 0, zone::hand(0));
    let o = w.put(BOLT, 1, zone::hand(1));
    w.act(to_graveyard(o, 1, Cause::Discard));
    assert_eq!(w.zone(BOLT, 1), zone::graveyard(1));
}

/// CR 614.1c, 614.12: a creature an opponent of the source's controller
/// controls enters tapped; the controller's own enters untapped.
#[test]
fn opponents_creatures_enter_tapped() {
    let n = n4::N;
    let bf = |_| pack_dest(zone::battlefield(n), Pos::Bottom);
    let mut w = W::new(31, true);
    w.put(TAPPER, 0, zone::battlefield(n));
    let theirs = w.put(BEAR, 1, zone::hand(1));
    w.act(Event::zone_move(0, theirs.to_u32(), bf(0), Cause::Effect));
    assert!(
        w.tapped(w.find(BEAR, 1)),
        "an opponent's creature is tapped"
    );
    let mine = w.put(SHUFFLER, 0, zone::hand(0));
    w.act(Event::zone_move(0, mine.to_u32(), bf(0), Cause::Effect));
    assert!(
        !w.tapped(w.find(SHUFFLER, 0)),
        "its controller's is untapped"
    );
    // A creature token an opponent creates enters tapped too.
    let tok = Event::zone_move(0, u32::from(w.next), bf(0), Cause::Create)
        .with_b(u32::from(BEAR) | 2 << 24)
        .with_flags(CREATE_TOKEN);
    w.act(tok);
    let made =
        w.g.slots
            .iter()
            .filter(|s| s.zone == zone::battlefield(n) && s.card == BEAR && s.owner() == 2)
            .count();
    assert_eq!(made, 1);
    assert!(
        w.g.slots
            .iter()
            .any(|s| s.card == BEAR && s.owner() == 2 && s.status & status::TAPPED != 0),
        "the token enters tapped"
    );
}

/// CR 614.1c: a noncreature permanent of an opponent enters untapped, and
/// without the source nothing is tapped.
#[test]
fn only_creatures_and_only_with_the_source() {
    let n = n4::N;
    let bf = pack_dest(zone::battlefield(n), Pos::Bottom);
    let mut w = W::new(32, true);
    w.put(TAPPER, 0, zone::battlefield(n));
    let o = w.put(TAPPER, 1, zone::hand(1));
    w.act(Event::zone_move(0, o.to_u32(), bf, Cause::Effect));
    // The seat-1 enchantment is the second source on the battlefield and is not
    // a creature: untapped.
    assert!(!w.tapped(w.find(TAPPER, 1)));
    let mut w = W::new(33, true);
    let o = w.put(BEAR, 1, zone::hand(1));
    w.act(Event::zone_move(0, o.to_u32(), bf, Cause::Effect));
    assert!(!w.tapped(w.find(BEAR, 1)), "no source on the battlefield");
}

/// 07 "Entry numbering": a source outside the battlefield lists only the
/// definitions that function in every zone, and the pinned numbering (which a
/// `Replace` frame checks before it reads a set back) holds with the card in
/// each zone, beside a battlefield source.
#[test]
fn the_entry_numbering_holds_in_every_zone() {
    use gx_view::derive::ViewId;
    let n = n4::N;
    for from in [
        zone::hand(1),
        zone::library(1),
        zone::stack(n),
        zone::battlefield(n),
        zone::graveyard(1),
    ] {
        let mut w = W::new(41, true);
        w.put(EXILER, 0, zone::battlefield(n));
        w.put(SHUFFLER, 1, from);
        let mut pcx = PullCx::new(&w.prog, &mut *w.x);
        pcx.pull(&*w.g, &mut *w.d, ViewId::ReplIndex).expect("pull");
        assert!(
            gx_core::replace::numbering_ok(&*w.g, &*w.d, &w.prog),
            "zone {from}"
        );
        let idx = gx_view::repl_index::read(&*w.d).expect("view");
        assert_eq!(
            gx_view::repl_index::count(&idx.live()),
            5,
            "the exile entry and the four seats' shuffle entries (every copy, wherever it is), zone {from}"
        );
    }
}

impl W {
    /// The slots in `seat`'s library, top first.
    fn library(&mut self, seat: usize) -> Vec<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(seat)).to_vec()
    }

    /// [`W::act`] drawing the shuffle's order from `shuf`.
    fn act_from(&mut self, ev: Event, shuf: &dyn ShuffleSource) -> Vec<Event> {
        let first = self.log.n;
        let rows = [ev];
        let p = Proposal {
            events: &rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let out = act::act_shuffled::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            (p, Some(shuf)),
            &mut NoObserve,
        )
        .expect("act");
        assert!(matches!(out, Acted::Done { .. }));
        self.log.ev[first..self.log.n].to_vec()
    }
}

/// CR 401.3, 701.24a: a store with no generator of its own (a tape-driven
/// game, the scenario runner) shuffles the library the card joined through the
/// chance source the caller holds: the row carries that source's flag and the
/// recorded order, and the order is applied.
#[test]
fn a_tape_driven_store_shuffles_the_library_through_its_source() {
    let mut w = W::new(15, true);
    w.g.header.rng = [0; 32];
    let o = w.put(SHUFFLER, 1, zone::hand(1));
    let len = w.library(1).len() + 1;
    // order[k] = the old position now at k: the whole library reversed.
    let order: Vec<u16> = (0..len as u16).rev().collect();
    let mut buf = vec![0u32; len + 4];
    let mut rec = Recorder::new(&mut buf);
    rec.shuffle(&order).unwrap();
    let words = rec.words().to_vec();
    let mut tape = Tape::new(&words);
    let rows = w.act_from(to_graveyard(o, 1, Cause::Discard), &Via::new(&mut tape));
    let sh: Vec<&Event> = rows
        .iter()
        .filter(|e| e.event_kind() == Some(K::Shuffle))
        .collect();
    assert_eq!(sh.len(), 1, "one shuffle row: {rows:?}");
    assert_eq!(sh[0].seat(), 1);
    assert_eq!(sh[0].flags(), SourceFlag::Tape as u8, "{rows:?}");
    assert!(tape.is_done(), "the tape's order was drawn");
    // The card went in on top (position 0); the reversal puts it last.
    let (lib, now) = (w.library(1), w.find(SHUFFLER, 1));
    assert_eq!(lib.len(), len);
    assert_eq!(
        lib.last().copied(),
        Some(now.slot),
        "the moved card is last"
    );
}

/// The 903.9b redirect after the shuffle entry: the commander goes to the
/// command zone instead of the library the reveal-and-shuffle sent it to, so no
/// shuffle of a library it did not join is left in the batch (CR 401.3, 616.1).
/// Every order the entries can be answered in ends with exactly the rows its
/// zone calls for, and some order sends it to the command zone after the reveal.
#[test]
fn a_later_commander_redirect_leaves_no_shuffle_row() {
    /// Plays the answers in `path`; `Err(count)` when another choice of
    /// `count` answers is open (or `path` names a missing one).
    fn play(path: &[u16]) -> Result<(u8, Vec<Event>), u16> {
        let mut w = W::new(16, true);
        let o = w.put(SHUFFLER, 1, zone::battlefield(n4::N));
        w.em(Event::new(K::Designate, 0)
            .with_a(o.to_u32())
            .with_c(u32::from(designation::COMMANDER) | 1 << 8));
        let first = w.log.n;
        let rows = [to_graveyard(o, 1, Cause::Destroy)];
        let p = Proposal {
            events: &rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&w.prog, &mut *w.x);
        let out = act::act_observed::<Full, dyn FullLog, St, _>(
            &mut w.g,
            &mut w.d,
            &mut *w.log,
            &mut pcx,
            p,
            &mut NoObserve,
        )
        .expect("act");
        if matches!(out, Acted::Suspended { .. }) {
            let mut o = w.step();
            // The game stands at a priority decision, still open: pass it.
            if let Outcome::Decision(d) = o
                && d.kind == DecisionKind::Priority
            {
                o = w.apply(&d, 0);
            }
            for &i in path {
                let Outcome::Decision(d) = o else { break };
                if d.kind != DecisionKind::Choose {
                    break;
                }
                if i >= d.count {
                    return Err(d.count);
                }
                o = w.apply(&d, i);
            }
            if let Outcome::Decision(d) = o
                && d.kind == DecisionKind::Choose
            {
                return Err(d.count);
            }
        }
        Ok((w.zone(SHUFFLER, 1), w.log.ev[first..w.log.n].to_vec()))
    }

    let mut redirected_after_reveal = false;
    let mut leaves = 0;
    let mut stack: Vec<Vec<u16>> = vec![vec![]];
    while let Some(path) = stack.pop() {
        match play(&path) {
            Err(count) => {
                for i in 0..count {
                    let mut next = path.clone();
                    next.push(i);
                    assert!(next.len() <= 4, "a choice that never ends: {next:?}");
                    stack.push(next);
                }
            }
            Ok((z, rows)) => {
                leaves += 1;
                let shuffles = rows
                    .iter()
                    .filter(|e| e.event_kind() == Some(K::Shuffle))
                    .count();
                let revealed = rows.iter().any(|e| e.event_kind() == Some(K::Reveal));
                let in_library = z == zone::library(1);
                assert_eq!(
                    shuffles,
                    usize::from(in_library && revealed),
                    "path {path:?}: zone {z}, rows {rows:?}"
                );
                redirected_after_reveal |= revealed && z == zone::command(n4::N);
            }
        }
    }
    assert!(leaves > 0);
    assert!(
        redirected_after_reveal,
        "some answer order applies the shuffle entry, then the 903.9b redirect"
    );
}

/// CR 614.1d, 616.1f: "enters tapped" once more changes nothing for what
/// already enters tapped, unless "enters untapped" may still apply.
#[test]
fn a_second_enters_tapped_changes_nothing_unless_one_untaps() {
    use gx_core::replace::tapped_already;
    use gx_state::event::emit::enter_face;
    use gx_state::store::d07_replacement::ReplEntry;
    let effect = |form, arg| -> ReplEntry {
        let def = ReplDef {
            kind: K::ZoneMove,
            zq: 1,
            qualifier: 0,
            class: gx_view::repl_index::class::OTHER,
            flags: 0,
            routine: routine::code(form, arg),
            affected: filter::ANY,
            source: filter::ANY,
        };
        gx_view::repl_index::entry_of(&def, 0, gx_view::repl_index::NIL)
    };
    let tap = effect(routine::ZONE_REPL, 2);
    let untap = effect(routine::ZONE_REPL, 3);
    let other = effect(routine::ADD, 2);
    let mv = to_graveyard(ObjRef::NONE, 0, Cause::Effect);
    let moved = mv.with_b(mv.b | enter_face::TAPPED);
    let new = to_graveyard(ObjRef::NONE, 0, Cause::Create);
    let made = new.with_flags(new.flags() | enter_face::CREATE_TAPPED);
    for (i, (ev, e, all, want)) in [
        (moved, tap, [tap, other], true),
        (made, tap, [tap, other], true),
        (mv, tap, [tap, other], false),
        (new, tap, [tap, other], false),
        (moved, tap, [tap, untap], false),
        (made, tap, [tap, untap], false),
        (moved, untap, [tap, untap], false),
        (moved, other, [tap, other], false),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(tapped_already(ev, e, all.iter()), *want, "case {i}");
    }
}
