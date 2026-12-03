//! The no-listener test reads the indexes as they stand (03 "No listener";
//! W6-6): a cast, which writes nothing a listener or combatant reads
//! (CR 601.2a), refreshes neither `repl_index` nor `trig_index` while no
//! slot dirtied since their last build can be a source; a new source named
//! by a dirty slot, a dirty summary past the test's budget, or a heard kind
//! sends the batch through the refresh as before. Every engine call runs
//! armed and asserts zero allocations.

gx_alloc::install!();

use gx_core::act;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{self, NoProgram, PullCx, ViewId};
use gx_view::repl_index::{self, stub};
use gx_view::trig_index::{self, stub as tstub};

type St = n4::Store;
type Dv = n4::Derived;

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        }
    }

    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(to, Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn bf(&mut self, card: u16) -> ObjRef {
        self.card(card, 0, zone::battlefield(4))
    }

    /// Both indexes current.
    fn pull(&mut self) {
        let mut cx = PullCx::new(&NoProgram, &mut *self.x);
        cx.pull(&*self.g, &mut *self.d, ViewId::ReplIndex).unwrap();
        assert!(gx_core::replace::numbering_ok(
            &*self.g, &*self.d, &NoProgram
        ));
        cx.pull(&*self.g, &mut *self.d, ViewId::TrigIndex).unwrap();
    }

    fn repl(&mut self) -> Option<u128> {
        repl_index::may_hear(&*self.g, &mut *self.d, &NoProgram)
    }

    fn trig(&mut self) -> Option<u128> {
        trig_index::may_hear(&*self.g, &mut *self.d, &NoProgram)
    }

    fn gen_of(&self, v: ViewId) -> u32 {
        derive::view_generation(&*self.d, v)
    }

    fn cast(&mut self, o: ObjRef) {
        let ev = Event::new(K::PushSpell, 0).with_a(o.to_u32()).with_seat(0);
        let armed = gx_alloc::check::arm();
        let r = act::act::<NoJournal, (), St>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&NoProgram, &mut *self.x),
            &[ev],
            &[],
            &[],
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap();
    }
}

/// A view never built is unknown; built, it holds its kinds; a dirty slot
/// that is no source leaves them; one that is a source hides them.
#[test]
fn may_hear_follows_the_slots_dirtied_since_the_build() {
    let mut t = Game::new();
    assert_eq!(t.repl(), None, "never built");
    assert_eq!(t.trig(), None, "never built");
    t.pull();
    assert_eq!(t.repl(), Some(0));
    assert_eq!(t.trig(), Some(0));
    // A vanilla permanent is dirty and no source of either index.
    t.bf(tstub::VANILLA);
    assert_eq!(t.repl(), Some(0));
    assert_eq!(t.trig(), Some(0));
    // A replacement source and a triggered source: only a refresh can tell.
    t.bf(stub::DRAW_TWO);
    assert_eq!(t.repl(), None);
    assert_eq!(t.trig(), Some(0));
    t.bf(tstub::ENTER_WATCH);
    assert_eq!(t.trig(), None);
    t.pull();
    assert_ne!(t.repl().unwrap() & K::Draw.mask(), 0);
    assert_ne!(t.trig().unwrap(), 0);
}

/// Past the budget of dirty slots the test gives up and the batch refreshes
/// (the set it leaves clean is what bounds the next test).
#[test]
fn may_hear_gives_up_past_its_budget() {
    let mut t = Game::new();
    t.pull();
    for _ in 0..8 {
        t.bf(tstub::VANILLA);
    }
    assert_eq!(t.repl(), Some(0), "at the budget");
    t.bf(tstub::VANILLA);
    assert_eq!(t.repl(), None, "past the budget");
    assert_eq!(t.trig(), None, "past the budget");
    t.pull();
    assert_eq!(t.repl(), Some(0));
}

/// A cast with no listener refreshes no index, though the slots of the last
/// permanents are dirty; with a source dirty it refreshes, as before.
#[test]
fn a_cast_with_no_listener_pulls_no_index() {
    let mut t = Game::new();
    t.pull();
    t.bf(tstub::VANILLA);
    let spell = t.card(tstub::VANILLA, 0, zone::hand(0));
    let before = (t.gen_of(ViewId::ReplIndex), t.gen_of(ViewId::TrigIndex));
    t.cast(spell);
    assert_eq!(t.g.slots[spell.slot as usize].zone, zone::stack(4));
    let after = (t.gen_of(ViewId::ReplIndex), t.gen_of(ViewId::TrigIndex));
    assert_eq!(before, after, "no index was refreshed");

    t.bf(stub::DRAW_TWO);
    t.bf(tstub::ENTER_WATCH);
    let spell = t.card(tstub::VANILLA, 0, zone::hand(0));
    let before = (t.gen_of(ViewId::ReplIndex), t.gen_of(ViewId::TrigIndex));
    t.cast(spell);
    assert_eq!(t.g.slots[spell.slot as usize].zone, zone::stack(4));
    assert_ne!(
        t.gen_of(ViewId::ReplIndex),
        before.0,
        "a new source: refreshed"
    );
    assert_ne!(
        t.gen_of(ViewId::TrigIndex),
        before.1,
        "a new source: refreshed"
    );
}
