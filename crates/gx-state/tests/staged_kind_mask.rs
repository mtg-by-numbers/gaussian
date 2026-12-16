//! #476 item 1: `emit` tests a constant kind mask (`STAGED_KINDS`) before
//! the out-of-line `staged::stage` call, so a row that stages nothing never
//! makes it; item 3a: a shuffle that carries its order stages that order
//! and draws nothing (03 "Invariants and verify").
//!
//! The log bytes must not change: a recording log takes exactly the rows and
//! staged words it took before the mask. `a_mixed_stream_records_the_same_bytes`
//! pins a checksum of the stream's rows and staged words, measured on
//! origin/main before the change; it moves only where main adds a kind to the
//! stream (`TargetLki`, which main stages), the pin re-measured with it.

gx_alloc::install!();

use gx_state::event::emit::library_order::order_head;
use gx_state::event::emit::{
    NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, RESOLVE_OBJ, SHIELD_WORDS, STAGED_KINDS,
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, frame_bytes, frame_set,
    lki_to_bytes, mana, pend, pending_to_bytes, record_to_words, set_tail, shield_to_words,
};
use gx_state::event::{Event, EventKind as K, FOLDED, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, StagedLog};
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Dv = n4::Derived;

/// A recording log: every appended row, every staged slice (with its row's
/// kind), and whether the row just appended was staged.
#[derive(Default)]
struct Rec {
    rows: Vec<Event>,
    staged: Vec<(u8, Vec<u16>)>,
    pending: bool,
    /// Per appended row: whether `stage` ran for it.
    staged_row: Vec<bool>,
}

impl FullLog for Rec {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, ev: &Event) {
        self.rows.push(*ev);
        self.staged_row.push(core::mem::take(&mut self.pending));
    }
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

impl StagedLog for Rec {
    fn stage(&mut self, ev: &Event, words: &[u16]) {
        self.pending = true;
        self.staged.push((ev.kind, words.to_vec()));
    }
}

/// FNV-1a over the rows' bytes and the staged slices.
fn checksum(r: &Rec) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |b: u8| {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for ev in &r.rows {
        ev.to_bytes().iter().for_each(|&b| eat(b));
    }
    for (k, w) in &r.staged {
        eat(*k);
        w.iter().flat_map(|x| x.to_le_bytes()).for_each(&mut eat);
    }
    h
}

/// Four seats, a seeded generator, 40 cards in seat 0's library (slots 0 to
/// 39), four permanents (slots 40 to 43, owners 0 to 3).
fn board() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    g.set_rng(&Xoshiro256::from_seed(7));
    for i in 0..40u16 {
        g.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .expect("create");
    }
    for s in 0..4u16 {
        g.create(
            40 + s,
            2000 + s,
            0,
            s as u8,
            zone::battlefield(4),
            Pos::Bottom,
        )
        .expect("create");
    }
    (g, Box::new(Dv::ZERO))
}

