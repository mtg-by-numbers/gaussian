//! #439: a `Record` moves its start to a checkpoint (its replayed store),
//! drops what it recorded before it, and keeps the log's tail and chain
//! hash, so a long game's record can be trimmed and still replays (03
//! "`Full` journal ring", 12 "Invariants and verify").

gx_alloc::install!();

use gx_log::log::RING_ROWS;
use gx_log::replay::{BODY_WORDS, Record, ReplayError, STAGED_VERSION, replay, verify};
use gx_state::event::emit::frame_bytes;
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::{Full, FullLog, FullMark, StagedLog};
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Rec = Record<St>;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn big(f: fn()) {
    let _s = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// Four seats, 60 cards in seat 0's library.
fn start() -> St {
    let mut st = St::EMPTY;
    st.header.seat_fields[0] = 4;
    for i in 0..60u16 {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .expect("create");
    }
    st
}

/// A short invented game: the live store and its `derived`.
struct Game {
    g: Box<St>,
    d: Box<n4::Derived>,
}

impl Game {
    fn new() -> Self {
        Self {
            g: Box::new(start()),
            d: Box::new(n4::Derived::ZERO),
        }
    }

    /// Row `i` of the game into `rec`, in a cycle of five: a draw, a
    /// recorded coin, a life gain, a frame pushed with a staged body and its
    /// pop. With `quiet` only life rows (no draw, tape or staged word), for
    /// a game longer than the ring. An action is pushed after each coin.
    fn row(&mut self, rec: &mut Rec, i: usize, quiet: bool) {
        let ev = if quiet {
            let b = next_batch(&mut *self.g).expect("batch");
            Event::gain_life(b, (i % 4) as u8, 1, 0)
        } else {
            match i % 5 {
                0 => {
                    let b = next_batch(&mut *self.g).expect("batch");
                    let top = self.g.zone_slots(zone::library(0))[0];
                    Event::draw(b, 0, self.g.obj(top).expect("obj").to_u32())
                }
                1 => {
                    let b = next_batch(&mut *self.g).expect("batch");
                    Event::chance(b, Purpose::Coin, 2, (i % 2) as u32, SourceFlag::Tape)
                }
                2 => {
                    let b = next_batch(&mut *self.g).expect("batch");
                    Event::gain_life(b, 1, 2, 0)
                }
                3 => Event::new(K::FramePush, 0)
                    .with_a(0)
                    .with_c(frame_bytes(1, 16, 0)),
                _ => Event::new(K::FramePop, 0),
            }
        };
        let body = [i as u16, 1, 2, 3];
        emit::<Full, Rec, St>(&mut self.g, &mut self.d, rec, &ev, &body).expect("emit");
        if !quiet && i % 5 == 1 {
            rec.push_action(i as u32).expect("action");
        }
    }
}

/// `n` rows from row `from` of a game into `rec`.
fn play(game: &mut Game, rec: &mut Rec, from: usize, n: usize, quiet: bool) {
    for i in from..from + n {
        game.row(rec, i, quiet);
    }
}

/// (a), (b): 40 rows, a checkpoint, 40 more replay to the store and hash of
/// the same 80 rows recorded with no checkpoint; after the checkpoint the
/// buffers hold only what came after it and the tail continues from 40.
#[test]
fn a_checkpointed_record_replays_as_the_whole() {
    gx_alloc::alone!();
    big(|| {
        let (mut a, mut b) = (Game::new(), Game::new());
        let mut ra = Box::new(Record::new(*a.g));
        let mut rb = Box::new(Record::new(*b.g));
        play(&mut a, &mut ra, 0, 40, false);
        play(&mut b, &mut rb, 0, 40, false);
        ra.checkpoint().expect("checkpoint");
        assert_eq!(ra.log.len(), 40);
        assert!(ra.start == *a.g, "the new start is the store after 40 rows");
        assert_eq!(ra.bodies(), &[STAGED_VERSION]);
        assert!(ra.tape().is_empty() && ra.actions().is_empty());
        assert_eq!(ra.stamp_counts(), [0, 0, 0]);
        play(&mut a, &mut ra, 40, 40, false);
        play(&mut b, &mut rb, 40, 40, false);
        assert_eq!(ra.log.len(), 80, "the tail continues");
        assert_eq!(ra.tape().len(), 3 * 8, "eight coins after the checkpoint");
        assert_eq!(ra.actions().len(), 8);
        assert_eq!(ra.bodies().len(), 1 + 8 * (2 + 4));
        let (x, y) = (replay(&ra).expect("a"), replay(&rb).expect("b"));
        assert!(x.store == y.store, "the same store");
        assert_eq!(x.hash, y.hash, "the same chain hash");
        assert_eq!(x.hash, ra.log.hash());
        assert_eq!(verify(&ra, &a.g).map(|r| r.events), Ok(40));
    });
}

/// (c) A mark taken before the checkpoint is refused; one taken after it
/// rolls the record back to it.
#[test]
fn marks_before_the_checkpoint_are_refused() {
    gx_alloc::alone!();
    big(|| {
        let mut a = Game::new();
        let mut ra = Box::new(Record::new(*a.g));
        play(&mut a, &mut ra, 0, 30, false);
        let before = ra.mark();
        play(&mut a, &mut ra, 30, 10, false);
        ra.checkpoint().expect("checkpoint");
        // A mark at the checkpoint's own tail is the record's start: it holds.
        assert!(ra.check(ra.mark()).is_ok());
        play(&mut a, &mut ra, 40, 20, false);
        let after = ra.mark();
        let at_mark = (ra.log.hash(), ra.bodies().to_vec(), ra.tape().to_vec());
        play(&mut a, &mut ra, 60, 20, false);
        assert!(ra.check(before).is_err(), "a mark before the checkpoint");
        assert!(ra.restore(before).is_err());
        assert_eq!(ra.log.len(), 80, "a refused restore changes nothing");
        ra.restore(after).expect("a mark after the checkpoint");
        assert_eq!(ra.log.len(), 60);
        assert_eq!(
            (ra.log.hash(), ra.bodies().to_vec(), ra.tape().to_vec()),
            at_mark
        );
        assert_eq!(replay(&ra).map(|r| r.hash).ok(), Some(ra.log.hash()));
    });
}

/// (d) A game longer than the ring: recorded in two checkpointed halves it
/// replays; recorded whole it is `Overwritten`.
#[test]
fn a_record_longer_than_the_ring_replays_from_its_checkpoint() {
    gx_alloc::alone!();
    big(|| {
        let (mut a, mut b) = (Game::new(), Game::new());
        let mut ra = Box::new(Record::new(*a.g));
        let mut rb = Box::new(Record::new(*b.g));
        let half = RING_ROWS / 2 + 100;
        play(&mut a, &mut ra, 0, half, true);
        play(&mut b, &mut rb, 0, half, true);
        ra.checkpoint().expect("checkpoint");
        play(&mut a, &mut ra, half, half, true);
        play(&mut b, &mut rb, half, half, true);
        assert!(ra.log.len() > RING_ROWS as u64);
        assert!(matches!(
            replay(&rb).err(),
            Some(ReplayError::Overwritten { .. })
        ));
        assert_eq!(verify(&ra, &a.g).map(|r| r.events), Ok(half as u32));
        assert_eq!(ra.log.hash(), rb.log.hash(), "the hash went on as one log");
    });
}

/// (e) A lost record is not checkpointed, and nothing changes.
#[test]
fn a_lost_record_is_not_checkpointed() {
    gx_alloc::alone!();
    big(|| {
        let mut a = Game::new();
        let mut ra = Box::new(Record::new(*a.g));
        play(&mut a, &mut ra, 0, 10, false);
        let ev = Event::new(K::DelayedAdd, 0);
        StagedLog::stage(&mut *ra, &ev, &vec![0u16; BODY_WORDS]);
        assert!(ra.is_lost());
        let (len, bodies) = (ra.log.len(), ra.bodies().to_vec());
        assert_eq!(ra.checkpoint(), Err(ReplayError::RecordFull));
        assert!(ra.is_lost());
        assert_eq!((ra.log.len(), ra.bodies().to_vec()), (len, bodies));
        assert!(ra.start == start());
    });
}

/// #1642: a record whose chain hash disagrees with its rows is not
/// checkpointed (no corrupted hash baked in as the new start's), and nothing
/// changes.
#[test]
fn a_record_with_a_wrong_chain_hash_is_not_checkpointed() {
    gx_alloc::alone!();
    big(|| {
        let mut a = Game::new();
        let mut ra = Box::new(Record::new(*a.g));
        play(&mut a, &mut ra, 0, 10, false);
        let good = ra.log.hash();
        let bad = FullMark {
            ring_tail: ra.log.len(),
            chain_hash: good ^ 1,
        };
        ra.log.restore(bad).expect("restore");
        let (len, bodies) = (ra.log.len(), ra.bodies().to_vec());
        assert_eq!(
            ra.checkpoint(),
            Err(ReplayError::Hash {
                recorded: good ^ 1,
                replayed: good
            })
        );
        assert_eq!((ra.log.len(), ra.log.hash()), (len, good ^ 1));
        assert_eq!(ra.bodies(), &bodies[..]);
        assert!(ra.start == *Game::new().g, "start is unchanged");
    });
}
