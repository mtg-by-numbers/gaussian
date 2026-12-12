//! The review of `act`, `replace` and `repl_index` (#229): finite shields
//! deplete through `ShieldUse` (CR 615.7), a full index is an error the
//! caller sees (07 "Failure modes"), phased-out and face-down permanents
//! apply nothing (CR 702.26b, 708.2a), an optional lone replacement asks
//! (07 "Replace frame step"), the decider of stack and created objects (CR
//! 616.1, 109.4), nine replacements of one event all apply (CR 614.5), source
//! filters and qualifier rows (CR 614.2, 615.2), and a batch id taken only
//! when a batch commits, with phase 3 all or nothing (D4, D6). Every engine
//! call runs armed and asserts zero allocations.

gx_alloc::install!();

use gx_core::act::{self, ActError, Acted};
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, DecisionKind, Env, FrameKind, StoreRng};
use gx_core::legal::{self, class, code};
use gx_core::replace::{self, DECLINE, ReplError, result};
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{DeriveError, NoProgram, PullCx, ViewId};
use gx_view::repl_index::{self, stub};

type St = n4::Store;
type Dv = n4::Derived;

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Game {
    /// Two seats at 20 life, a base frame under any `Replace` frame.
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
        let mut log = ();
        let mut src = StoreRng;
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

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.card(card, owner, zone::battlefield(4))
    }

    fn try_act(&mut self, rows: &[Event]) -> Result<Acted, ActError> {
        let armed = gx_alloc::check::arm();
        let r = act::act::<NoJournal, (), St>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&NoProgram, &mut *self.x),
            rows,
            &[],
            &[],
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    fn act(&mut self, rows: &[Event]) -> Acted {
        self.try_act(rows).unwrap()
    }

    /// Answers the open `Replace` frame with `entry` (or `DECLINE | entry`).
    fn answer(&mut self, entry: u16) -> Acted {
        let armed = gx_alloc::check::arm();
        let r = rframe::answer::<NoJournal, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
            entry,
        );
        assert_eq!(armed.disarm(), 0, "answer allocated");
        r.unwrap()
    }

    /// The open frame's lowest candidate.
    fn first_choice(&mut self) -> u16 {
        let f = Ctx::<NoJournal, (), St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
        )
        .top()
        .unwrap();
        assert_eq!(f.kind, FrameKind::Replace);
        repl_index::first(&rframe::choices(&mut *self.g, f)).unwrap() as u16
    }

    fn shield(&mut self, row: usize, recipient: u32, remaining: u16) {
        self.g.shields[row] = Shield {
            recipient,
            remaining,
            ..Shield::ZERO
        };
        self.g.shields_free[row / 32] &= !(1 << (row % 32));
        EmitDerived::regions(&mut *self.d).bump(facet::SHIELDS);
    }

    fn shield_free(&self, row: usize) -> bool {
        self.g.shields_free[row / 32] & (1 << (row % 32)) != 0
    }

    /// Sets status bits on `o` as their event would (dirty and bumped).
    fn set_status(&mut self, o: ObjRef, bits: u16, f: facet::FacetSet) {
        self.g.slots[o.slot as usize].status |= bits;
        let mut dr = EmitDerived::regions(&mut *self.d);
        dr.set_dirty_slot(o.slot as usize, f);
        dr.bump(f);
    }
}

/// `n` damage to `o` (07 "Damage": prevention acts on `DamageDealt`).
fn dmg(o: ObjRef, n: u32) -> Event {
    gx_core::exec::damage(0, o.to_u32(), n, false)
}