fn ce(src: u32) -> Vec<u16> {
    let rec = CeRecord {
        src,
        scope: src,
        routine: 1,
        ..CeRecord::ZERO
    };
    let mut w = vec![0u16; RECORD_WORDS];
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

/// A pending record with one subject LKI image and a 1-member event group.
fn pending(obj: u32) -> Vec<u16> {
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

/// Ten rounds of 29 rows, every staged kind among them (`Shuffle` from the
/// generator and from a payload, `LibraryOrder`, `LibraryRandomBottom`,
/// `FramePush` with and without a body, `CeAdd`, `ShieldAdd`, `DelayedAdd`,
/// `TriggerPend`, `PendingLki`, `GroupLki`, `SourceLki`, `TargetLki`) and
/// thirteen rows of eleven kinds that stage nothing.
fn stream(g: &mut St, d: &mut Dv, log: &mut Rec) {
    // One activated ability on the stack whose source has left: the first
    // `SourceLki` takes its row, the rest write nothing and stage anyway.
    let free = g
        .slots
        .iter()
        .position(|s| s.zone == zone::NONE)
        .expect("a free slot");
    let src = g.obj(40).expect("obj").to_u32();
    let pushed = Event::new(K::PushAbility, 0)
        .with_seat(0)
        .with_a(free as u32)
        .with_b(src)
        .with_c(1)
        .with_flags(1);
    let ab = emit::<Full, Rec, St>(g, d, log, &pushed, &[])
        .expect("emit")
        .to_u32();
    let mut slki = [0u16; TRIG_LKI_WORDS];
    let slki_rec = Lki {
        old: src,
        ..Lki::ZERO
    };
    assert!(bytes_to_words(&lki_to_bytes(&slki_rec), &mut slki));
    let mut put = |g: &mut St, d: &mut Dv, ev: Event, p: &[u16]| {
        emit::<Full, Rec, St>(g, d, log, &ev, p).expect("emit");
    };
    for round in 0..10u16 {
        let b = round + 1;
        let obj = |g: &St, s: u16| g.obj(s).expect("obj").to_u32();
        let top = g.zone_slots(zone::library(0))[0];
        put(g, d, Event::draw(b, 0, obj(g, top)), &[]);
        put(g, d, Event::gain_life(b, (round % 4) as u8, 2, 0), &[]);
        let perm = obj(g, 40 + round % 4);
        put(g, d, Event::tap(b, perm), &[]);
        put(g, d, Event::untap(b, perm), &[]);
        put(g, d, Event::shuffle(b, 0, 0, SourceFlag::Rng), &[]);
        let len = g.zone_slots(zone::library(0)).len() as u16;
        let order: Vec<u16> = (0..len).rev().collect();
        put(g, d, Event::shuffle(b, 0, 0, SourceFlag::Tape), &order);
        let lib = g.zone_slots(zone::library(0));
        let words = [order_head(2, round % 2 == 1), lib[2], lib[0]];
        put(g, d, Event::new(K::LibraryOrder, b).with_seat(0), &words);
        let lib = g.zone_slots(zone::library(0));
        let rand_words = [2, lib[1], lib[3]];
        put(
            g,
            d,
            Event::new(K::LibraryRandomBottom, b).with_seat(0),
            &rand_words,
        );
        let push = |a: u32| {
            Event::new(K::FramePush, 0)
                .with_a(a)
                .with_b(u32::from(round))
                .with_c(frame_bytes(1, 16, 0))
        };
        put(g, d, push(0), &[round, 1, 2, 3]);
        put(g, d, Event::new(K::FramePop, 0), &[]);
        put(g, d, push(NO_BODY), &[]);
        put(g, d, Event::new(K::FramePop, 0), &[]);
        put(g, d, Event::new(K::CeAdd, b).with_a(0).with_c(0), &ce(perm));
        put(g, d, Event::new(K::CeEnd, b).with_c(0), &[]);
        put(
            g,
            d,
            Event::new(K::ShieldAdd, b).with_a(0).with_c(0),
            &shield(),
        );
        put(g, d, Event::new(K::ShieldEnd, b).with_c(0), &[]);
        put(
            g,
            d,
            Event::new(K::DelayedAdd, b).with_a(0).with_c(0),
            &delayed(),
        );
        put(g, d, Event::new(K::DelayedEnd, b).with_c(0), &[]);
        let pend = Event::new(K::TriggerPend, b)
            .with_a(0)
            .with_c(0)
            .with_cause(pend::SUBJECT_LKI | pend::GROUP);
        put(g, d, pend, &pending(perm));
        let image = [9u16; TRIG_LKI_WORDS];
        put(
            g,
            d,
            Event::new(K::PendingLki, b).with_a(0).with_c(0),
            &image,
        );
        let mut glki = [0u16; TRIG_LKI_WORDS];
        let glki_rec = Lki {
            old: perm,
            ..Lki::ZERO
        };
        assert!(bytes_to_words(&lki_to_bytes(&glki_rec), &mut glki));
        put(g, d, Event::new(K::GroupLki, b).with_a(0).with_c(0), &glki);
        put(
            g,
            d,
            Event::new(K::SourceLki, b).with_a(0).with_b(ab),
            &slki,
        );
        // A `Resolve` frame naming a target (`b`), so a `TargetLki` row has an
        // entry to write: the frame carries no body, and two `FrameSet` rows
        // name the resolving object and its one target LKI entry.
        let size = FrameResolve::SIZE + set_tail::SETS + Lki::SIZE;
        put(
            g,
            d,
            Event::new(K::FramePush, 0)
                .with_a(NO_BODY)
                .with_c(frame_bytes(RESOLVE_KIND, size, 0)),
            &[],
        );
        let at = g.control.top as usize;
        put(
            g,
            d,
            Event::new(K::FrameSet, 0)
                .with_b(perm)
                .with_c(frame_set((at + RESOLVE_OBJ) as u16, 4)),
            &[],
        );
        let lki_n = (at + FrameResolve::SIZE + set_tail::LKI_N) as u16;
        put(
            g,
            d,
            Event::new(K::FrameSet, 0)
                .with_b(1)
                .with_c(frame_set(lki_n, 1)),
            &[],
        );
        let mut img = [0u16; TRIG_LKI_WORDS];
        let lki = Lki {
            old: 0x0102_0304,
            ..Lki::ZERO
        };
        assert!(bytes_to_words(&lki_to_bytes(&lki), &mut img));
        put(
            g,
            d,
            Event::new(K::TargetLki, b).with_a(0).with_b(perm).with_c(0),
            &img,
        );
        put(g, d, Event::new(K::FramePop, 0), &[]);
        put(g, d, Event::new(K::TriggerPut, b).with_c(0), &[]);
        let two = mana::word(mana::key(0, 1, mana::GENERIC), 2);
        put(
            g,
            d,
            Event::new(K::AddMana, b).with_seat(1).with_c(two),
            &[],
        );
        put(g, d, Event::new(K::EmptyPool, b).with_seat(1), &[]);
    }
}

/// Whether row `ev` stages a payload by the rule the mask encodes.
fn stages(ev: &Event) -> bool {
    let k = ev.event_kind().expect("kind");
    STAGED_KINDS & k.mask() != 0 && !(k == K::FramePush && ev.a == NO_BODY)
}

/// `stage` runs for a row exactly when its kind is in `STAGED_KINDS` (a
/// `FramePush` only with a body), for every kind the stream logs; and every
/// staged kind is folded and in the stream.
#[test]
fn stage_runs_for_exactly_the_staged_kinds() {
    let (mut g, mut d) = board();
    let mut log = Rec::default();
    stream(&mut g, &mut d, &mut log);
    assert_eq!(log.rows.len(), 301);
    let mut seen = 0u128;
    for (ev, &staged) in log.rows.iter().zip(&log.staged_row) {
        assert_eq!(staged, stages(ev), "{ev:?}");
        seen |= ev.event_kind().expect("kind").mask();
    }
    assert_eq!(
        seen & STAGED_KINDS,
        STAGED_KINDS,
        "every staged kind is logged"
    );
    assert_eq!(STAGED_KINDS & !FOLDED, 0, "every staged kind is folded");
    let unstaged = (seen & !STAGED_KINDS).count_ones();
    assert!(unstaged >= 11, "{unstaged} kinds that stage nothing");
}

/// The rows and staged words of the stream, as a checksum: the change keeps
/// the log byte for byte, so the pin moves only when the stream gains a row
/// (`TargetLki`, which main stages; re-measured with it on the merge).
#[test]
fn a_mixed_stream_records_the_same_bytes() {
    let (mut g, mut d) = board();
    let mut log = Rec::default();
    stream(&mut g, &mut d, &mut log);
    assert_eq!(log.staged.len(), 130, "thirteen staged rows a round");
    assert_eq!(checksum(&log), STREAM_SUM);
}

/// [`checksum`] of the stream: on origin/main before the mask it was
/// `0x8a6f_c4a3_420e_de9c` over 220 rows, and the mask left it there; the
/// merge added `TargetLki` (`0xd255_e833_02d0_1f01`), adding
/// `LibraryRandomBottom` moved it to `0x502e_f053_68ff_8837`, adding
/// `GroupLki` to `0xc675_5468_d443_7c46`, and adding `SourceLki` (one push
/// and one row a round) moved it to `0x5f20_96b6_b272_b763`; #1994's 36-word image here; the 16-byte set-tail head moved it to `0x5bce_28b5_9c86_e85b`.
const STREAM_SUM: u64 = 0x5bce_28b5_9c86_e85b;
