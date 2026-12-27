//! The `Replace` frame across two and more choices: every waiting row keeps
//! its applied set (CR 614.5, 616.1f; W4-1), the answer is all or nothing
//! (W4-11), the staged payload waits in the frame, not in `Scratch` (D2),
//! 07's entry numbering holds (D17, W4-14), every self-replacement goes
//! first (CR 616.1a) and a shuffle's decider is its player (CR 616.1).
//! docs/hld/07-replacement.md "Flow", "Data", "Invariants". Every engine
//! call runs armed and asserts zero allocations.

gx_alloc::install!();

use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, Env, FrameKind, StoreRng};
use gx_core::replace::{self, OwnRepl};
use gx_state::event::emit::{
    CE_ADD_KEEP_TS, RECORD_WORDS, SHIELD_WORDS, ce_scope, library_order::order_head,
    record_to_words, shield_to_words,
};
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind as K, SourceFlag, emit, facet};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};
use gx_view::repl_index::{self, routine, stub};

type St = n4::Store;
type Dv = n4::Derived;

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Game {
    /// Two seats at 20 life over a base frame with no handler.
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        let mut t = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        };
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, &mut *t.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut t.g, &mut t.d, &mut log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
        t
    }

    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn library(&mut self, owner: u8, n: usize) {
        for _ in 0..n {
            self.card(7, owner, zone::library(owner as usize));
        }
    }

    fn in_zone(&self, z: u8) -> usize {
        self.g.slots.iter().filter(|s| s.zone == z).count()
    }

    fn act<J: Journal>(&mut self, rows: &[Event], own: &[OwnRepl], payload: &[u16]) -> Acted {
        let p = Proposal {
            events: rows,
            own,
            payload,
        };
        let armed = gx_alloc::check::arm();
        let r = act::act_observed::<J, (), St, _>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&NoProgram, &mut *self.x),
            p,
            &mut NoObserve,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap()
    }

    /// [`Self::act`] without unwrapping, for a batch the engine refuses.
    fn try_act<J: Journal>(
        &mut self,
        rows: &[Event],
        payload: &[u16],
    ) -> Result<Acted, act::ActError> {
        let p = Proposal {
            events: rows,
            own: &[],
            payload,
        };
        let armed = gx_alloc::check::arm();
        let r = act::act_observed::<J, (), St, _>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&NoProgram, &mut *self.x),
            p,
            &mut NoObserve,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    /// The open frame's candidate entries, ascending.
    fn cands(&mut self) -> Vec<usize> {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.top().unwrap();
        assert_eq!(f.kind, FrameKind::Replace);
        let mut m = rframe::choices(&mut *self.g, f);
        let mut out = Vec::new();
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            out.push(i);
        }
        out
    }

    /// Answers the open choice with entry `entry`, on a fresh `Scratch`
    /// (nothing in it survives a decision, D2).
    fn answer<J: Journal>(&mut self, entry: usize) -> Result<Acted, act::ActError> {
        *self.x = gx_state::scratch::n4::Scratch::ZERO;
        let armed = gx_alloc::check::arm();
        let r = rframe::answer::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
            entry as u16,
        );
        assert_eq!(armed.disarm(), 0, "answer allocated");
        r
    }
}