/// A finite shield prevents only what it has left, depletes by `ShieldUse`
/// and ends when used up (CR 615.7; 07 "Shields"); spread over two damage
/// rows of one batch, the second sees what the first left.
#[test]
fn a_finite_shield_depletes_and_ends() {
    let mut t = Game::new();
    let c = t.bf(7, 1);
    t.shield(0, c.to_u32(), 2);
    let a = t.act(&[dmg(c, 3)]);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 3,
                result: result::PREVENTED,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(t.g.slots[c.slot as usize].damage, 1);
    assert_eq!(t.g.shields[0].remaining, 0);
    assert!(t.shield_free(0), "a used-up shield ends");
    // Spent: the next damage is not prevented.
    t.act(&[dmg(c, 2)]);
    assert_eq!(t.g.slots[c.slot as usize].damage, 3);

    let mut t = Game::new();
    let c = t.bf(7, 1);
    t.shield(0, c.to_u32(), 5);
    t.act(&[dmg(c, 3), dmg(c, 3)]);
    assert_eq!(t.g.slots[c.slot as usize].damage, 1);
    assert!(t.shield_free(0));
    // A partly used shield keeps the rest.
    let mut t = Game::new();
    let c = t.bf(7, 1);
    t.shield(0, c.to_u32(), 5);
    t.act(&[dmg(c, 2)]);
    assert_eq!(
        (t.g.slots[c.slot as usize].damage, t.g.shields[0].remaining),
        (0, 3)
    );
    assert!(!t.shield_free(0));
}

/// More replacement sources than the index holds: `act` fails with the
/// capacity stall instead of ignoring the entries that did not fit (07
/// "Failure modes"; F5).
#[test]
fn a_full_index_is_an_error_not_a_dropped_entry() {
    let mut t = Game::new();
    for _ in 0..=n4::S / 4 {
        t.bf(stub::GAIN_PLUS_ONE, 0);
    }
    let r = t.try_act(&[Event::gain_life(0, 0, 1, 0)]);
    assert_eq!(
        r,
        Err(ActError::Replace(ReplError::Derive(DeriveError::Capacity(
            ViewId::ReplIndex
        ))))
    );
    assert_eq!(t.g.seats[0].life, 20);
}

/// A phased-out permanent is treated as though it does not exist (CR
/// 702.26b) and a face-down one has no abilities (CR 708.2a): neither
/// replaces anything.
#[test]
fn phased_out_and_face_down_sources_apply_nothing() {
    for (bits, f) in [
        (status::PHASED_OUT, facet::PHASING),
        (status::FACE_DOWN, facet::FACE_DOWN),
    ] {
        let mut t = Game::new();
        let p = t.bf(stub::GAIN_PLUS_ONE, 0);
        t.act(&[Event::gain_life(0, 0, 1, 0)]);
        assert_eq!(t.g.seats[0].life, 22);
        t.set_status(p, bits, f);
        t.act(&[Event::gain_life(0, 0, 1, 0)]);
        assert_eq!(t.g.seats[0].life, 23, "status {bits:#x} still replaces");
    }
}

/// A lone optional replacement is a choice, not applied at once (07 "Replace
/// frame step": "one, mandatory?"); declining draws one card, accepting two.
#[test]
fn a_lone_optional_replacement_asks() {
    let mut t = Game::new();
    for _ in 0..4 {
        t.card(7, 0, zone::library(0));
    }
    t.bf(stub::MAY_DRAW_TWO, 0);
    let a = t.act(&[Event::draw(0, 0, 0)]);
    assert!(matches!(a, Acted::Suspended { .. }), "{a:?}");
    let e = t.first_choice();
    let mut fork = Game {
        g: Box::new(*t.g),
        d: Box::new(*t.d),
        x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
        next: t.next,
    };
    t.answer(DECLINE | e);
    assert_eq!(
        t.g.slots.iter().filter(|s| s.zone == zone::hand(0)).count(),
        1
    );
    fork.answer(e);
    assert_eq!(
        fork.g
            .slots
            .iter()
            .filter(|s| s.zone == zone::hand(0))
            .count(),
        2
    );
}

