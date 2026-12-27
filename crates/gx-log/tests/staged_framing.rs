//! #439 part 2, #476 item 2: a record's staged stream is framed (a version
//! word, then a header per entry naming its row's kind and word count), one
//! rule (`staged_len`) serves the writer and the replay, and a rollback
//! stamp is kept per entry, not per word (03 "Invariants and verify",
//! 12 "Invariants and verify").

gx_alloc::install!();

use gx_log::replay::{
    BODY_WORDS, Record, ReplayError, ReplayStore, STAGED_VERSION, replay, verify,
};
use gx_state::event::emit::library_order::order_head;
use gx_state::event::emit::{
    NO_BODY, NO_LKI, RECORD_WORDS, SHIELD_WORDS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words,
    ce_scope, delayed_to_bytes, frame_bytes, pend, pending_to_bytes, record_to_words,
    shield_to_words, staged_len,
};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, StagedLog};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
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

/// Four seats, 20 cards in seat 0's library (slots 0 to 19), four
/// permanents (slots 20 to 23).
fn start() -> St {
    let mut st = St::EMPTY;
    st.header.seat_fields[0] = 4;
    for i in 0..20u16 {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .expect("create");
    }
    for s in 0..4u16 {
        st.create(
            20 + s,
            2000 + s,
            0,
            s as u8,
            zone::battlefield(4),
            Pos::Bottom,
        )
        .expect("create");
    }
    st
}

fn ce(src: u32, locked: bool) -> Vec<u16> {
    let rec = CeRecord {
        src,
        scope: if locked { ce_scope::SET } else { src },
        routine: 1,
        ..CeRecord::ZERO
    };
    let sets = if locked {
        2 * <St as ReplayStore>::SET_WORDS
    } else {
        0
    };
    let mut w = vec![3u16; RECORD_WORDS + sets];
    assert!(record_to_words(&rec, &mut w));
    w
}

fn shield() -> Vec<u16> {
    let sh = Shield {
        recipient: 1,
        remaining: 5,
        ..Shield::ZERO
    };
    let mut w = [0u16; 64];
    assert!(shield_to_words(&sh, &mut w));
    w[..SHIELD_WORDS].to_vec()
}

fn delayed() -> Vec<u16> {
    let dl = Delayed {
        named_lki: NO_LKI,
        routine: 7,
        ..Delayed::ZERO
    };
    let mut w = [0u16; 64];
    assert!(bytes_to_words(&delayed_to_bytes(&dl), &mut w));
    w[..TRIG_RECORD_WORDS].to_vec()
}

/// A pending record, a subject LKI image, and an event group of one member.
fn pending_group(obj: u32) -> Vec<u16> {
    let p = Pending {
        source: 1,
        subject: 1,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; 64];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let mut v = w[..TRIG_RECORD_WORDS].to_vec();
    v.extend(core::iter::repeat_n(5u16, TRIG_LKI_WORDS));
    v.extend([1, obj as u16, (obj >> 16) as u16]);
    v
}

/// A staged log that keeps the length of the last staged slice.
#[derive(Default)]
struct Len(Option<usize>);

