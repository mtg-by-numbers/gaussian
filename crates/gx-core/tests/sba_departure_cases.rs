//! State-based action departure and bookkeeping cases on the real engine path
//! (CR 704.3, 704.5a, 704.5b, 704.5g, 704.5h, 800.4a, 104.3a, 903.9a, 514.3a).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::game::{self, Setup};
use gx_core::control::leave::WITHDRAWN;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::{Event, EventKind as K, designation, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status, unpack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// Invented cards: a 2/2 creature; replacement stubs are 2/2 creatures except
/// `NOBODY_LOSES` and `MAY_KEEP_DAMAGE`, which are artifacts.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let card_types = match card {
            BEAR | stub::NOT_DESTROYED | stub::DESTROY_TO_EXILE | stub::DESTROY_SELF_TO_EXILE => {
                types::CREATURE
            }
            _ => types::ARTIFACT,
        };
        let pt = if card_types == types::CREATURE { 2 } else { 0 };
        Face {
            types: card_types,
            power: pt,
            toughness: pt,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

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
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        if m.ring_tail <= self.n as u64 {
            Ok(())
        } else {
            Err(FullLogError::Ahead {
                mark: m.ring_tail,
                tail: self.n as u64,
            })
        }
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.check(m)?;
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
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
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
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
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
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

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Passes until a decision posed by `kind` is reached.
    fn run_to_frame(&mut self, kind: FrameKind) -> Decision {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let o = self.apply(&d, 0);
        decision(self.until(o, |w, d| w.posing(d) == Some(kind)))
    }

    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Creates `card` on the battlefield owned and controlled by `owner`.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn obj(&self, slot: u16) -> ObjRef {
        ObjRef {
            slot,
            incarnation: self.g.slots[slot as usize].incarnation,
        }
    }

    fn mv(&mut self, o: ObjRef, to: u8) -> ObjRef {
        self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
        self.obj(o.slot)
    }

    fn empty_library(&mut self, s: usize) {
        while let Some(i) = self.g.slots.iter().position(|x| x.zone == zone::library(s)) {
            let o = self.obj(i as u16);
            self.em(Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::exile(n4::N), Pos::Top),
                Cause::Effect,
            ));
        }
    }

    fn concede(&mut self, seat: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let armed = gx_alloc::check::arm();
        let r = game::leave(&mut cx, 1 << seat);
        assert_eq!(armed.disarm(), 0);
        assert_eq!(r, Ok(true));
    }

    fn live(&mut self, seat: u8) -> bool {
        self.g.regions().header.seat_fields[4] & 1 << seat == 0
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn rows(&self, from: usize, kind: K) -> Vec<Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(|e| e.event_kind() == Some(kind))
            .copied()
            .collect()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn damage(o: ObjRef, n: u32) -> Event {
    Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n)
}

fn deathtouch_damage(o: ObjRef, n: u32) -> Event {
    damage(o, n).with_flags(1)
}

/// CR 704.3, 704.5a, 704.5g, 800.4a: a losing seat that owns a creature dying
/// in the same SBA pass has the destroy and `SeatLeaves` in one batch, and its
/// departure tail ceases all its cards (the dead creature's new graveyard
/// object included) in a second batch.
#[test]
fn loser_owns_object_dying_in_same_batch() {
    let mut w = W::new(31);
    let bear = w.create(BEAR, 3);
    w.em(damage(bear, 2));
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);

    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 1, "one SeatLeaves: {leaves:?}");
    assert_eq!(leaves[0].b, 1 << 3);
    let b_sba = leaves[0].batch;

    let moves = w.rows(from, K::ZoneMove);
    let dies: Vec<Event> = moves
        .iter()
        .copied()
        .filter(|e| e.cause == Cause::Destroy as u8)
        .collect();
    assert_eq!(dies.len(), 1, "one Destroy: {dies:?}");
    assert_eq!(dies[0].a, bear.to_u32());
    assert_eq!(unpack_dest(dies[0].c()).0, zone::graveyard(3));
    assert_eq!(
        dies[0].batch, b_sba,
        "704.3: destroy shares SeatLeaves batch"
    );

    let cease: Vec<Event> = moves
        .iter()
        .copied()
        .filter(|e| e.cause == Cause::Cease as u8)
        .collect();
    assert_eq!(cease.len(), 13, "800.4a: 12 deck cards + dead bear");
    let b_tail = cease[0].batch;
    assert!(
        b_tail > b_sba,
        "800.4a: tail follows SBA batch ({b_tail} > {b_sba})"
    );
    assert!(
        cease.iter().all(|e| e.batch == b_tail),
        "800.4a: all ceases share one tail batch"
    );
    let bear_cease = cease
        .iter()
        .find(|e| ObjRef::from_u32(e.a).slot == bear.slot)
        .copied()
        .expect("dead bear ceased in tail");
    assert_eq!(
        ObjRef::from_u32(bear_cease.a).incarnation,
        zone::next_incarnation(bear.incarnation),
        "ceased from graveyard at incremented incarnation"
    );
    assert_eq!(w.rows(from, K::GameOver).len(), 0);
    assert!(!w.live(3));
    assert_eq!(w.zone(bear), zone::NONE);
    assert!(
        w.g.slots
            .iter()
            .all(|s| s.owner() != 3 || s.zone == zone::NONE),
        "800.4a: no owned objects remain"
    );
}

