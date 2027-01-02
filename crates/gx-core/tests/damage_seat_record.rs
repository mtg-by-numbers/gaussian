//! A per-source combat damage record for the current turn (D-M1S-1): the
//! settlement of a combat `DamageDealt` row whose recipient is a seat writes
//! one per-turn link row (`gx_core::marks::link::DAMAGE_SEAT`) holding the
//! seat mask this source dealt combat damage to, and a later turn's sweep
//! frees it (CR 510.2, 120.3a). Beside it the mark of the players who put counters on an object
//! this turn (`link::COUNTERS_PUT`, CR 122.6). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::exec;
use gx_core::marks::{damage_seats, link, link_value};
use gx_core::replace::ReplError;
use gx_state::event::emit::open_mark_logged;
use gx_state::event::{Event, EventKind as K, rollback};
use gx_state::journal::{FullLog, FullLogError, FullMark, MarkHandle, Undo};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

/// The card id of [`Faces`]' one creature face.
const FIGHTER: u16 = 1;

/// A program whose one face is a creature (02-signature `types` bit 3).
struct Faces;

impl Program for Faces {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn rare(&self) -> u32 {
        gx_prog::rare::COUNTERS_PUT
    }
}

/// Keeps every emitted row.
struct Rows {
    rows: [Event; 64],
    n: usize,
}

impl FullLog for Rows {
    fn append(&mut self, ev: &Event) {
        if let Some(r) = self.rows.get_mut(self.n) {
            *r = *ev;
        }
        self.n += 1;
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

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Rows,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Rows {
                rows: [Event::ZERO; 64],
                n: 0,
            },
            next: 0,
        }
    }

    /// Card `card` onto the battlefield under `owner`.
    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(u32::from(card) | (owner as u32) << 24);
        let mut quiet = Rows {
            rows: [Event::ZERO; 64],
            n: 0,
        };
        gx_state::event::emit::<gx_state::journal::NoJournal, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut quiet,
            &ev,
            &[],
        )
        .unwrap()
    }

    /// One `act` call over `rows`; returns the rows it emitted.
    fn act(&mut self, rows: &[Event]) -> u32 {
        let mut pcx = PullCx::new(&Faces, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<gx_state::journal::NoJournal, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .expect("act");
        assert_eq!(armed.disarm(), 0, "act allocated");
        match r {
            act::Acted::Done { emitted, .. } => u32::from(emitted),
            other => panic!("{other:?}"),
        }
    }

    /// One `act` call over `rows` under an open `Undo` mark.
    fn act_undo(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&Faces, &mut *self.x);
        let armed = gx_alloc::check::arm();
        act::act::<Undo, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .expect("act");
        assert_eq!(armed.disarm(), 0, "act allocated under a mark");
    }

    /// Rolls the store back to mark `h`.
    fn rollback_to(&mut self, h: MarkHandle) {
        let mut keeps = [Event::ZERO; 16];
        rollback::<Undo, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, h, &mut keeps, &[])
            .expect("rollback");
    }

    /// The seat mask the record names for `source`.
    fn mask(&mut self, source: u32) -> u16 {
        damage_seats(&mut *self.g, source)
    }

    /// The live `DAMAGE_SEAT` rows in the links pool, as (row, owner, value).
    fn rows(&self) -> Vec<(usize, u32, u16)> {
        (0..self.g.links.len())
            .filter(|&i| self.g.links_free[i / 32] & (1 << (i % 32)) == 0)
            .filter_map(|i| {
                let r = self.g.links[i];
                (r.link == link::DAMAGE_SEAT).then_some((i, r.owner, r.value))
            })
            .collect()
    }
}

/// A combat `DamageDealt` row from a creature to a seat settles into one
/// per-turn link row naming that seat (CR 510.2, 120.3a; D-M1S-1).
#[test]
fn combat_damage_to_a_seat_sets_its_bit() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    assert_eq!(t.mask(src.to_u32()), 0, "no record before the damage");
    t.act(&[exec::damage(src.to_u32(), 1, 2, true)]);
    assert_eq!(t.g.seats[1].life, 18, "the damage is dealt");
    assert_eq!(t.mask(src.to_u32()), 0b10);
    assert_eq!(t.rows(), vec![(0, src.to_u32(), 0b10)]);
}

/// The record is per source and accumulates: damage to a second seat joins
/// the same row instead of allocating another (the pool holds one row per
/// owner and link).
#[test]
fn a_second_recipient_accumulates_in_one_row() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    t.act(&[exec::damage(src.to_u32(), 1, 2, true)]);
    t.act(&[exec::damage(src.to_u32(), 0, 1, true)]);
    assert_eq!((t.g.seats[0].life, t.g.seats[1].life), (19, 18));
    assert_eq!(t.mask(src.to_u32()), 0b11);
    assert_eq!(t.rows(), vec![(0, src.to_u32(), 0b11)], "one row");
}