/// Two draw-two effects (a, b) and a draw-to-life effect: draw 1, choose a,
/// b, then b again for the last waiting draw. a's children wait after the
/// cursor across the second choice and keep {a}, so a is never offered
/// again and choosing it is refused: 3 choices, 4 gains, life 24 (CR 614.5,
/// 616.1, 616.1f; W4-1).
#[test]
fn three_draw_replacements_apply_once_per_event() {
    let mut t = Game::new();
    t.library(0, 9);
    let (a, b) = (
        t.card(stub::DRAW_TWO, 0, zone::battlefield(4)),
        t.card(stub::DRAW_TWO, 0, zone::battlefield(4)),
    );
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    assert!(a.slot < b.slot);
    assert!(matches!(
        t.act::<NoJournal>(&[Event::draw(0, 0, 0)], &[], &[]),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    assert_eq!(c.len(), 3);
    let (ea, eb) = (c[0], c[1]);
    assert!(matches!(
        t.answer::<NoJournal>(ea).unwrap(),
        Acted::Suspended { .. }
    ));
    assert_eq!(t.cands().len(), 2, "a applied to the cursor row");
    assert!(matches!(
        t.answer::<NoJournal>(eb).unwrap(),
        Acted::Suspended { .. }
    ));
    // The last waiting draw is a's child: it holds {a}, so only b and the
    // life gain are offered, and a is refused with nothing written.
    let c = t.cands();
    assert!(!c.contains(&ea), "a offered twice for one event: {c:?}");
    assert_eq!(c.len(), 2);
    let snap = *t.g;
    assert!(t.answer::<NoJournal>(ea).is_err());
    assert!(*t.g == snap, "a refused answer wrote");
    let o = t.answer::<NoJournal>(eb).unwrap();
    // The two draws before it were done, as two life gains, before it was looked at (CR 121.2).
    assert!(matches!(o, Acted::Done { emitted: 2, .. }), "{o:?}");
    assert_eq!(t.g.seats[0].life, 24);
    assert_eq!(t.in_zone(zone::hand(0)), 0);
    assert_eq!(t.in_zone(zone::library(0)), 9);
}

/// A phase-3 refusal after the answer (a row `emit` refuses: a life gain
/// for a seat that does not exist) rolls the answer, the pop and the batch
/// back: the frame is open again, byte-equal (W4-11; 03 "Undo marks").
#[test]
fn a_refused_batch_leaves_the_frame_open() {
    let mut t = Game::new();
    t.library(0, 5);
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    let bad = Event::gain_life(0, 9, 1, 0);
    assert!(matches!(
        t.act::<Undo>(&[Event::draw(0, 0, 0), bad], &[], &[]),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let snap = *t.g;
    assert!(t.answer::<Undo>(c[0]).is_err());
    assert!(*t.g == snap, "a refused batch left the store changed");
    assert_eq!(t.cands(), c);
}

/// A `Shuffle` with a tape order staged beside a draw that meets a choice:
/// the order waits in the frame and the answer, on a fresh `Scratch`,
/// shuffles by it (D2; REVIEW F3).
#[test]
fn a_staged_shuffle_order_waits_in_the_frame() {
    let mut t = Game::new();
    t.library(0, 5);
    for i in 0..5 {
        t.card(100 + i, 1, zone::library(1));
    }
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    let cards = |t: &mut Game| {
        let r = t.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::library(1));
        seg.iter()
            .map(|&s| r.slots[s as usize].card)
            .collect::<Vec<_>>()
    };
    assert_eq!(cards(&mut t), [100, 101, 102, 103, 104]);
    let order = [4u16, 3, 2, 1, 0];
    let rows = [
        Event::draw(0, 0, 0),
        Event::shuffle(0, 1, 0, SourceFlag::Tape),
    ];
    assert!(matches!(
        t.act::<NoJournal>(&rows, &[], &order),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let o = t.answer::<NoJournal>(c[0]).unwrap();
    assert!(matches!(o, Acted::Done { .. }), "{o:?}");
    assert_eq!(
        cards(&mut t),
        [104, 103, 102, 101, 100],
        "not shuffled by the staged order"
    );
}

/// A prevention shield for seat 1 from the card in slot `src`.
fn shield(src: ObjRef) -> Shield {
    Shield {
        recipient: 1,
        source: src.to_u32(),
        remaining: 5,
        bits_controller: 1,
        ..Shield::ZERO
    }
}

/// Seat 1's library, top first, by card id.
fn library_cards(t: &mut Game) -> Vec<u16> {
    let r = t.g.regions();
    let seg = zone::segment(r.order, r.zones, r.index, zone::library(1));
    seg.iter()
        .map(|&s| r.slots[s as usize].card)
        .collect::<Vec<_>>()
}

/// Asserts shield row `row` holds `want`, word for word.
fn assert_shield_row(t: &Game, row: usize, want: &Shield) {
    let (mut got, mut exp) = ([0u16; SHIELD_WORDS], [0u16; SHIELD_WORDS]);
    assert!(shield_to_words(&t.g.shields[row], &mut got));
    assert!(shield_to_words(want, &mut exp));
    assert_eq!(got, exp, "shield row {row} is not the staged shield");
    assert_eq!(
        t.g.shields_free[row / 32] & (1 << (row % 32)),
        0,
        "row taken"
    );
}

/// A `ShieldAdd` staged beside a draw that meets a choice: its 8-word record
/// waits in the frame and the answer, on a fresh `Scratch`, writes it to the
/// row the event named (CR 615.1a; D2, D4).
#[test]
fn a_staged_shield_waits_in_the_frame() {
    let mut t = Game::new();
    t.library(0, 5);
    let src = t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    let sh = shield(src);
    let mut words = [0u16; SHIELD_WORDS];
    let add = replace::add_event(&*t.g, &sh, &mut words, 0, 0).expect("a free row");
    let row = add.c() as usize;
    let rows = [Event::draw(0, 0, 0), add];
    assert!(matches!(
        t.act::<NoJournal>(&rows, &[], &words),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let o = t.answer::<NoJournal>(c[0]).unwrap();
    assert!(matches!(o, Acted::Done { .. }), "{o:?}");
    assert_shield_row(&t, row, &sh);
}

/// A tape `Shuffle` order and a `ShieldAdd` record staged in one batch that
/// meets a choice share the frame's payload: the shield, staged first in
/// `Scratch`, is rebased after the order's words, and the answer on a fresh
/// `Scratch` applies both (CR 615.1a; D2, D4).
#[test]
fn a_staged_shield_and_shuffle_share_the_frame() {
    let mut t = Game::new();
    t.library(0, 5);
    for i in 0..5 {
        t.card(100 + i, 1, zone::library(1));
    }
    let src = t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    assert_eq!(library_cards(&mut t), [100, 101, 102, 103, 104]);
    let sh = shield(src);
    // Staged: the shield's words at 0, the order after them.
    let mut words = [0u16; SHIELD_WORDS + 5];
    let add = replace::add_event(&*t.g, &sh, &mut words, 0, 0).expect("a free row");
    let row = add.c() as usize;
    words[SHIELD_WORDS..].copy_from_slice(&[4, 3, 2, 1, 0]);
    let rows = [
        Event::draw(0, 0, 0),
        Event::shuffle(0, 1, SHIELD_WORDS as u32, SourceFlag::Tape),
        add,
    ];
    assert!(matches!(
        t.act::<NoJournal>(&rows, &[], &words),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let o = t.answer::<NoJournal>(c[0]).unwrap();
    assert!(matches!(o, Acted::Done { .. }), "{o:?}");
    assert_eq!(
        library_cards(&mut t),
        [104, 103, 102, 101, 100],
        "not shuffled by the staged order"
    );
    assert_shield_row(&t, row, &sh);
}

/// Every self-replacement of the proposing effect applies, in order, before
/// any other (CR 614.15, 616.1a): +1 then x2 on a gain of 1 is 4.
#[test]
fn every_self_replacement_goes_first() {
    let mut t = Game::new();
    let own = [
        OwnRepl {
            kind: K::GainLife,
            routine: routine::code(routine::ADD, 1),
        },
        OwnRepl {
            kind: K::GainLife,
            routine: routine::code(routine::MULTIPLY, 2),
        },
    ];
    let o = t.act::<NoJournal>(&[Event::gain_life(0, 0, 1, 0)], &own, &[]);
    assert!(matches!(o, Acted::Done { emitted: 1, .. }), "{o:?}");
    assert_eq!(t.g.seats[0].life, 24);
}

/// A shuffle affects the player whose library it is: that player decides
/// (CR 616.1), not the active player.
#[test]
fn a_shuffles_decider_is_its_player() {
    let mut t = Game::new();
    t.g.turn_plan.active = 0;
    let ev = Event::shuffle(0, 1, 0, SourceFlag::Rng);
    assert_eq!(
        replace::decider(&mut *t.g, &gx_view::derive::Buffer::view(&*t.d), &ev),
        1
    );
}

/// 07's pinned entry numbering holds across full, slots and shields refresh
/// forms (D17, W4-14).
#[test]
fn the_index_follows_the_pinned_numbering() {
    let mut t = Game::new();
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.library(0, 2);
    t.card(stub::DRAW_TO_LIFE, 1, zone::battlefield(4));
    let pull_and_check = |g: &St, d: &mut Dv, x: &mut gx_state::scratch::n4::Scratch| {
        let mut pcx = PullCx::new(&NoProgram, x);
        let armed = gx_alloc::check::arm();
        repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work).unwrap();
        let ok = replace::numbering_ok(g, &*d, &NoProgram);
        assert_eq!(armed.disarm(), 0);
        assert!(ok);
    };
    // Full form: 07's pinned numbering (`docs/hld/07-replacement.md:175-180`) requires the full refresh to run and hold order.
    #[cfg(debug_assertions)]
    let before = repl_index::form_counts();
    pull_and_check(&t.g, &mut t.d, &mut t.x);
    #[cfg(debug_assertions)]
    assert!(
        repl_index::form_counts()[0] - before[0] >= 1,
        "full form did not run"
    );
    assert_eq!(
        repl_index::count(&repl_index::read(&*t.d).unwrap().live()),
        2
    );
    // Slots form: 07's pinned numbering (`docs/hld/07-replacement.md:175-180`) requires the slots refresh to run and hold order.
    t.card(stub::DOUBLE_PREVENT_ONE, 0, zone::battlefield(4));
    #[cfg(debug_assertions)]
    let before = repl_index::form_counts();
    pull_and_check(&t.g, &mut t.d, &mut t.x);
    #[cfg(debug_assertions)]
    assert!(
        repl_index::form_counts()[1] - before[1] >= 1,
        "slots form did not run"
    );
    assert_eq!(
        repl_index::count(&repl_index::read(&*t.d).unwrap().live()),
        4
    );
    // Shields form: 07's pinned numbering (`docs/hld/07-replacement.md:175-180`) requires the shields refresh to run and hold order.
    t.g.shields[0] = Shield {
        recipient: 0,
        remaining: 3,
        ..Shield::ZERO
    };
    t.g.shields_free[0] &= !1;
    EmitDerived::regions(&mut *t.d).bump(facet::SHIELDS);
    #[cfg(debug_assertions)]
    let before = repl_index::form_counts();
    pull_and_check(&t.g, &mut t.d, &mut t.x);
    #[cfg(debug_assertions)]
    assert!(
        repl_index::form_counts()[2] - before[2] >= 1,
        "shields form did not run"
    );
    assert_eq!(
        repl_index::count(&repl_index::read(&*t.d).unwrap().live()),
        5
    );
}

/// A `CHOOSE` code whose argument is a
/// candidate entry plus 0x10000 is no candidate: it is refused with nothing
/// written, never read as its low 16 bits.
#[test]
fn a_choose_code_past_u16_is_refused() {
    let mut t = Game::new();
    t.library(0, 5);
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    assert!(matches!(
        t.act::<NoJournal>(&[Event::draw(0, 0, 0)], &[], &[]),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let snap = *t.g;
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &NoProgram, &mut *t.x);
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut t.g, &mut t.d, &mut log, &mut env);
    let f = cx.top().unwrap();
    let d = gx_core::control::Decision {
        seat: 0,
        answerer: 0,
        kind: gx_core::control::DecisionKind::Choose,
        topic: gx_core::control::kind::Topic::Replacement,
        frame: f.at,
        count: c.len() as u16,
        tag: 0,
    };
    let wide = gx_core::legal::code(gx_core::legal::class::CHOOSE, 0x1_0000 | c[0] as u32);
    let armed = gx_alloc::check::arm();
    let r = rframe::resume(&mut cx, f, d, wide);
    assert_eq!(armed.disarm(), 0, "resume allocated");
    assert!(r.is_err(), "a code past u16 was read as entry {}", c[0]);
    assert!(*t.g == snap, "a refused code wrote");
}

/// The answer takes one mark level at most
/// (a savepoint under an open mark), so with every mark level but none
/// taken by outer marks it still answers; two nested marks did not.
#[test]
fn an_answer_under_open_marks_takes_no_new_level() {
    let mut t = Game::new();
    t.library(0, 5);
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    assert!(matches!(
        t.act::<Undo>(&[Event::draw(0, 0, 0)], &[], &[]),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    // Every mark level taken: only savepoints are left.
    let mut levels = 0;
    while gx_state::event::open_mark::<Undo, (), St>(&mut t.g, &()).is_ok() {
        levels += 1;
        assert!(levels < 1024, "mark levels never ran out");
    }
    assert!(
        t.answer::<Undo>(c[0]).is_ok(),
        "the answer needed a new mark level"
    );
}

/// A `LibraryOrder` staged beside a draw that meets a choice: its header and
/// its slot ids wait in the frame and the answer reads them back, so seat 1's
/// top two cards end in the requested reversed order (CR 701.22a; D2, D4;
/// #1374 item 5).
#[test]
fn library_order_payload_survives_replace_suspension() {
    let mut t = Game::new();
    t.library(0, 5);
    for i in 0..5 {
        t.card(100 + i, 1, zone::library(1));
    }
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    assert_eq!(library_cards(&mut t), [100, 101, 102, 103, 104]);
    let (top, second) = {
        let r = t.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::library(1));
        (seg[0], seg[1])
    };
    let payload = [order_head(2, false), second, top];
    let order = Event::new(K::LibraryOrder, 0).with_seat(1).with_c(0);
    let rows = [Event::draw(0, 0, 0), order];
    assert!(matches!(
        t.act::<NoJournal>(&rows, &[], &payload),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let o = t.answer::<NoJournal>(c[0]).unwrap();
    assert!(matches!(o, Acted::Done { .. }), "{o:?}");
    assert_eq!(
        library_cards(&mut t),
        [101, 100, 102, 103, 104],
        "the staged order was lost"
    );
}

/// A `LibraryRandomBottom` staged beside a draw that meets a choice: its
/// count word and slot ids wait in the frame and the answer reads them back,
/// so seat 1's top two cards end at the bottom, first listed highest of the
/// placed cards (CR 401.4, 401.5; D2, D4; #1609).
#[test]
fn library_random_bottom_payload_survives_replace_suspension() {
    let mut t = Game::new();
    t.library(0, 5);
    for i in 0..5 {
        t.card(100 + i, 1, zone::library(1));
    }
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    let (top, second) = {
        let r = t.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::library(1));
        (seg[0], seg[1])
    };
    let payload = [2, top, second];
    let bottom = Event::new(K::LibraryRandomBottom, 0).with_seat(1).with_c(0);
    let rows = [Event::draw(0, 0, 0), bottom];
    assert!(matches!(
        t.act::<NoJournal>(&rows, &[], &payload),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let o = t.answer::<NoJournal>(c[0]).unwrap();
    assert!(matches!(o, Acted::Done { .. }), "{o:?}");
    assert_eq!(
        library_cards(&mut t),
        [102, 103, 104, 100, 101],
        "the staged bottom list was lost"
    );
}

/// A `CeAdd` staged beside a draw that meets a choice: the record waits in
/// the frame, unlocked (14 words) and locked (14 + S/16 words), and the answer
/// writes it whole with its locked set (CR 611.2, 611.2c; D2, D4; #1374
/// item 5).
#[test]
fn ce_add_payload_survives_replace_suspension() {
    for locked in [false, true] {
        let mut t = Game::new();
        t.library(0, 5);
        let src = t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
        t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
        let set_words = t.g.regions().slots.len() / 16;
        let mut rec = CeRecord {
            src: src.to_u32(),
            ts: 4321,
            routine: 77,
            part: 1,
            layer: 2,
            regs: [11, -22, 33],
            ..CeRecord::ZERO
        };
        if locked {
            rec.scope = ce_scope::SET;
        }
        let n = RECORD_WORDS + if locked { set_words } else { 0 };
        let mut payload = [0u16; RECORD_WORDS + 40];
        assert!(record_to_words(&rec, &mut payload));
        for (j, w) in payload
            .get_mut(RECORD_WORDS..n)
            .unwrap_or(&mut [])
            .iter_mut()
            .enumerate()
        {
            *w = 0x0101 * (j as u16 + 1);
        }
        let add = Event::new(K::CeAdd, 0)
            .with_a(0)
            .with_c(0)
            .with_flags(CE_ADD_KEEP_TS);
        let rows = [Event::draw(0, 0, 0), add];
        assert!(matches!(
            t.act::<NoJournal>(&rows, &[], payload.get(..n).unwrap_or(&[])),
            Acted::Suspended { .. }
        ));
        let c = t.cands();
        let o = t.answer::<NoJournal>(c[0]).unwrap();
        assert!(matches!(o, Acted::Done { .. }), "{o:?}");
        assert_eq!(
            t.g.ce[0], rec,
            "locked={locked}: the staged record was lost"
        );
        if locked {
            for (j, w) in t.g.locked[0].iter().enumerate() {
                let lo = u32::from(payload[RECORD_WORDS + 2 * j]);
                let hi = u32::from(payload[RECORD_WORDS + 2 * j + 1]);
                assert_eq!(*w, lo | hi << 16, "locked={locked}: set word {j}");
            }
        }
    }
}

/// A batch of `ShieldAdd` rows that all alias one 8-word payload slice: the
/// frame's tier is chosen on the words it will hold, not on the words staged,
/// so the wide tier takes it and the answer restores every row (#1374 item 6;
/// 07 "Data", D4).
#[test]
fn aliased_payload_offsets_select_the_wide_tier() {
    let mut t = Game::new();
    t.library(0, 5);
    let src = t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    let sh = shield(src);
    let mut payload = [0u16; SHIELD_WORDS];
    assert!(shield_to_words(&sh, &mut payload));
    let mut rows: Vec<Event> = vec![Event::draw(0, 0, 0)];
    for row in 0..32u32 {
        rows.push(Event::new(K::ShieldAdd, 0).with_a(0).with_c(row));
    }
    assert!(matches!(
        t.act::<NoJournal>(&rows, &[], &payload),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    let o = t.answer::<NoJournal>(c[0]).unwrap();
    assert!(matches!(o, Acted::Done { .. }), "{o:?}");
    for row in 0..32 {
        assert_shield_row(&t, row, &sh);
    }
}

/// A `ShieldAdd` whose staged-record offset runs past the end of the payload
/// is a malformed batch: the suspend refuses it, and an offset that would
/// overflow the sum is refused too rather than wrapping (#1374 item 6; D4).
#[test]
fn a_shield_add_offset_past_the_end_is_refused() {
    let mut t = Game::new();
    t.library(0, 5);
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    let rows = [
        Event::draw(0, 0, 0),
        Event::new(K::ShieldAdd, 0).with_a(u32::MAX).with_c(0),
    ];
    let free = t.g.shields_free;
    assert!(
        t.try_act::<NoJournal>(&rows, &[]).is_err(),
        "an offset past the payload was accepted"
    );
    assert_eq!(t.g.shields_free, free, "a refused batch wrote");
}