/// CR 704.3, 704.5a, 800.4a: two seats at 0 or less life lose together in one
/// SBA batch (one `SeatLeaves` row per loser, ascending), and one departure
/// tail batch ceases both seats' owned objects (battlefield and own zones
/// alike).
#[test]
fn several_losers_in_one_pass() {
    let mut w = W::new(32);
    let b2 = w.create(BEAR, 2);
    let b3 = w.create(BEAR, 3);
    w.em(Event::lose_life(0, 2, 20, 0));
    w.em(Event::lose_life(0, 3, 22, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);

    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(
        leaves.len(),
        2,
        "704.3: one SeatLeaves per loser: {leaves:?}"
    );
    assert_eq!(leaves[0].b, 1 << 2);
    assert_eq!(leaves[1].b, 1 << 3);
    assert_eq!(leaves[0].cause, emit::leave_cause::LOSE);
    assert_eq!(leaves[1].cause, emit::leave_cause::LOSE);
    let b_sba = leaves[0].batch;
    assert_eq!(leaves[1].batch, b_sba, "704.3: one SBA batch");

    let cease: Vec<Event> = w
        .rows(from, K::ZoneMove)
        .into_iter()
        .filter(|e| e.cause == Cause::Cease as u8)
        .collect();
    assert_eq!(cease.len(), 26, "800.4a: 13 objects per losing seat");
    let b_tail = cease[0].batch;
    assert!(
        b_tail > b_sba,
        "800.4a: tail follows SBA batch ({b_tail} > {b_sba})"
    );
    assert!(
        cease.iter().all(|e| e.batch == b_tail),
        "800.4a: all ceases share one tail batch"
    );
    assert!(cease.iter().any(|e| e.a == b2.to_u32()));
    assert!(cease.iter().any(|e| e.a == b3.to_u32()));
    assert_eq!(w.rows(from, K::GameOver).len(), 0);
    assert!(w.live(0) && w.live(1) && !w.live(2) && !w.live(3));
    assert!(
        w.g.slots
            .iter()
            .all(|s| !matches!(s.owner(), 2 | 3) || s.zone == zone::NONE)
    );
}

/// CR 704.5a, 800.4a, 104.3a: while an SBA batch carrying two losers waits on
/// a replacement choice, one loser concedes. The concession's `SeatLeaves`
/// is a batch of its own, its departure the next one (#423), and it
/// withdraws the choice; the resumed SBA batch carries
/// only the remaining loser beside the redirected destroy, followed by one
/// departure tail for that remaining loser alone.
#[test]
fn concession_while_sba_batch_waits_on_replace_choice() {
    let mut w = W::new(33);
    w.create(stub::DESTROY_TO_EXILE, 1);
    let victim = w.create(stub::DESTROY_SELF_TO_EXILE, 1);
    w.em(damage(victim, 2));
    w.em(Event::lose_life(0, 2, 20, 0));
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;

    let _wait = w.run_to_frame(FrameKind::Replace);
    assert_eq!(w.rows(from, K::SeatLeaves).len(), 0, "none before resume");
    assert_eq!(w.rows(from, K::ZoneMove).len(), 0, "none before resume");

    w.concede(3);
    let leaves_after_concede = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves_after_concede.len(), 1);
    assert_eq!(leaves_after_concede[0].b, 1 << 3);
    let b_concede = leaves_after_concede[0].batch;
    let cease_concede: Vec<Event> = w
        .rows(from, K::ZoneMove)
        .into_iter()
        .filter(|e| e.cause == Cause::Cease as u8)
        .collect();
    assert_eq!(cease_concede.len(), 12, "800.4a: seat 3's 12 cards");
    let b_depart = cease_concede[0].batch;
    assert!(b_depart > b_concede, "the departure follows SeatLeaves");
    assert!(cease_concede.iter().all(|e| e.batch == b_depart));
    assert!(
        w.rows(from, K::ChoiceMade).iter().any(|e| e.a == WITHDRAWN),
        "open Replace choice withdrawn on concession"
    );

    let armed = gx_alloc::check::arm();
    let again = decision(w.step());
    assert_eq!(w.posing(&again), Some(FrameKind::Replace));
    let o = w.apply(&again, 0);
    w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(armed.disarm(), 0);

    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 2, "one concession + one SBA loss: {leaves:?}");
    assert_eq!(leaves[0].b, 1 << 3);
    assert_eq!(
        leaves[1].b,
        1 << 2,
        "seat 3 stripped from staged SeatLeaves"
    );
    let b_sba = leaves[1].batch;
    // The SBA batch took its batch id when it suspended in `Replace`, before
    // the concession took the next batch id.
    assert!(
        b_sba < b_concede,
        "suspended SBA kept its batch id ({b_sba} < {b_concede})"
    );

    let victim_move = w
        .rows(from, K::ZoneMove)
        .into_iter()
        .find(|e| ObjRef::from_u32(e.a).slot == victim.slot)
        .expect("victim moved");
    assert_eq!(unpack_dest(victim_move.c()).0, zone::exile(n4::N));
    assert_eq!(victim_move.batch, b_sba, "704.3: shares resumed SBA batch");

    let cease_all: Vec<Event> = w
        .rows(from, K::ZoneMove)
        .into_iter()
        .filter(|e| e.cause == Cause::Cease as u8)
        .collect();
    assert_eq!(cease_all.len(), 24, "12 for seat 3 + 12 for seat 2");
    let cease_tail: Vec<Event> = cease_all
        .into_iter()
        .filter(|e| e.batch != b_depart)
        .collect();
    assert_eq!(
        cease_tail.len(),
        12,
        "800.4a: tail ran once for seat 2 only"
    );
    let b_tail = cease_tail[0].batch;
    assert!(b_tail > b_depart && b_tail != b_sba);
    assert!(cease_tail.iter().all(|e| e.batch == b_tail));
    assert_eq!(w.rows(from, K::GameOver).len(), 0);
    assert!(w.live(0) && w.live(1) && !w.live(2) && !w.live(3));
}

