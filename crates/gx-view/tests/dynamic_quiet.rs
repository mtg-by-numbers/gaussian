//! CR 611.3a, 726.2, 110.5, 506.4: a dynamic static condition makes `ce`
//! rebuild when something it reads moved, and only then (06 "Static
//! conditions"). The host-monarch conditions read the source's attach link,
//! the host, and the monarch designation (the host's controller after layer 2 is
//! read in the layer walk, `host_monarch_static.rs`); `SOURCE_UNTAPPED`
//! and `SOURCE_ATTACKING` read their own source's status and no other
//! permanent's. An unrelated event (another permanent tapping, a life
//! change) leaves `ce` alone; a code with no classification still rebuilds at
//! every pull.
//!
//! A rebuild is seen through the program: `ce`'s build asks every used slot
//! for its statics, the quiet test and the pull's own-source test only a
//! dirty one, so a pull that asked for a never-touched bystander's statics
//! rebuilt. The last test walks random events, some under a mark that is then
//! rolled back as a search does, and compares the incremental `ce` and `chars`
//! with a rebuild from a zeroed `derived` after each.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{Atom, Filter as ProgFilter, atom, cmp};
use gx_state::event::emit::face_change;
use gx_state::event::{Event, EventKind, designation, emit, open_mark, rollback, tally};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer, static_cond};
use gx_view::derive::{self, Buffer, Pull, ViewId};
use gx_view::{ce, chars};

#[path = "dynamic_quiet/prog.rs"]
mod prog;
use prog::*;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    p: Prog,
    /// A mark is open: events are journalled for its rollback.
    marked: bool,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p: Prog::default(),
            marked: false,
        }
    }

    /// Emits `ev`; a refused event changed nothing (03 "Algorithms").
    fn try_em(&mut self, ev: Event) -> bool {
        let (g, d) = (&mut *self.g, &mut *self.d);
        if self.marked {
            emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).is_ok()
        } else {
            emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok()
        }
    }

    fn em(&mut self, ev: Event) {
        assert!(self.try_em(ev), "emit");
    }

    /// Emits `ev` with its payload (a record's words).
    fn em_with(&mut self, ev: Event, payload: &[u16]) {
        let (g, d) = (&mut *self.g, &mut *self.d);
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, payload).expect("emit");
    }

    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }

    fn create(&mut self, seat: u8, slot: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24)));
    }

    fn attach(&mut self, att: u16, host: u16) {
        let (a, h) = (self.obj(att), self.obj(host));
        self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }

    fn unattach(&mut self, att: u16) {
        let a = self.obj(att);
        self.em(Event::new(EventKind::Unattach, 0).with_a(a));
    }

    fn leave(&mut self, slot: u16) {
        let o = self.obj(slot);
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        self.em(Event::zone_move(0, o, to, Cause::Destroy));
    }

    fn turn(&mut self, slot: u16, kind: EventKind) {
        let o = self.obj(slot);
        self.em(Event::new(kind, 0).with_a(o));
    }

    fn transform(&mut self, slot: u16) {
        let o = self.obj(slot);
        let next = u32::from(self.g.slots[usize::from(slot)].face == 0);
        self.em(Event::new(EventKind::SetFace, 0)
            .with_a(o)
            .with_c(next)
            .with_cause(face_change::TRANSFORM));
    }

    /// The setup of a game of `n` seats at 20 life, seat 0 starting.
    fn setup(&mut self, n: u32) {
        self.em(Event::new(EventKind::GameSetup, 0)
            .with_seat(0)
            .with_b(20)
            .with_c(n));
    }

    /// Pulls `sba_cand`, as a legal listing does.
    fn pull_sba(&mut self) -> Pull {
        let (g, d) = (&*self.g, &mut *self.d);
        derive::pull(g, d, &self.p, &mut *self.w, ViewId::SbaCand).expect("sba_cand")
    }

    /// The crown passes to `seat`: the one holder (CR 726.3) is replaced.
    fn monarch(&mut self, seat: u8) {
        for old in 0..4 {
            if old != seat {
                self.uncrown(old);
            }
        }
        let c = u32::from(designation::MONARCH) | (1 << 8);
        self.em(Event::new(EventKind::Designate, 0)
            .with_seat(seat)
            .with_c(c));
    }

    fn uncrown(&mut self, seat: u8) {
        if self.g.seats[usize::from(seat)].designations & (1 << designation::MONARCH) == 0 {
            return;
        }
        let c = u32::from(designation::MONARCH);
        self.em(Event::new(EventKind::Undesignate, 0)
            .with_seat(seat)
            .with_c(c));
    }

    /// Pulls `ce` alone: what the pull said, and whether it rebuilt (it asked
    /// the untouched bystander for its statics).
    fn pull_ce(&mut self) -> (Pull, bool) {
        let before = self.p.asked.get();
        let armed = gx_alloc::check::arm();
        let r = derive::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w, ViewId::Ce);
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        (r.expect("ce"), self.p.asked.get() != before)
    }

    /// Whether the next pull of `ce` rebuilds.
    fn rebuilds(&mut self) -> bool {
        self.pull_ce().1
    }

    /// Pulls `chars`: whether the pull refreshed `ce` at all, and the slot's
    /// power and toughness.
    fn chars(&mut self, slot: usize) -> (bool, (i16, i16)) {
        let armed = gx_alloc::check::arm();
        let r = chars::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        let ce = matches!(r, Pull::Refreshed { views, .. } if views & ViewId::Ce.bit() != 0);
        let ch = chars::get(&self.d.view(), slot).expect("slot");
        (ce, (ch.power, ch.toughness))
    }

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        self.chars(slot).1
    }

    fn entries(&self) -> usize {
        ce::count(&self.d.view())
    }
}

