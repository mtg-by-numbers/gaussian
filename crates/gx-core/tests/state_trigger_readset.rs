//! A state trigger's condition runs only when a facet it reads moved since
//! the last check (docs/hld/08-triggers.md "Algorithms"; CR 603.8; #601).
//! Every `check_state` call is armed and allocates nothing.

gx_alloc::install!();

use gx_core::act;
use gx_core::control::{self, Ctx, Env, StoreRng};
use gx_core::trigger;
use gx_state::event::emit::EmitStore;
use gx_state::event::facet;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;
use gx_view::trig_index::{condition, state_seen, stub};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card is a 3/3 creature but the state watcher.
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == stub::NO_CREATURES {
            return Face::default();
        }
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: 3,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
}

static PROG: Prog = Prog;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    /// Rows the batch-end state checks of `act` pended since the last `check`.
    carry: u16,
}

/// Used pending rows.
fn pending_rows(g: &St) -> u16 {
    g.pending_free
        .iter()
        .map(|w| w.count_zeros() as u16)
        .sum::<u16>()
        .saturating_sub((g.pending_free.len() * 32 - g.pending.len()) as u16)
}

fn world() -> World {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    for s in 0..4 {
        g.seats[s].life = 20;
    }
    World {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        carry: 0,
    }
}

impl World {
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }
    fn act(&mut self, evs: &[Event]) {
        let before = pending_rows(&self.g);
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
        // CR 603.8: the batch's own state check pends too.
        self.carry += pending_rows(&self.g) - before;
    }
    /// One armed `check_state`: how many it pended.
    fn check(&mut self) -> u16 {
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let n =
            trigger::check_state::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx)
                .expect("check_state");
        assert_eq!(armed.disarm(), 0, "check_state allocates nothing");
        n + core::mem::take(&mut self.carry)
    }
    /// The trigger hook (check, then place), then `step`.
    fn place(&mut self) {
        self.carry = 0;
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        {
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut log,
                &mut env,
            );
            control::trigger::hook(&mut cx).unwrap();
        }
        let _ = control::step::<NoJournal, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
        );
    }
    fn stack(&self) -> &[u16] {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        )
    }
    fn top(&self) -> ObjRef {
        let s = self.stack()[0];
        ObjRef {
            slot: s,
            incarnation: self.g.slots[s as usize].incarnation,
        }
    }
    /// Moves one facet's generation by one, as `emit` does for an event whose
    /// only written facet is that one (`StackWord` for `STACK`, `PendingLki`
    /// for `PENDING`), and nothing else, so a new move of the stamp can be
    /// shown to be that facet's alone.
    fn move_facet(&mut self, f: facet::FacetSet) {
        let at = 4 * f.trailing_zeros() as usize;
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.d.generations[at..at + 4]);
        let g = u32::from_le_bytes(b).wrapping_add(1);
        self.d.generations[at..at + 4].copy_from_slice(&g.to_le_bytes());
    }
    /// Clears every trigger record's `on_stack` by hand, as a `PopStack` of
    /// the ability's stack object would, leaving out that event's `PENDING`
    /// bump: the answer can pend again while only one other facet moves.
    fn clear_on_stack(&mut self) {
        for m in self.g.regions().trig_records.iter_mut() {
            m.set_on_stack(0);
        }
    }
}

fn destroy(obj: ObjRef, owner: u8) -> Event {
    Event::zone_move(
        0,
        obj.to_u32(),
        pack_dest(zone::graveyard(owner as usize), Pos::Top),
        Cause::Destroy,
    )
}

/// CR 603.8, 702.26b: with no facet the condition reads moved, it is not
/// run again. The phase-out is a direct store write, no event, so no
/// generation moves: a deliberate inconsistency only this gate ignores. Red
/// before: the condition ran at every check and pended.
#[test]
fn an_unchanged_board_does_not_rerun_the_condition() {
    let mut w = world();
    let c = w.create(0, stub::VANILLA);
    w.create(0, stub::NO_CREATURES);
    assert_eq!(w.check(), 0, "a creature is controlled");
    w.g.slots[c.slot as usize].status |= zone::status::PHASED_OUT;
    assert_eq!(w.check(), 0, "the stamp held: the condition did not run");
}

/// CR 603.8: a real change runs the condition once; it pends once.
#[test]
fn a_real_change_runs_it_once() {
    let mut w = world();
    let c = w.create(0, stub::VANILLA);
    w.create(0, stub::NO_CREATURES);
    assert_eq!(w.check(), 0);
    w.act(&[destroy(c, 0)]);
    assert_eq!(w.check(), 1, "the last creature left");
    assert_eq!(w.check(), 0, "its record is pending");
}