/// The legal list of a lone optional replacement offers both answers, apply
/// then decline (`CHOOSE | i`, `CHOOSE | (DECLINE | i)`), in canonical
/// order; answering with the decline code leaves the draw as it was: one
/// card from the library, none of the replacement's effect.
#[test]
fn a_lone_optional_replacement_offers_apply_and_decline() {
    let mut t = Game::new();
    for _ in 0..4 {
        t.card(7, 0, zone::library(0));
    }
    t.bf(stub::MAY_DRAW_TWO, 0);
    let a = t.act(&[Event::draw(0, 0, 0)]);
    assert!(matches!(a, Acted::Suspended { .. }), "{a:?}");
    let e = t.first_choice();
    let mut out = [0u32; 4];
    let (n, disorder) = {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &NoProgram, &mut *t.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut t.g, &mut t.d, &mut log, &mut env);
        let f = cx.top().unwrap();
        assert_eq!(f.kind, FrameKind::Replace);
        let mut sink = legal::Sink::all(&mut out);
        let armed = gx_alloc::check::arm();
        legal::enumerate(&mut cx, f, DecisionKind::Choose, &mut sink);
        assert_eq!(armed.disarm(), 0, "enumerate allocated");
        (sink.count(), sink.disorder())
    };
    assert_eq!((n, disorder), (2, 0));
    assert_eq!(
        out[..2],
        [
            code(class::CHOOSE, u32::from(e)),
            code(class::CHOOSE, u32::from(DECLINE | e))
        ]
    );
    let lib =
        t.g.slots
            .iter()
            .filter(|s| s.zone == zone::library(0))
            .count();
    t.answer((out[1] & 0x00ff_ffff) as u16);
    let count = |z| t.g.slots.iter().filter(|s| s.zone == z).count();
    assert_eq!(
        (count(zone::hand(0)), count(zone::library(0))),
        (1, lib - 1)
    );
}

/// A mandatory entry cannot be declined.
#[test]
fn a_mandatory_entry_cannot_be_declined() {
    let mut t = Game::new();
    t.card(7, 0, zone::library(0));
    t.bf(stub::DRAW_TWO, 0);
    t.bf(stub::MAY_DRAW_TWO, 0);
    assert!(matches!(
        t.act(&[Event::draw(0, 0, 0)]),
        Acted::Suspended { .. }
    ));
    let e = t.first_choice();
    let r = rframe::answer::<NoJournal, (), St, StoreRng>(
        &mut t.g,
        &mut t.d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *t.x),
        DECLINE | e,
    );
    assert_eq!(
        r,
        Err(ActError::Replace(ReplError::NotCandidate(DECLINE | e)))
    );
}

/// The decider (CR 616.1; 07 "Decider"): a spell on the stack is decided by
/// its controller (CR 109.4), an object being created by its owner, damage
/// dealt to a player by that player.
#[test]
fn deciders_of_stack_and_created_objects() {
    let mut t = Game::new();
    let s = t.card(7, 0, zone::stack(4));
    t.g.slots[s.slot as usize].set_controller(1);
    let mv = Event::zone_move(
        0,
        s.to_u32(),
        pack_dest(zone::battlefield(4), Pos::Top),
        Cause::Resolve,
    );
    assert_eq!(
        replace::decider(&mut *t.g, &gx_view::derive::Buffer::view(&*t.d), &mv),
        1
    );
    let new = Event::zone_move(
        0,
        200,
        pack_dest(zone::battlefield(4), Pos::Top),
        Cause::Create,
    )
    .with_b(7 | 1 << 24);
    assert_eq!(replace::affected(&new), replace::Affected::Created(1));
    assert_eq!(
        replace::decider(&mut *t.g, &gx_view::derive::Buffer::view(&*t.d), &new),
        1
    );
    let dealt = Event::new(K::DamageDealt, 0)
        .with_a(s.to_u32())
        .with_b(1)
        .with_c(2);
    assert_eq!(replace::affected(&dealt), replace::Affected::Seat(1));
    let tap = Event::new(K::PhaseOut, 0).with_a(s.to_u32());
    assert_eq!(replace::affected(&tap), replace::Affected::Obj(s.to_u32()));
}