/// Seat 1's host in slot 0 with seat 0's "unless" Aura (slot 1) on it, the
/// bystander in slot 2 and the tapper in slot 3; everything pulled once.
fn aura_board(aura: u16) -> World {
    let mut w = World::new();
    w.create(1, 0, HOST);
    w.create(0, 1, aura);
    w.create(2, 2, BYSTANDER);
    w.create(3, 3, TAPPER);
    w.attach(1, 0);
    let _ = w.pt(0);
    w
}

/// CR 726.2, 726.3: each change of who the monarch is rebuilds `ce` and
/// moves the host, including the crown passing between two seats (some seat
/// is the monarch before and after, so "is anyone the monarch" does not move).
#[test]
fn a_monarch_change_rebuilds_and_moves_the_host() {
    let mut w = aura_board(UNLESS);
    assert_eq!(w.pt(0), (4, 4), "no monarch");
    assert_eq!(w.entries(), 1, "the walk decides, so the entry is kept");
    w.monarch(1);
    assert!(w.rebuilds(), "the host's controller takes the crown");
    assert_eq!(w.pt(0), (2, 2));
    w.monarch(2);
    assert!(w.rebuilds(), "the crown passes to another seat");
    assert_eq!(w.pt(0), (4, 4));
    w.monarch(1);
    assert!(w.rebuilds(), "the crown passes back");
    assert_eq!(w.pt(0), (2, 2));
    w.uncrown(1);
    assert!(w.rebuilds(), "the crown is put down");
    assert_eq!(w.pt(0), (4, 4));
}

/// The same through one pull of `chars`, with no `ce` pull of its own first:
/// the pull refreshes `ce` and then walks the host.
#[test]
fn a_monarch_change_reaches_a_pull_of_chars() {
    let mut w = aura_board(WHILE);
    assert_eq!(w.pt(0), (2, 2), "no monarch");
    w.monarch(2);
    assert_eq!(w.chars(0), (true, (2, 2)), "another seat's crown");
    w.monarch(1);
    assert_eq!(w.chars(0), (true, (4, 4)), "the host's controller's crown");
    w.monarch(3);
    assert_eq!(w.chars(0), (true, (2, 2)), "the crown passes on");
}

