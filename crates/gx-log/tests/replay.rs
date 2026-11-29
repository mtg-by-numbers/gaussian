//! Replay: a recorded start, actions, random results and `Full` journal,
//! re-applied to a copy of the start, give the same chain hash and the same
//! final store (docs/hld/03-events-journal.md "Invariants and verify";
//! docs/hld/12-state-blob.md "Replication").

gx_alloc::install!();

use gx_alloc::check;
use gx_log::log::{SCOPE, chain};
use gx_log::replay::{Record, ReplayError, replay, verify};
use gx_state::event::{Event, Purpose, SourceFlag};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::store::{n4, n8};
use gx_state::zone::{self, Cause, Pos};

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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

/// Plays a short game on `live` and records it: draws, coin flips from a
/// live generator, plays, a destroy, mills, a cease; `tweak` edits one event
/// before it is logged (identity for the honest recording).
fn record(live: &mut n4::Store, tweak: impl Fn(u32, Event) -> Event) -> Record<n4::Store> {
    let mut rec = Record::new(*live);
    let mut rng = Rng::new(Xoshiro256::from_seed(0x5eed));
    let mut k = 0u32;
    let mut log = |rec: &mut Record<n4::Store>, e: Event| {
        rec.record(&tweak(k, e));
        k += 1;
    };
    for turn in 0..6u16 {
        let seat = (turn % 2) as u8;
        rec.push_action(0x100 | turn as u32);
        // Draw.
        live.draw(seat as usize).unwrap();
        log(&mut rec, Event::draw(turn, seat, 0));
        // A coin flip, recorded as a random result.
        let v = rng.chance(Purpose::Coin, 2).unwrap();
        rec.push_chance(Purpose::Coin, 2, v).unwrap();
        log(
            &mut rec,
            Event::chance(turn, Purpose::Coin, 2, v, SourceFlag::Rng),
        );
        // Play the hand's first card.
        let hand = live.zone_slots(zone::hand(seat as usize))[0];
        let obj = live.obj(hand).unwrap();
        let to = zone::battlefield(N);
        live.zone_move(
            hand,
            zone::hand(seat as usize),
            to,
            Pos::Bottom,
            Cause::Play,
        )
        .unwrap();
        log(
            &mut rec,
            Event::zone_move(
                turn,
                obj.to_u32(),
                zone::pack_dest(to, Pos::Bottom),
                Cause::Play,
            ),
        );
        // Mill one onto the top of the graveyard.
        let top = live.zone_slots(zone::library(seat as usize))[0];
        let obj = live.obj(top).unwrap();
        let gy = zone::graveyard(seat as usize);
        live.zone_move(top, zone::library(seat as usize), gy, Pos::Top, Cause::Mill)
            .unwrap();
        log(
            &mut rec,
            Event::zone_move(
                turn,
                obj.to_u32(),
                zone::pack_dest(gy, Pos::Top),
                Cause::Mill,
            ),
        );
    }
    // Destroy one permanent, cease another.
    let bf = live.zone_slots(zone::battlefield(N));
    let (a, b) = (bf[0], bf[1]);
    let oa = live.obj(a).unwrap();
    let owner = live.slots[a as usize].owner() as usize;
    live.zone_move(
        a,
        zone::battlefield(N),
        zone::graveyard(owner),
        Pos::FromTop(1),
        Cause::Destroy,
    )
    .unwrap();
    log(
        &mut rec,
        Event::zone_move(
            9,
            oa.to_u32(),
            zone::pack_dest(zone::graveyard(owner), Pos::FromTop(1)),
            Cause::Destroy,
        ),
    );
    let ob = live.obj(b).unwrap();
    live.zone_move(b, zone::battlefield(N), zone::NONE, Pos::Top, Cause::Cease)
        .unwrap();
    log(
        &mut rec,
        Event::zone_move(
            9,
            ob.to_u32(),
            zone::pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        ),
    );
    rec
}

fn honest(_: u32, e: Event) -> Event {
    e
}

#[test]
fn move_encoding_round_trips() {
    for pos in [Pos::Top, Pos::Bottom, Pos::FromTop(1), Pos::FromTop(300)] {
        assert_eq!(zone::unpack_dest(zone::pack_dest(17, pos)), (17, pos));
    }
    assert_eq!(zone::pack_dest(zone::NONE, Pos::Bottom), 0xFF_FFFF);
}