/// CR 704.3, 704.5b, 704.5h, 903.9a: a suspended `Replace` SBA batch holding
/// all three bookkeeping rows (`Undesignate`, `SbaChecked`, `DeathtouchSeen`)
/// emits none of them while suspended and commits all three in the same batch
/// as the resumed replacement move.
#[test]
fn suspended_replace_batch_commits_bookkeeping_rows_in_same_batch() {
    let mut w = W::new(34);
    w.create(stub::NOBODY_LOSES, 0);
    w.create(stub::DESTROY_TO_EXILE, 1);
    let victim = w.create(stub::DESTROY_SELF_TO_EXILE, 1);
    w.em(damage(victim, 2));
    let dt = w.create(stub::NOT_DESTROYED, 0);
    w.em(deathtouch_damage(dt, 1));
    w.empty_library(1);
    w.em(Event::draw(0, 1, 0));
    let cmd = w.create(BEAR, 0);
    w.em(Event::new(K::Designate, 0)
        .with_a(cmd.to_u32())
        .with_seat(15)
        .with_c(u32::from(designation::COMMANDER) | 1 << 8));
    let _cmd = w.mv(cmd, zone::graveyard(0));
    let bit = emit::commander::return_bit(0);
    assert_ne!(emit::commander::flags(&w.g.seats[0]) & bit, 0);
    assert_ne!(w.g.seats[1].flags & zone::DREW_EMPTY, 0);
    assert_ne!(w.g.slots[dt.slot as usize].status & status::DEATHTOUCHED, 0);

    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    // 903.9a offer: seat 0 declines so only `Undesignate` is staged for `cmd`.
    let offer = w.run_to_frame(FrameKind::Sba);
    assert_eq!(offer.seat, 0);
    let o = w.apply(&offer, 0);
    let wait = decision(w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace)));
    // Nothing from phase 3 emitted while the Replace frame is suspended.
    assert_eq!(w.rows(from, K::Undesignate).len(), 0);
    assert_eq!(w.rows(from, K::SbaChecked).len(), 0);
    assert_eq!(w.rows(from, K::DeathtouchSeen).len(), 0);

    let o = w.apply(&wait, 0);
    w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(armed.disarm(), 0);

    let undo = w.rows(from, K::Undesignate);
    let checked = w.rows(from, K::SbaChecked);
    let seen = w.rows(from, K::DeathtouchSeen);
    assert_eq!(undo.len(), 1, "903.9a: {undo:?}");
    assert_eq!(checked.len(), 1, "704.5b: {checked:?}");
    assert_eq!(seen.len(), 1, "704.5h: {seen:?}");
    assert_eq!(undo[0].seat(), 0);
    assert_eq!(undo[0].c() as u8, designation::CMDR_RETURN);
    assert_eq!(checked[0].a, 1 << 1);
    assert_eq!(seen[0].a, dt.to_u32());

    let victim_move = w
        .rows(from, K::ZoneMove)
        .into_iter()
        .find(|e| ObjRef::from_u32(e.a).slot == victim.slot)
        .expect("victim exiled");
    let b_sba = victim_move.batch;
    assert_eq!(unpack_dest(victim_move.c()).0, zone::exile(n4::N));
    assert_eq!(undo[0].batch, b_sba, "Undesignate shares SBA batch");
    assert_eq!(checked[0].batch, b_sba, "SbaChecked shares SBA batch");
    assert_eq!(seen[0].batch, b_sba, "DeathtouchSeen shares SBA batch");
    assert_eq!(
        w.rows(from, K::SeatLeaves).len(),
        0,
        "dropped by NOBODY_LOSES"
    );

    assert_eq!(emit::commander::flags(&w.g.seats[0]) & bit, 0);
    assert_eq!(w.g.seats[1].flags & zone::DREW_EMPTY, 0);
    assert_eq!(w.g.slots[dt.slot as usize].status & status::DEATHTOUCHED, 0);
    assert_eq!(w.zone(dt), zone::battlefield(n4::N));
    assert!(w.live(1));
}