/// CR 303.4, 704.5m: the walk reads the attach link, so attaching, unattaching
/// and moving the Aura each move the hosts. Attaching stamps the Aura anew and
/// rebuilds; unattaching leaves its entry as it was.
#[test]
fn attaching_and_unattaching_move_the_hosts() {
    let mut w = aura_board(UNLESS);
    w.monarch(3);
    assert_eq!((w.pt(0), w.pt(3)), ((4, 4), (2, 2)));
    w.unattach(1);
    // The entry names its source and condition, not the host: the walk reads
    // the link, so a rebuild would write the bytes `ce` holds. The size moves.
    assert!(!w.rebuilds(), "unattached: the same entry, no host");
    assert_eq!(w.pt(0), (2, 2));
    // Onto the tapper, which the monarch controls: attached, yet no entry.
    w.attach(1, 3);
    assert!(w.rebuilds(), "attached to the monarch's creature");
    assert_eq!((w.pt(0), w.pt(3)), ((2, 2), (2, 2)));
    // And back onto seat 1's host.
    w.attach(1, 0);
    assert!(w.rebuilds(), "moved to another host");
    assert_eq!((w.pt(0), w.pt(3)), ((4, 4), (2, 2)));
}

/// CR 604.7, 400.7: the static goes with its source, and with no host it
/// applies to nothing.
#[test]
fn the_source_leaving_rebuilds_and_the_host_leaving_does_not() {
    let mut w = aura_board(UNLESS);
    assert_eq!((w.entries(), w.pt(0)), (1, (4, 4)));
    w.leave(1);
    assert!(w.rebuilds(), "the Aura left");
    assert_eq!(w.pt(0), (2, 2));

    let mut w = aura_board(UNLESS);
    w.leave(0);
    // As above: no entry names the host, so a rebuild would change nothing.
    assert!(!w.rebuilds(), "the host left: the same entry");
    assert_eq!((w.entries(), w.pt(3)), (1, (2, 2)));
}

/// CR 611.3a: a permanent that is no source enters and leaves beside a
/// condition the walk decides: its source keeps its entry, so nothing is
/// rebuilt. A condition decided at the build may have dropped its entry, so
/// beside one a permanent that was on the battlefield and leaves rebuilds
/// (it may have been the source); one that enters was nowhere before, and
/// does not. Either way the source's size is right.
#[test]
fn a_bystander_moving_rebuilds_only_beside_a_build_time_condition() {
    for (card, build_time) in [
        (TURNER, false),
        (LIFER, false),
        (HISTORIAN, false),
        (SENTRY, true),
        (RAIDER, true),
    ] {
        let mut w = World::new();
        w.setup(4);
        w.create(0, 0, card);
        w.create(2, 2, BYSTANDER);
        let want = w.pt(0);
        w.create(1, 3, TAPPER);
        assert!(!w.rebuilds(), "{card}: a creature enters");
        assert_eq!(w.pt(0), want, "{card}");
        w.leave(3);
        assert_eq!(w.rebuilds(), build_time, "{card}: it leaves");
        assert_eq!(w.pt(0), want, "{card}");
        w.leave(0);
        assert!(w.rebuilds(), "{card}: the source leaves");
        assert_eq!(w.entries(), 0, "{card}");
    }
}