/// Record N events, replay them on a copy of the start: same hash, same store.
#[test]
fn replay_gives_the_same_hash_and_store() {
    let _s = serial();
    let armed = check::arm();
    let mut live = start();
    let rec = record(&mut live, honest);
    assert_eq!(rec.log.len(), 26);
    assert_eq!(rec.actions().len(), 6);
    assert_eq!(rec.tape().len(), 18);
    assert!(live != rec.start);

    // Replay allocates nothing in any scope.
    let before = check::counters(SCOPE);
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(check::counters(SCOPE), before);
    assert_eq!(r.events, 26);
    assert_eq!(r.hash, rec.log.hash());
    assert_eq!(r.hash, chain(rec.log.rows()));
    assert!(r.store == live);

    // Twice, and from a second recording of the same game: identical.
    let again = replay(&rec).unwrap();
    assert_eq!(again.hash, r.hash);
    assert!(again.store == r.store);
    let mut live2 = start();
    let rec2 = record(&mut live2, honest);
    assert_eq!(rec2.log.hash(), rec.log.hash());
    assert_eq!(rec2.tape(), rec.tape());
    drop((rec, rec2));
    assert_eq!(armed.disarm(), 0);
}

/// A changed row changes the hash, even one that changes no store byte (a
/// `Draw` row's unused `b`).
#[test]
fn a_changed_row_changes_the_hash() {
    let _s = serial();
    let mut live = start();
    let rec = record(&mut live, honest);
    let mut live2 = start();
    let rec2 = record(
        &mut live2,
        |k, e| if k == 4 { e.with_b(e.b ^ 1 << 20) } else { e },
    );
    assert_ne!(rec2.log.hash(), rec.log.hash());
    let r2 = verify(&rec2, &live).unwrap();
    assert_eq!(r2.hash, rec2.log.hash());

    // A different batch id changes the hash too.
    let mut live3 = start();
    let rec3 = record(&mut live3, |k, e| {
        if k == 20 { Event { batch: 99, ..e } } else { e }
    });
    assert_ne!(rec3.log.hash(), rec.log.hash());
}

/// A logged coin that the tape disagrees with stops the replay at that event.
#[test]
fn chance_must_match_the_tape() {
    let _s = serial();
    let mut live = start();
    let rec = record(&mut live, |k, e| if k == 1 { e.with_b(e.b ^ 1) } else { e });
    match replay(&rec) {
        Err(ReplayError::ChanceValue { index: 1, .. }) => {}
        other => panic!("{:?}", other.err()),
    }
}

/// Random results left over, or missing, are divergences, never a seed fallback.
#[test]
fn tape_must_be_used_exactly() {
    let _s = serial();
    let mut live = start();
    let mut rec = record(&mut live, honest);
    rec.push_chance(Purpose::Die, 6, 3).unwrap();
    assert_eq!(replay(&rec).err(), Some(ReplayError::TapeLeft { draws: 6 }));

    let mut short = Record::new(start());
    short.record(&Event::chance(0, Purpose::Coin, 2, 0, SourceFlag::Tape));
    assert!(matches!(
        replay(&short).err(),
        Some(ReplayError::Chance {
            index: 0,
            err: ChanceError::Exhausted { .. }
        })
    ));
}

/// A stale object reference and a kind replay does not fold yet both stop it.
#[test]
fn stale_reference_and_unsupported_kind() {
    let _s = serial();
    let st = start();
    let obj = st.obj(0).unwrap();
    let mut rec = Record::new(st);
    let to = zone::hand(0);
    rec.record(&Event::zone_move(
        0,
        obj.to_u32(),
        zone::pack_dest(to, Pos::Top),
        Cause::Effect,
    ));
    rec.record(&Event::zone_move(
        0,
        obj.to_u32(),
        zone::pack_dest(to, Pos::Top),
        Cause::Effect,
    ));
    assert_eq!(replay(&rec).err(), Some(ReplayError::BadRow { index: 1 }));

    let mut rec = Record::new(start());
    rec.record(&Event::tap(0, obj.to_u32()));
    assert!(matches!(
        replay(&rec).err(),
        Some(ReplayError::Unsupported { index: 0, .. })
    ));
}

/// The eight-seat layout replays the same way.
#[test]
fn eight_seats() {
    let _s = serial();
    let mut st = n8::Store::EMPTY;
    for i in 0..8u16 {
        st.create(i, 1, 0, 7, zone::library(7), Pos::Bottom)
            .unwrap();
    }
    let mut rec = Record::new(st);
    for _ in 0..3 {
        st.draw(7).unwrap();
        rec.record(&Event::draw(0, 7, 0));
    }
    let r = verify(&rec, &st).unwrap();
    assert_eq!(st.zone_slots(zone::hand(7)).len(), 3);
    assert_eq!(r.events, 3);
}