/// Nine "gain that much plus 1" effects on one gain all apply, one at a
/// time, each once (CR 614.5, 616.1): the applied set bounds the chain, not
/// a depth count of applications (F12). A tenth printed on another card keeps
/// the order a question while it waits; without it nobody is asked.
#[test]
fn nine_replacements_of_one_event_all_apply() {
    for other in [false, true] {
        nine_gains(other);
    }
}

fn nine_gains(other: bool) {
    let mut t = Game::new();
    for _ in 0..9 {
        t.bf(stub::GAIN_PLUS_ONE, 0);
    }
    if other {
        t.bf(stub::GAIN_PLUS_ONE_TOO, 0);
    }
    let mut a = t.act(&[Event::gain_life(0, 0, 1, 0)]);
    let mut asked = 0;
    while let Acted::Suspended { .. } = a {
        let e = t.first_choice();
        a = t.answer(e);
        asked += 1;
    }
    // The first entry is always chosen, so the other card's is the last left.
    assert_eq!(asked, if other { 9 } else { 0 });
    assert_eq!(t.g.seats[0].life, 30 + i32::from(other));
}

/// A source filter (CR 615.2): "damage sources your opponents control would
/// deal to creatures you control" prevents an opponent's damage only.
#[test]
fn a_source_filter_reads_the_damage_source() {
    let mut t = Game::new();
    t.bf(stub::PREVENT_FROM_OPPONENTS, 0);
    let mine = t.bf(7, 0);
    let ours = t.bf(7, 0);
    let theirs = t.bf(7, 1);
    let from = |src: ObjRef| dmg(mine, 2).with_a(src.to_u32());
    t.act(&[from(theirs)]);
    assert_eq!(t.g.slots[mine.slot as usize].damage, 0);
    t.act(&[from(ours)]);
    assert_eq!(t.g.slots[mine.slot as usize].damage, 2);
}

/// A qualifier row (07 "Algorithms": cause mask): "would be destroyed"
/// exiles a destroyed creature, not a sacrificed one.
#[test]
fn a_qualifier_row_reads_the_cause() {
    let mut t = Game::new();
    t.bf(stub::DESTROY_TO_EXILE, 1);
    let a = t.bf(7, 0);
    let b = t.bf(7, 0);
    let die =
        |o: ObjRef, c| Event::zone_move(0, o.to_u32(), pack_dest(zone::graveyard(0), Pos::Top), c);
    t.act(&[die(a, Cause::Destroy)]);
    t.act(&[die(b, Cause::Sacrifice)]);
    assert_eq!(
        t.g.slots
            .iter()
            .filter(|s| s.zone == zone::exile(4))
            .count(),
        1
    );
    assert_eq!(
        t.g.slots
            .iter()
            .filter(|s| s.zone == zone::graveyard(0))
            .count(),
        1
    );
}

/// The batch id moves only when a batch commits or waits in a frame, and
/// phase 3 is all or nothing (D4, D6; F9): a batch whose second row `emit`
/// refuses leaves the first unwritten and `batch_next` where it was; a batch
/// every row of which is dropped takes no id.
#[test]
fn a_batch_id_is_taken_only_when_the_batch_commits() {
    let mut t = Game::new();
    let next = t.g.header.batch_next;
    let bad = Event::gain_life(0, 9, 1, 0);
    let r = t.try_act(&[Event::gain_life(0, 0, 2, 0), bad]);
    assert!(matches!(r, Err(ActError::Emit { row: 1, .. })), "{r:?}");
    assert_eq!(t.g.seats[0].life, 20, "row 0 rolled back");
    assert_eq!(t.g.header.batch_next, next);
    t.bf(stub::SKIP_STEP, 0);
    let a = t.act(&[Event::new(K::StepBegin, 0).with_seat(0)]);
    assert!(matches!(a, Acted::Done { emitted: 0, .. }), "{a:?}");
    assert_eq!(t.g.header.batch_next, next);
    let a = t.act(&[Event::gain_life(0, 0, 2, 0)]);
    assert!(
        matches!(a, Acted::Done { batch, .. } if batch == next),
        "{a:?}"
    );
    assert_eq!(t.g.header.batch_next, next.wrapping_add(1));
}