/// An event that reads nothing the condition reads leaves `ce` alone: the
/// pull of `ce` is fresh, and a pull of `chars` does not visit `ce`.
#[test]
fn an_unrelated_event_does_not_rebuild_beside_a_host_monarch_static() {
    for aura in [UNLESS, WHILE] {
        let mut w = aura_board(aura);
        w.monarch(1);
        let want = w.pt(0);
        assert!(
            w.d.fresh_mask() & derive::DYN != 0,
            "the build recorded the condition"
        );
        // Another permanent taps and untaps.
        for kind in [EventKind::Tap, EventKind::Untap] {
            w.turn(3, kind);
            assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: {kind:?}");
            assert_eq!(w.chars(0), (false, want), "{aura}: {kind:?}");
        }
        // The host itself taps: its status is not read either.
        w.turn(0, EventKind::Tap);
        assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: the host taps");
        assert_eq!(w.chars(0), (false, want));
        // Life moves, the monarch's and another seat's.
        for seat in [1, 2] {
            w.em(Event::gain_life(0, seat, 5, 0));
            assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: life gained");
            w.em(Event::lose_life(0, seat, 2, 0));
            assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: life lost");
            assert_eq!(w.chars(0), (false, want));
        }
        // And the condition still follows the crown afterwards.
        w.monarch(2);
        assert!(w.rebuilds(), "{aura}: the crown passes after the noise");
        assert_ne!(w.pt(0), want, "{aura}");
    }
}

/// The sentry in slot 0, the tapper in slot 1, the bystander in slot 2.
fn sentry_board(card: u16) -> World {
    let mut w = World::new();
    w.create(0, 0, card);
    w.create(0, 1, TAPPER);
    w.create(1, 2, BYSTANDER);
    let _ = w.pt(0);
    w
}

/// CR 110.5, 611.3a: `SOURCE_UNTAPPED` reads its own source's tapped status:
/// that source tapping or untapping rebuilds, another permanent's does not,
/// also while the source is tapped and so has no entry to find it by.
#[test]
fn only_its_own_source_tapping_rebuilds_an_untapped_gate() {
    let mut w = sentry_board(SENTRY);
    assert_eq!((w.entries(), w.pt(0)), (1, (3, 3)));
    w.turn(1, EventKind::Tap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "another permanent taps");
    assert_eq!(w.chars(0), (false, (3, 3)));
    w.turn(0, EventKind::Tap);
    assert!(w.rebuilds(), "the source taps");
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)));
    // The source is tapped: the static has no entry now.
    w.turn(1, EventKind::Untap);
    assert_eq!(
        w.pull_ce(),
        (Pull::Fresh, false),
        "another permanent untaps"
    );
    assert_eq!(w.chars(0), (false, (1, 1)));
    w.turn(0, EventKind::Untap);
    assert!(w.rebuilds(), "the source untaps, with no entry to name it");
    assert_eq!((w.entries(), w.pt(0)), (1, (3, 3)));
    // Both in one batch: the source's own change decides.
    w.turn(1, EventKind::Tap);
    w.turn(0, EventKind::Tap);
    assert!(w.rebuilds(), "both tap before the pull");
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)));
}

/// The same when the pull is of `chars` and `ce` has no pull of its own.
#[test]
fn an_untapped_gate_follows_its_source_through_a_pull_of_chars() {
    let mut w = sentry_board(SENTRY);
    w.turn(1, EventKind::Tap);
    assert_eq!(w.chars(0), (false, (3, 3)), "another permanent taps");
    w.turn(0, EventKind::Tap);
    assert_eq!(w.chars(0), (true, (1, 1)), "the source taps");
    w.turn(1, EventKind::Untap);
    assert_eq!(w.chars(0), (false, (1, 1)), "another permanent untaps");
    w.turn(0, EventKind::Untap);
    assert_eq!(w.chars(0), (true, (3, 3)), "the source untaps");
}

/// CR 712.6d, 701.27: the condition is the up face's. A permanent whose other
/// face has the gate is no source until it transforms, and is one after.
#[test]
fn the_up_face_decides_whether_a_permanent_is_a_source() {
    let mut w = sentry_board(TURNCOAT);
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)), "face 0 has no static");
    w.transform(0);
    assert!(w.rebuilds(), "the face with the gate comes up");
    assert_eq!((w.entries(), w.pt(0)), (1, (3, 3)));
    w.turn(1, EventKind::Tap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "another permanent taps");
    w.turn(0, EventKind::Tap);
    assert!(w.rebuilds(), "the transformed source taps");
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)));
    w.turn(0, EventKind::Untap);
    assert!(w.rebuilds(), "the transformed source untaps");
    assert_eq!((w.entries(), w.pt(0)), (1, (3, 3)));
    w.transform(0);
    assert!(w.rebuilds(), "the face with the gate goes down");
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)));
}