/// CR 510.2: one source's damage to two seats in one batch is one event, and the record
/// names both. Each row once read the mask before the batch, so the last one won.
#[test]
fn two_recipients_in_one_batch_are_both_recorded() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0).to_u32();
    t.act(&[exec::damage(src, 1, 2, true), exec::damage(src, 0, 1, true)]);
    assert_eq!((t.g.seats[1].life, t.g.seats[0].life), (18, 19));
    assert_eq!(t.rows(), vec![(0, src, 0b11)]);
}

/// #6576: the record takes no row of the batch's replacement staging. 192 sources deal damage to
/// one seat at once, two rows each and no more: with one-row life gains the batch fills the
/// staging to its last row, and one gain more is a counted stall.
#[test]
fn a_large_attack_needs_two_staged_rows_for_each_source() {
    const SOURCES: usize = 192;
    let gains = gx_core::replace::MAX_ROWS - 2 * SOURCES;
    for (gains, fits) in [(gains, true), (gains + 1, false)] {
        let mut t = Game::new();
        let mut rows: Vec<Event> = (0..SOURCES)
            .map(|_| exec::damage(t.bf(FIGHTER, 0).to_u32(), 1, 1, true))
            .collect();
        rows.extend((0..gains).map(|_| Event::gain_life(0, 0, 1, 0)));
        let mut pcx = PullCx::new(&Faces, &mut *t.x);
        let done = act::act::<gx_state::journal::NoJournal, dyn FullLog, St>(
            &mut t.g,
            &mut t.d,
            &mut t.log,
            &mut pcx,
            &rows,
            &[],
            &[],
        );
        if !fits {
            assert!(matches!(done, Err(act::ActError::Replace(ReplError::Staging))), "{done:?}");
            continue;
        }
        assert!(matches!(done, Ok(act::Acted::Done { .. })), "{done:?}");
        assert_eq!(t.g.seats[1].life, 20 - SOURCES as i32, "every one is dealt");
        assert_eq!(t.rows().len(), SOURCES, "every one is recorded");
    }
}

/// Only combat damage writes the record: a row with `flags` bit 0 clear is
/// still dealt (CR 120.3a, 120.4b) but names no turn's combat, and a
/// zero-amount combat row is not dealt at all (CR 120.8).
#[test]
fn non_combat_and_zero_damage_write_nothing() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    t.act(&[exec::damage(src.to_u32(), 1, 2, false)]);
    assert_eq!(t.g.seats[1].life, 18, "non-combat damage is dealt");
    assert_eq!(t.mask(src.to_u32()), 0, "non-combat: no combat record");
    t.act(&[exec::damage(src.to_u32(), 1, 0, true)]);
    assert_eq!(t.g.seats[1].life, 18, "zero damage is not dealt");
    assert_eq!(t.mask(src.to_u32()), 0);
    assert!(t.rows().is_empty());
}

/// The record is an ordinary link row: `LinkClear` frees it, and a rolled
/// back batch leaves the mask exactly as it was (03 "Undo marks").
#[test]
fn link_clear_and_rollback_undo_the_record() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    t.act(&[exec::damage(src.to_u32(), 1, 2, true)]);
    let row = t.rows()[0].0;
    let mut quiet = Rows {
        rows: [Event::ZERO; 64],
        n: 0,
    };
    gx_state::event::emit::<gx_state::journal::NoJournal, dyn FullLog, St>(
        &mut t.g,
        &mut t.d,
        &mut quiet,
        &Event::new(K::LinkClear, 0).with_c(row as u32),
        &[],
    )
    .expect("LinkClear");
    assert_eq!(t.mask(src.to_u32()), 0, "the row is freed");
    assert!(t.rows().is_empty());

    // A batch that is rolled back leaves no trace: the mark's undo records
    // restore the pool's free word and the row's prior bytes.
    let h = open_mark_logged::<Undo, dyn FullLog, St>(&mut t.g, &mut t.log).expect("mark");
    t.act_undo(&[exec::damage(src.to_u32(), 1, 2, true)]);
    assert_eq!(t.mask(src.to_u32()), 0b10, "the marked batch wrote it");
    t.rollback_to(h);
    assert_eq!(
        t.mask(src.to_u32()),
        0,
        "the rolled back batch wrote nothing"
    );
    assert!(t.rows().is_empty());
}

/// `seat` puts one counter of `kind` on `obj`.
fn put(obj: u32, seat: u8, kind: u8) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(obj)
        .with_seat(seat)
        .with_c(u32::from(kind) | 1 << 8)
}