impl FullLog for Len {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, _ev: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

impl StagedLog for Len {
    fn stage(&mut self, _ev: &Event, words: &[u16]) {
        self.0 = Some(words.len());
    }
}

/// One row of every staged kind but `Shuffle` (its order goes to the tape),
/// with its payload: emitted in order on `start()`.
fn rows(g: &St) -> Vec<(Event, Vec<u16>)> {
    let o = g.obj(20).expect("obj").to_u32();
    let body = Event::new(K::FramePush, 0)
        .with_a(0)
        .with_c(frame_bytes(1, 24, 0));
    let group = pend::SUBJECT_LKI | pend::GROUP;
    vec![
        (body, vec![1, 2, 3, 4, 5, 6, 7, 8]),
        (Event::new(K::CeAdd, 1).with_c(0), ce(o, false)),
        (Event::new(K::CeAdd, 2).with_c(1), ce(o, true)),
        (Event::new(K::ShieldAdd, 3).with_c(0), shield()),
        (Event::new(K::DelayedAdd, 4).with_c(0), delayed()),
        (
            Event::new(K::TriggerPend, 5).with_c(0).with_cause(group),
            pending_group(o),
        ),
        (
            Event::new(K::TriggerPend, 6),
            pending_group(o)[..TRIG_RECORD_WORDS].to_vec(),
        ),
        // The object of the image left with three counters of kind 1 (its `c` last words).
        (
            Event::new(K::TriggerPend, 6).with_c(5).with_cause(group),
            [pending_group(o), vec![5, 5, 1, 0x301, 0]].concat(),
        ),
        (
            Event::new(K::PendingLki, 7).with_c(1),
            vec![9; TRIG_LKI_WORDS],
        ),
        (
            Event::new(K::LibraryOrder, 8).with_seat(0),
            vec![order_head(3, false), 4, 1, 7],
        ),
    ]
}

/// (b) `staged_len` gives the count `emit` stages for every staged kind.
#[test]
fn staged_len_is_the_count_emit_stages() {
    gx_alloc::alone!();
    big(|| {
        let mut g = Box::new(start());
        let mut d = Box::new(n4::Derived::ZERO);
        for (ev, p) in rows(&g) {
            let mut log = Len::default();
            emit::<Full, Len, St>(&mut g, &mut d, &mut log, &ev, &p).expect("emit");
            let k = ev.event_kind().expect("kind");
            let rule = staged_len(k, &ev, &p, <St as ReplayStore>::SET_WORDS);
            assert_eq!(rule, log.0, "{k:?}");
            assert_eq!(rule, Some(p.len()), "{k:?} stages its whole payload");
        }
        let bare = Event::new(K::FramePush, 0).with_a(NO_BODY);
        assert_eq!(staged_len(K::FramePush, &bare, &[], 1), None);
        assert_eq!(staged_len(K::Shuffle, &bare, &[1, 2], 1), None);
        assert_eq!(staged_len(K::GainLife, &bare, &[1, 2], 1), None);
    });
}

/// The rows of [`rows`] emitted under `Full` into a record of `start()`;
/// the live store after them.
fn recorded() -> (Box<St>, Box<Rec>) {
    let mut g = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*g));
    for (ev, p) in rows(&g) {
        let mut ev = ev;
        if ev.batch != 0 {
            ev.batch = next_batch(&mut *g).expect("batch");
        }
        emit::<Full, Rec, St>(&mut g, &mut d, &mut rec, &ev, &p).expect("emit");
    }
    (g, rec)
}

/// (a) The first staged word is the version; each entry's header names the
/// row's kind and its word count, and the entry's words follow.
#[test]
fn the_staged_stream_is_framed() {
    gx_alloc::alone!();
    big(|| {
        let (g, rec) = recorded();
        let b = rec.bodies();
        assert_eq!(b.first(), Some(&STAGED_VERSION));
        let mut at = 1;
        for (ev, p) in rows(&start()) {
            let h = u32::from(b[at]) | u32::from(b[at + 1]) << 16;
            assert_eq!(h & 0xff, u32::from(ev.kind), "{:?} kind", ev.event_kind());
            assert_eq!(h >> 8, p.len() as u32, "{:?} count", ev.event_kind());
            assert_eq!(&b[at + 2..at + 2 + p.len()], &p[..]);
            at += 2 + p.len();
        }
        assert_eq!(at, b.len());
        assert_eq!(verify(&rec, &g).map(|r| r.events).ok(), Some(10));
    });
}

/// (b) A changed count, a swapped kind and another version are refused.
#[test]
fn replay_checks_the_framing() {
    gx_alloc::alone!();
    big(|| {
        let (_g, mut rec) = recorded();
        // The first entry's header is at 1: a `FramePush` of eight words.
        rec.bodies_mut()[1] += 1 << 8;
        assert_eq!(
            replay(&rec).err(),
            Some(ReplayError::StagedLength {
                index: 0,
                recorded: 9,
                rule: 8
            })
        );
        rec.bodies_mut()[1] -= 1 << 8;
        rec.bodies_mut()[1] = (rec.bodies()[1] & !0xff) | u16::from(K::CeAdd as u8);
        assert_eq!(
            replay(&rec).err(),
            Some(ReplayError::StagedKind { index: 0 })
        );
        rec.bodies_mut()[1] = (rec.bodies()[1] & !0xff) | u16::from(K::FramePush as u8);
        rec.bodies_mut()[0] = 1;
        assert_eq!(
            replay(&rec).err(),
            Some(ReplayError::StagedVersion { found: 1 })
        );
        rec.bodies_mut()[0] = STAGED_VERSION;
        assert!(replay(&rec).is_ok());
    });
}