/// CR 506.4: `SOURCE_ATTACKING` reads its own source's attacking status.
#[test]
fn only_its_own_source_attacking_rebuilds_an_attacking_gate() {
    let mut w = sentry_board(RAIDER);
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)), "not attacking");
    let other = w.obj(1);
    w.em(Event::new(EventKind::DeclareAttacker, 0)
        .with_a(other)
        .with_b(1));
    assert_eq!(
        w.pull_ce(),
        (Pull::Fresh, false),
        "another creature attacks"
    );
    assert_eq!(w.chars(0), (false, (1, 1)));
    let own = w.obj(0);
    w.em(Event::new(EventKind::DeclareAttacker, 0)
        .with_a(own)
        .with_b(1));
    assert!(w.rebuilds(), "the source attacks");
    assert_eq!((w.entries(), w.pt(0)), (1, (3, 3)));
    w.em(Event::new(EventKind::RemoveFromCombat, 0).with_a(other));
    assert_eq!(
        w.pull_ce(),
        (Pull::Fresh, false),
        "another creature leaves combat"
    );
    w.em(Event::new(EventKind::RemoveFromCombat, 0).with_a(own));
    assert!(w.rebuilds(), "the source leaves combat");
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)));
}

/// A dynamic code nothing classifies keeps the conservative rule: every pull
/// rebuilds while its static is on the battlefield.
#[test]
fn an_unclassified_dynamic_code_rebuilds_at_every_pull() {
    let mut w = sentry_board(ODD);
    assert_eq!((w.entries(), w.pt(0)), (1, (3, 3)), "an unknown code holds");
    assert!(w.rebuilds(), "nothing happened, and it rebuilds");
    w.turn(1, EventKind::Tap);
    assert!(w.rebuilds(), "another permanent taps");
    w.em(Event::gain_life(0, 0, 1, 0));
    assert!(w.rebuilds(), "life moves");
    assert_eq!(w.pt(0), (3, 3));
}

/// #4205 (CR 611.3a, 119.1): the setup of a two-seat game marks all four seats
/// of its store, and no refresh takes the bits of the two with no player. They
/// move no condition, so once the life change is read every pull is fresh.
#[test]
fn a_seat_past_the_games_count_rebuilds_nothing() {
    let mut w = World::new();
    w.setup(2);
    w.create(0, 0, LIFER);
    w.create(1, 1, BYSTANDER);
    for (life, want) in [(0, (3, 3)), (19, (1, 1))] {
        w.em(Event::lose_life(0, 0, life, 0));
        assert!(matches!(w.pull_sba(), Pull::Refreshed { .. }));
        assert_eq!(w.pull_sba(), Pull::Fresh, "{life} life lost");
        assert_eq!(w.chars(0), (false, want), "{life} life lost");
    }
}

/// #4205 (CR 611.3a, 102.1): a turn beginning is read once: the pull after it
/// walks `chars` with the new active seat and each later one is fresh.
#[test]
fn a_turn_change_is_read_once() {
    let mut w = World::new();
    w.setup(2);
    w.create(0, 0, TURNER);
    w.create(1, 1, BYSTANDER);
    for (seat, want) in [(1, (1, 1)), (0, (3, 3)), (1, (1, 1))] {
        w.em(Event::new(EventKind::TurnBegin, 0).with_seat(seat));
        assert_eq!(w.chars(0), (true, want), "seat {seat}'s turn");
        let _ = w.pull_sba();
        assert_eq!(w.pull_sba(), Pull::Fresh, "seat {seat}'s turn");
        assert_eq!(w.chars(0), (false, want), "seat {seat}'s turn");
        // A pass of priority writes `TURN` too, and the turn is the same.
        w.em(Event::new(EventKind::PriorityTo, 0).with_seat(1 - seat));
        assert_eq!(w.chars(0), (false, want), "a pass in seat {seat}'s turn");
    }
}