/// CR 122.6: the mark holds every player who put a counter on the object, and apart from them those
/// who put a +1/+1 counter, two rows of one batch as well; a removal leaves it, and a batch that is
/// rolled back leaves no trace of itself.
#[test]
fn the_players_who_put_counters_are_marked_and_undone() {
    let mut t = Game::new();
    let obj = t.bf(FIGHTER, 0).to_u32();
    t.act(&[put(obj, 1, counter::SHIELD), put(obj, 0, counter::PLUS_ONE)]);
    assert_eq!(link_value(&mut *t.g, obj, link::COUNTERS_PUT), 0b01_0000_0011);
    let off = Event::new(K::RemoveCounters, 0)
        .with_a(obj)
        .with_c(u32::from(counter::PLUS_ONE) | 1 << 8);
    t.act(&[off]);
    assert_eq!(link_value(&mut *t.g, obj, link::COUNTERS_PUT), 0b01_0000_0011, "it was put");

    let h = open_mark_logged::<Undo, dyn FullLog, St>(&mut t.g, &mut t.log).expect("mark");
    t.act_undo(&[put(obj, 1, counter::PLUS_ONE)]);
    assert_eq!(link_value(&mut *t.g, obj, link::COUNTERS_PUT), 0b11_0000_0011);
    t.rollback_to(h);
    assert_eq!(link_value(&mut *t.g, obj, link::COUNTERS_PUT), 0b01_0000_0011);
}

/// [`Faces`], and a card that asks for the first time counters are put on a permanent.
struct AsksFirst;

impl Program for AsksFirst {
    fn face(&self, card: u16, face: u8) -> Face {
        Faces.face(card, face)
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn rare(&self) -> u32 {
        gx_prog::rare::FIRST_COUNTER
    }
}

/// CR 603.2: with no room in the link table for what is noted of a permanent, the action is refused and taken
/// back whole; no first time is lost in silence.
#[test]
fn a_full_link_table_refuses_the_note_of_a_first_counter() {
    use gx_core::marks::done;
    let mut t = Game::new();
    let obj = t.bf(FIGHTER, 0).to_u32();
    let other = t.bf(FIGHTER, 0).to_u32();
    let kept = (t.g.links, t.g.links_free);
    for (i, r) in t.g.links.iter_mut().enumerate() {
        // Rows of a live permanent: none may be taken for another's.
        (r.owner, r.link, r.value) = (other, link::ATTACKS_TURN, i as u16);
    }
    t.g.links_free.fill(0);
    let go = |t: &mut Game| {
        let mut pcx = PullCx::new(&AsksFirst, &mut *t.x);
        let rows = [put(obj, 0, counter::PLUS_ONE)];
        act::act::<Undo, dyn FullLog, St>(
            &mut t.g, &mut t.d, &mut t.log, &mut pcx, &rows, &[], &[],
        )
        .is_ok()
    };
    let h = open_mark_logged::<Undo, dyn FullLog, St>(&mut t.g, &mut t.log).expect("mark");
    let before = t.g.slots;
    assert!(!go(&mut t), "refused");
    t.rollback_to(h);
    assert!(t.g.slots == before, "nothing stays of it");
    (t.g.links, t.g.links_free) = kept;
    let _open = open_mark_logged::<Undo, dyn FullLog, St>(&mut t.g, &mut t.log).expect("mark");
    assert!(go(&mut t));
    assert!(done::has(&mut *t.g, obj, done::GOT_PLUS_ONE));
    assert!(done::has(&mut *t.g, obj, done::GOT_COUNTER));
    assert!(!done::has(&mut *t.g, obj, done::GOT_CHARGE));
}

/// A program none of whose filters asks who was dealt combat damage by what.
struct NeverAsks;

impl Program for NeverAsks {
    fn face(&self, card: u16, face: u8) -> Face {
        Faces.face(card, face)
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn reads_combat_seats(&self) -> bool {
        false
    }
}

/// CR 510.2: a hit of a player is noted only for a program that asks, so that a link table without
/// room takes no damage away from one that does not; for one that asks it is refused whole.
#[test]
fn a_full_link_table_stops_combat_damage_only_where_a_card_asks() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0).to_u32();
    let other = t.bf(FIGHTER, 0).to_u32();
    for (i, r) in t.g.links.iter_mut().enumerate() {
        (r.owner, r.link, r.value) = (other, link::ATTACKS_TURN, i as u16);
    }
    t.g.links_free.fill(0);
    let go = |t: &mut Game, prog: &dyn Program| {
        let mut pcx = PullCx::new(prog, &mut *t.x);
        let rows = [exec::damage(src, 1, 2, true)];
        act::act::<Undo, dyn FullLog, St>(&mut t.g, &mut t.d, &mut t.log, &mut pcx, &rows, &[], &[])
            .is_ok()
    };
    let h = open_mark_logged::<Undo, dyn FullLog, St>(&mut t.g, &mut t.log).expect("mark");
    assert!(!go(&mut t, &Faces), "no room for the record it asks for");
    t.rollback_to(h);
    let h = open_mark_logged::<Undo, dyn FullLog, St>(&mut t.g, &mut t.log).expect("mark");
    assert!(go(&mut t, &NeverAsks));
    assert_eq!((t.g.seats[1].life, t.rows().len()), (18, 0));
    t.rollback_to(h);
    assert_eq!(t.g.seats[1].life, 20, "taken back");
}