/// CR 514.3a, 704.3, 704.5b, 704.5h, 800.4a, 104.3a, 903.9a: when a cleanup
/// SBA pass suspends in `Replace` with bookkeeping rows (`Undesignate`,
/// `SbaChecked`, `DeathtouchSeen`) and every non-bookkeeping row drops
/// (seat 3 concedes its waiting victim and its `SeatLeaves`), only
/// bookkeeping rows emit: the pass performed no SBA, so cleanup grants no
/// priority and ends the turn directly.
#[test]
fn suspended_replace_batch_with_only_bookkeeping_rows_does_not_act_in_cleanup() {
    let mut w = W::new(35);
    // Pause inside cleanup's wear-off (`ClearDamage` optional replacement) so
    // the SBA candidates staged below hit cleanup's 514.3a check directly.
    w.create(stub::MAY_KEEP_DAMAGE, 0);
    let decoy = w.create(BEAR, 0);
    w.em(damage(decoy, 1));
    let clear_wait = w.run_to_frame(FrameKind::Replace);

    w.create(stub::DESTROY_TO_EXILE, 0);
    let victim = w.create(stub::DESTROY_SELF_TO_EXILE, 3);
    w.em(damage(victim, 2));
    let dt = w.create(stub::NOT_DESTROYED, 0);
    w.em(deathtouch_damage(dt, 1));
    w.empty_library(3);
    w.em(Event::draw(0, 3, 0));
    let cmd = w.create(BEAR, 0);
    w.em(Event::new(K::Designate, 0)
        .with_a(cmd.to_u32())
        .with_seat(15)
        .with_c(u32::from(designation::COMMANDER) | 1 << 8));
    let _cmd = w.mv(cmd, zone::graveyard(0));

    let from = w.log.n;
    // Finish wear-off, decline the 903.9a offer, stop at SBA's Replace frame.
    let o = w.apply(&clear_wait, 0);
    let offer = decision(w.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba)));
    let o = w.apply(&offer, 0);
    let _wait = decision(w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace)));

    // Seat 3 concedes: victim ceases and `SeatLeaves(1<<3)` is dropped by
    // rebuild, leaving only the three bookkeeping rows in the SBA batch.
    w.concede(3);
    let b_concede = w.rows(from, K::SeatLeaves)[0].batch;

    let armed = gx_alloc::check::arm();
    let next = decision(w.step());
    assert_eq!(armed.disarm(), 0);

    let undo = w.rows(from, K::Undesignate);
    let checked = w.rows(from, K::SbaChecked);
    let seen = w.rows(from, K::DeathtouchSeen);
    assert_eq!(undo.len(), 1, "903.9a bookkeeping emitted: {undo:?}");
    assert_eq!(checked.len(), 1, "704.5b bookkeeping emitted: {checked:?}");
    assert_eq!(seen.len(), 1, "704.5h bookkeeping emitted: {seen:?}");
    let b_sba = undo[0].batch;
    assert!(b_sba < b_concede, "suspended SBA kept its batch id");
    assert_eq!(checked[0].batch, b_sba);
    assert_eq!(seen[0].batch, b_sba);

    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 1, "only seat 3's concession: {leaves:?}");
    assert_eq!(leaves[0].b, 1 << 3);

    // CR 514.3a, 704.3: bookkeeping rows alone perform no SBA, so cleanup
    // must NOT grant priority; the next decision must be in the next turn.
    assert_eq!(
        w.rows(from, K::TurnBegin).len(),
        1,
        "514.3a: cleanup must end without priority when only bookkeeping rows emitted (got {next:?})"
    );
    assert_eq!(w.g.slots[dt.slot as usize].status & status::DEATHTOUCHED, 0);
    assert_eq!(
        emit::commander::flags(&w.g.seats[0]) & emit::commander::return_bit(0),
        0
    );
    assert!(!w.live(3));
}