/// CR 603.8: once its ability leaves the stack and the state still holds,
/// the trigger pends again.
#[test]
fn it_pends_again_after_leaving_the_stack_while_still_true() {
    let mut w = world();
    w.create(0, stub::NO_CREATURES);
    w.place();
    assert_eq!(w.stack().len(), 1);
    assert_eq!(w.check(), 0, "on the stack");
    let top = w.top();
    let before = pending_rows(&w.g);
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let _ = trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, top);
    assert!(w.stack().is_empty());
    // The batch that pops the ability checks the state itself (CR 603.8).
    let pended = pending_rows(&w.g) - before + w.check();
    assert_eq!(pended, 1, "still true, off the stack: it pends");
    assert_eq!(w.check(), 0);
}

/// CR 603.8: the life condition reads `LIFE`: a life change moves the stamp,
/// a tap does not. (No state stub carries it yet, so the stamp is read
/// directly.)
#[test]
fn a_life_condition_reads_life() {
    assert_eq!(condition::read_set(condition::LIFE_10), Some(facet::LIFE));
    let mut w = world();
    let c = w.create(0, stub::VANILLA);
    w.create(0, stub::NO_CREATURES);
    let _ = w.check();
    let reads = condition::read_set(condition::LIFE_10).unwrap();
    let before = state_seen::now(&*w.d, reads);
    w.act(&[Event::new(K::Tap, 0).with_a(c.to_u32())]);
    assert_eq!(state_seen::now(&*w.d, reads), before, "a tap is not read");
    w.act(&[Event::new(K::LoseLife, 0).with_seat(0).with_b(15)]);
    assert_ne!(state_seen::now(&*w.d, reads), before, "life moved");
}

/// CR 603.8: the state stub whose condition reads the stack alone re-runs when
/// `STACK` moves, and its read-set holds no `ZONE`. Every event that changes
/// the stack's occupancy writes `PENDING` too, so the record's `on_stack` mark
/// is cleared by hand (as a `PopStack` of its object would) and the move is a
/// bare `STACK` bump: `STACK` is then the only generation the stamp holds that
/// moves. Red before: with `STACK` out of the stamp, the last check pends 0.
#[test]
fn a_stack_only_change_reruns_the_condition() {
    assert_eq!(
        condition::read_set(condition::STACK_EMPTY),
        Some(facet::STACK),
        "the stack alone, and no ZONE"
    );
    let mut w = world();
    w.create(0, stub::STACK_EMPTY);
    assert_eq!(w.check(), 1, "the stack is empty: it pends");
    w.clear_on_stack();
    assert_eq!(w.check(), 0, "nothing moved: the stamp held");
    w.move_facet(facet::STACK);
    assert_eq!(w.check(), 1, "the stack moved: the condition re-ran");
    assert_eq!(w.check(), 0, "and its record is pending again");
}

/// CR 603.8: `PENDING` is common to every state condition's answer: the
/// trigger records whose `on_stack` the check reads live in the pending
/// region, and `TriggerPend`, `TriggerPut` and `PopStack` bump its generation.
/// A move of it alone re-runs the condition. Red before: with `PENDING` out of
/// the stamp, the last check pends 0.
#[test]
fn a_pending_only_change_reruns_the_condition() {
    let mut w = world();
    w.create(0, stub::STACK_EMPTY);
    assert_eq!(w.check(), 1, "the stack is empty: it pends");
    w.clear_on_stack();
    assert_eq!(w.check(), 0, "nothing moved: the stamp held");
    w.move_facet(facet::PENDING);
    assert_eq!(w.check(), 1, "the pending pool moved: it re-ran");
}

/// A zeroed `derived` re-runs every condition without changing the answer,
/// and a fork answers as its parent.
#[test]
fn a_zeroed_derived_reruns_without_changing_the_answer() {
    let mut w = world();
    let c = w.create(0, stub::VANILLA);
    w.create(0, stub::NO_CREATURES);
    assert_eq!(w.check(), 0);
    w.act(&[destroy(c, 0)]);
    let mut fork = World {
        g: Box::new(*w.g),
        d: Box::new(*w.d),
        x: Box::new(Scratch::ZERO),
        carry: w.carry,
    };
    assert_eq!(w.check(), 1);
    assert_eq!(fork.check(), 1, "a fork gives the parent's answer");
    let mut cold = World {
        g: Box::new(*fork.g),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        carry: fork.carry,
    };
    assert_eq!(cold.check(), 0, "its record is pending: the same answer");
}
