//! Replay loss under undo marks (CR 733.1, 734.1: a rolled-back probe leaves
//! no trace; docs/hld/03-events-journal.md "Invariants and verify";
//! docs/hld/12-state-blob.md "Replication").
//!
//! A probe under an undo mark that overflows a `Record` buffer sets its loss
//! marker; restoring to that mark drops the probe's rows and words and clears
//! the loss so later replays still succeed. A loss committed before the mark
//! survives the restore.

gx_alloc::install!();

use gx_alloc::check;
use gx_log::log::SCOPE;
use gx_log::replay::{Record, ReplayError, TAPE_WORDS, replay};
use gx_state::event::{Event, EventKind, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::{FullLog, NoJournal, StagedLog};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos};

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn allocs_in(f: impl FnOnce()) -> u64 {
    let before = check::counters(SCOPE).0;
    f();
    check::counters(SCOPE).0 - before
}

const N: usize = 4;

/// Seat 0's and seat 1's libraries hold 20 cards each.
fn start() -> n4::Store {
    let mut st = n4::Store::EMPTY;
    for i in 0..40u16 {
        let seat = (i / 20) as usize;
        st.create(i, 1000 + i, 0, seat as u8, zone::library(seat), Pos::Bottom)
            .unwrap();
    }
    st
}

/// Plays a short game on `live` through `emit` and records it.
fn record(live: &mut n4::Store) -> Record<n4::Store> {
    let mut rec = Record::new(*live);
    let mut d = n4::Derived::ZERO;
    let mut rng = Rng::new(Xoshiro256::from_seed(0x5eed));
    let mut go = |live: &mut n4::Store, rec: &mut Record<n4::Store>, e: Event| {
        let fold = if e.event_kind() == Some(EventKind::Chance) {
            e.with_flags(SourceFlag::Tape as u8)
        } else {
            e
        };
        emit::<NoJournal, (), n4::Store>(live, &mut d, &mut (), &fold, &[]).unwrap();
        rec.record(&e);
    };
    for _ in 0..3u16 {
        let turn = next_batch(live).unwrap();
        let seat = (turn % 2) as u8;
        rec.push_action(0x100 | turn as u32).unwrap();
        let top = live.zone_slots(zone::library(seat as usize))[0];
        let obj = live.obj(top).unwrap().to_u32();
        go(live, &mut rec, Event::draw(turn, seat, obj));
        let v = rng.chance(Purpose::Coin, 2).unwrap();
        go(
            live,
            &mut rec,
            Event::chance(turn, Purpose::Coin, 2, v, SourceFlag::Rng),
        );
        let hand = live.zone_slots(zone::hand(seat as usize))[0];
        let obj = live.obj(hand).unwrap();
        let to = zone::battlefield(N);
        go(
            live,
            &mut rec,
            Event::zone_move(
                turn,
                obj.to_u32(),
                zone::pack_dest(to, Pos::Bottom),
                Cause::Play,
            ),
        );
    }
    rec
}

fn on_big_stack(f: fn()) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// CR 733.1, 734.1: staging 40,000 words under a mark overflows the body
/// buffer and marks the record lost, but restoring to that mark clears the
/// loss without allocating and replay returns the same hash as before.
#[test]
fn stage_overflow_under_mark_clears_on_restore() {
    gx_alloc::alone!();
    let _s = serial();
    on_big_stack(stage_overflow_under_mark_clears_on_restore_body);
}

fn stage_overflow_under_mark_clears_on_restore_body() {
    let words = vec![0u16; 40_000];
    let armed = check::arm();
    let mut live = start();
    let mut rec = record(&mut live);
    assert!(!rec.is_lost());
    let before = replay(&rec).expect("replay before probe");

    let ev = Event::new(EventKind::DelayedAdd, 0);
    let mark = FullLog::mark(&rec);
    StagedLog::stage(&mut rec, &ev, &words);
    assert!(rec.is_lost());
    assert_eq!(replay(&rec).err(), Some(ReplayError::RecordFull));
    assert_eq!(allocs_in(|| FullLog::restore(&mut rec, mark).unwrap()), 0);
    assert!(!rec.is_lost());
    let after = replay(&rec).expect("replay after restore");
    assert_eq!(after.hash, before.hash);
    assert_eq!(after.events, before.events);
    assert!(after.store == live);

    // A probe that appends the overflowing row and overflows again still
    // clears completely when rolled back to the mark.
    let mark = FullLog::mark(&rec);
    StagedLog::stage(&mut rec, &ev, &words);
    FullLog::append(&mut rec, &ev);
    StagedLog::stage(&mut rec, &ev, &words);
    assert!(rec.is_lost());
    assert_eq!(allocs_in(|| FullLog::restore(&mut rec, mark).unwrap()), 0);
    assert!(!rec.is_lost());
    let after_probe = replay(&rec).expect("replay after appended probe restore");
    assert_eq!(after_probe.hash, before.hash);
    assert_eq!(after_probe.events, before.events);
    assert!(after_probe.store == live);

    drop(rec);
    assert_eq!(armed.disarm(), 0);
    drop(words);
}