/// The buffers' state: staged words, tape words, actions, stamps.
type Bufs = (Vec<u16>, Vec<u32>, Vec<u32>, [usize; 3]);

fn bufs(r: &Rec) -> Bufs {
    (
        r.bodies().to_vec(),
        r.tape().to_vec(),
        r.actions().to_vec(),
        r.stamp_counts(),
    )
}

/// Three steps, each a staged entry, a recorded coin and an action, with
/// the record's mark and buffers before each; the record after the last.
fn stepped() -> (Box<Rec>, Vec<(FullMark, Bufs)>) {
    let mut g = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*g));
    let mut at = Vec::new();
    let all = rows(&g);
    for (ev, p) in [&all[0], &all[3], &all[4]] {
        at.push((rec.mark(), bufs(&rec)));
        let mut ev = *ev;
        if ev.batch != 0 {
            ev.batch = next_batch(&mut *g).expect("batch");
        }
        emit::<Full, Rec, St>(&mut g, &mut d, &mut rec, &ev, p).expect("emit");
        let id = next_batch(&mut *g).expect("batch");
        let coin = Event::chance(id, Purpose::Coin, 2, 1, SourceFlag::Tape);
        emit::<Full, Rec, St>(&mut g, &mut d, &mut rec, &coin, &[]).expect("coin");
        rec.push_action(u32::from(id)).expect("action");
    }
    (rec, at)
}

/// (c) A restore to each mark leaves exactly the bytes and lengths the
/// buffers had at it, the mark at tail 0 included; a restore to the tail
/// changes nothing.
#[test]
fn a_restore_cuts_whole_entries() {
    gx_alloc::alone!();
    big(|| {
        let (_, marks) = stepped();
        assert_eq!(marks[0].0.ring_tail, 0);
        for (m, before) in &marks {
            let (mut rec, _) = stepped();
            rec.restore(*m).expect("restore");
            assert_eq!(&bufs(&rec), before, "restore to tail {}", m.ring_tail);
            assert!(replay(&rec).is_ok());
        }
        let (mut rec, _) = stepped();
        let now = bufs(&rec);
        rec.restore(rec.mark()).expect("restore at the tail");
        assert_eq!(bufs(&rec), now);
        assert_eq!(now.3, [3, 3, 3], "one stamp per action, coin and entry");
    });
}

/// (d) A full body buffer refuses a header and its words together: the
/// record is lost and nothing is written; the largest entry that fits is
/// taken whole.
#[test]
fn a_refused_entry_writes_nothing() {
    gx_alloc::alone!();
    big(|| {
        let ev = Event::new(K::DelayedAdd, 0);
        let mut rec = Box::new(Record::new(start()));
        let words = vec![0u16; BODY_WORDS - 2];
        StagedLog::stage(&mut *rec, &ev, &words);
        assert!(rec.is_lost());
        assert_eq!(
            rec.bodies(),
            &[STAGED_VERSION],
            "a refused push writes nothing"
        );
        assert_eq!(rec.stamp_counts(), [0, 0, 0]);
        let mut rec = Box::new(Record::new(start()));
        StagedLog::stage(&mut *rec, &ev, &words[1..]);
        assert!(!rec.is_lost());
        assert_eq!(rec.bodies().len(), BODY_WORDS);
    });
}

/// (e) A 300-word frame body is one stamp, not 300.
#[test]
fn a_long_entry_is_one_stamp() {
    gx_alloc::alone!();
    big(|| {
        let mut rec = Box::new(Record::new(start()));
        let ev = Event::new(K::FramePush, 0).with_a(0);
        StagedLog::stage(&mut *rec, &ev, &[7u16; 300]);
        assert_eq!(rec.stamp_counts(), [0, 0, 1]);
        assert_eq!(rec.bodies().len(), 1 + 2 + 300);
    });
}