/// #4235 (CR 611.3a, 500.1): a this-turn tally that moved is read once, and a
/// turn beginning clears it.
#[test]
fn a_turn_tally_is_read_once() {
    let mut w = World::new();
    w.setup(2);
    w.create(0, 0, HISTORIAN);
    w.create(1, 1, BYSTANDER);
    let events = [
        (Event::gain_life(0, 0, 2, 0), (1, 1)),
        (Event::gain_life(0, 0, 1, 0), (3, 3)),
        (Event::gain_life(0, 1, 9, 0), (3, 3)),
        (Event::new(EventKind::TurnBegin, 0).with_seat(1), (1, 1)),
    ];
    for (k, (ev, want)) in events.into_iter().enumerate() {
        w.em(ev);
        assert_eq!(w.chars(0), (true, want), "event {k}");
        let _ = w.pull_sba();
        assert_eq!(w.pull_sba(), Pull::Fresh, "event {k}");
        assert_eq!(w.chars(0), (false, want), "event {k}");
    }
}

/// #4235 (CR 611.3a, 120.3, 508.6): a scope that reads the per-object history
/// flags is walked once after a flag is set, and again when a rollback takes
/// the flag back, though the walk between took the seats' bits.
#[test]
fn a_rolled_back_history_flag_is_read_again() {
    for (card, attack) in [(VETERAN, true), (MEDIC, false)] {
        let mut w = World::new();
        w.setup(2);
        w.create(0, 0, HOST);
        w.create(0, 1, card);
        w.create(1, 2, TAPPER);
        w.create(1, 3, BYSTANDER);
        assert_eq!(w.pt(0), (2, 2), "{card}");
        let h = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
        w.marked = true;
        let o = w.obj(0);
        w.em(if attack {
            Event::new(EventKind::DeclareAttacker, 0)
                .with_a(o)
                .with_b(1)
        } else {
            let from = w.obj(2);
            Event::new(EventKind::DamageDealt, 0)
                .with_a(from)
                .with_b(o)
                .with_c(1)
        });
        assert_eq!(w.pt(0), (4, 4), "{card}: the flag is set");
        let _ = w.pull_sba();
        assert_eq!(w.chars(0), (false, (4, 4)), "{card}: read once");
        w.marked = false;
        rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), h, &mut [], &[]).expect("rollback");
        assert_eq!(w.pt(0), (2, 2), "{card}: the flag is gone again");
    }
}

/// Both kinds on one board: each rebuilds for its own reads only.
#[test]
fn each_condition_on_a_shared_board_answers_for_its_own_reads() {
    let mut w = aura_board(UNLESS);
    w.create(2, 4, SENTRY);
    let _ = w.pt(0);
    assert_eq!((w.pt(0), w.pt(4)), ((4, 4), (3, 3)));
    w.turn(3, EventKind::Tap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "the tapper taps");
    w.turn(0, EventKind::Tap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "the host taps");
    w.turn(1, EventKind::Tap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "the Aura taps");
    w.turn(4, EventKind::Tap);
    assert!(w.rebuilds(), "the sentry taps");
    assert_eq!((w.pt(0), w.pt(4)), ((4, 4), (1, 1)));
    w.monarch(1);
    assert!(w.rebuilds(), "the host's controller takes the crown");
    assert_eq!((w.pt(0), w.pt(4)), ((2, 2), (1, 1)));
}

/// The rows that link an exiled card to its source.
#[path = "dynamic_quiet/linked.rs"]
mod linked;

/// Changes on the stack alone.
#[path = "dynamic_quiet/stack.rs"]
mod stack;

/// Sources whose condition is false and that leave, turn or are replaced.
#[path = "dynamic_quiet/source_left.rs"]
mod source_left;

/// The random walk against a rebuild from zero.
#[path = "dynamic_quiet/walk.rs"]
mod walk;

/// What a condition or a count reads, one zone at a time.
#[path = "dynamic_quiet/zones.rs"]
mod zones;