/// CR 733.1, 734.1: when a loss happened before the mark was taken, rolling
/// back a later probe to that mark does not erase the earlier loss (even if
/// the probe also overflows).
#[test]
fn loss_before_mark_stays_lost_across_restore() {
    gx_alloc::alone!();
    let _s = serial();
    on_big_stack(loss_before_mark_stays_lost_across_restore_body);
}

fn loss_before_mark_stays_lost_across_restore_body() {
    let words = vec![0u16; 40_000];
    let armed = check::arm();
    let mut live = start();
    let mut rec = record(&mut live);
    let ev = Event::new(EventKind::DelayedAdd, 0);

    // Loss committed before the mark.
    StagedLog::stage(&mut rec, &ev, &words);
    FullLog::append(&mut rec, &ev);
    assert!(rec.is_lost());

    let mark = FullLog::mark(&rec);
    // Probe under the mark, including a second overflow that must not
    // overwrite the earlier loss position.
    StagedLog::stage(&mut rec, &ev, &words);
    FullLog::append(&mut rec, &ev);
    assert_eq!(allocs_in(|| FullLog::restore(&mut rec, mark).unwrap()), 0);
    assert!(rec.is_lost());
    assert_eq!(replay(&rec).err(), Some(ReplayError::RecordFull));

    drop(rec);
    assert_eq!(armed.disarm(), 0);
    drop(words);
}

/// CR 733.1, 734.1: a `Chance` row whose tape push overflows under a mark
/// clears on restore and replays identically to before the probe.
#[test]
fn chance_tape_overflow_under_mark_clears_on_restore() {
    gx_alloc::alone!();
    let _s = serial();
    on_big_stack(chance_tape_overflow_under_mark_clears_on_restore_body);
}

fn chance_tape_overflow_under_mark_clears_on_restore_body() {
    let armed = check::arm();
    let mut live = start();
    let mut rec = record(&mut live);
    assert!(!rec.is_lost());
    let before = replay(&rec).expect("replay before chance probe");

    let coin = Event::chance(0, Purpose::Coin, 2, 1, SourceFlag::Tape);
    let outer = FullLog::mark(&rec);

    // Fill the tape buffer up to the last complete 3-word Chance entry so the
    // very next Chance row overflows under the inner mark.
    let fits = (TAPE_WORDS - rec.tape().len()) / 3;
    for _ in 0..fits {
        FullLog::append(&mut rec, &coin);
    }
    assert!(!rec.is_lost());

    let inner = FullLog::mark(&rec);
    FullLog::append(&mut rec, &coin);
    assert!(rec.is_lost());
    assert_eq!(replay(&rec).err(), Some(ReplayError::RecordFull));
    assert_eq!(allocs_in(|| FullLog::restore(&mut rec, inner).unwrap()), 0);
    assert!(!rec.is_lost());

    // Overflow once more and roll all the way back to the outer mark.
    FullLog::append(&mut rec, &coin);
    assert!(rec.is_lost());
    assert_eq!(allocs_in(|| FullLog::restore(&mut rec, outer).unwrap()), 0);
    assert!(!rec.is_lost());
    let after = replay(&rec).expect("replay after outer restore");
    assert_eq!(after.hash, before.hash);
    assert_eq!(after.events, before.events);
    assert!(after.store == live);

    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// An empty-library `Shuffle` writes two tape words, so a tape of
/// `TAPE_WORDS` words holds `TAPE_WORDS / 2` of them: the entry stamp table
/// must not mark the record lost while the word buffer is only two-thirds full.
#[test]
fn empty_shuffles_fill_the_tape_before_the_stamps_run_out() {
    gx_alloc::alone!();
    let _s = serial();
    on_big_stack(empty_shuffles_fill_the_tape_body);
}

fn empty_shuffles_fill_the_tape_body() {
    let mut live = start();
    let mut rec = record(&mut live);
    let sh = Event::shuffle(0, 0, 0, SourceFlag::Tape);
    let fits = (TAPE_WORDS - rec.tape().len()) / 2;
    for _ in 0..fits {
        rec.record_with(&sh, &[])
            .expect("an entry that fits the words fits the stamps");
    }
    assert!(!rec.is_lost());
    assert!(rec.record_with(&sh, &[]).is_err());
    assert!(rec.is_lost());
}
