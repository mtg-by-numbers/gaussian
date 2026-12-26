//! The state blob codec: round trips of stores at both seat counts, rollback,
//! truncation and every framing error (docs/hld/12-state-blob.md "Algorithms":
//! encode and decode, "Invariants and verify": round trip; D10, D11, D17;
//! issue #93). Encode and decode run armed and allocate nothing.

gx_alloc::install!();

use gx_blob::schema::{self, frame};
use gx_blob::{CodecError, ObjectOrder, StoreCodec};
use gx_state::event::{
    EmitError, Event, EventKind, Purpose, SourceFlag, close_mark, emit, open_mark, rollback,
};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// A small seeded generator for the test's event choices (not the engine's).
struct Pick(u64);
impl Pick {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Writes a little-endian u16 at `at`.
fn put_u16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

/// Writes a little-endian u32 at `at`.
fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// A blob header field's offset, from the generated record.
macro_rules! hdr {
    ($f:ident) => {
        core::mem::offset_of!(schema::d12_state_blob::BlobHeader, $f)
    };
}

/// Offset of section `i`'s frame.
fn frame_at(sections: &[schema::Section], i: usize) -> usize {
    schema::d12_state_blob::BlobHeader::SIZE
        + sections[..i]
            .iter()
            .map(|s| frame::SIZE + s.bytes)
            .sum::<usize>()
}

/// A reversed order with one hole: CIx 3 has no slot.
struct Holey;
impl ObjectOrder for Holey {
    fn slot(&self, cix: usize) -> Option<usize> {
        (cix != 3).then_some(cix)
    }
}

/// An order that names a slot past the end.
struct Past(usize);
impl ObjectOrder for Past {
    fn slot(&self, cix: usize) -> Option<usize> {
        Some(cix + self.0)
    }
}

macro_rules! suite {
    ($m:ident, $n:literal) => {
        mod $m {
            use super::*;
            use gx_state::store::$m;

            type St = $m::Store;
            type Dv = $m::Derived;
            const N: usize = $n;

            fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> Result<(), EmitError> {
                emit::<J, (), St>(g, d, &mut (), &ev, &[]).map(|_| ())
            }

            fn game(seed: u64) -> (Box<St>, Box<Dv>) {
                let mut g = Box::new(St::EMPTY);
                g.set_rng(&Xoshiro256::from_seed(seed));
                let mut d = Box::new(Dv::ZERO);
                let mut slot = 0u32;
                for s in 0..N {
                    for (z, k) in [(zone::library(s), 12), (zone::hand(s), 3)] {
                        for _ in 0..k {
                            let ev =
                                Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                                    .with_b(slot | (s as u32) << 24);
                            em::<NoJournal>(&mut g, &mut d, ev).unwrap();
                            slot += 1;
                        }
                    }
                }
                for i in 0..6u32 {
                    let ev = Event::zone_move(
                        0,
                        slot,
                        pack_dest(zone::battlefield(N), Pos::Bottom),
                        Cause::Create,
                    )
                    .with_b((500 + i) | ((i % N as u32) << 24));
                    em::<NoJournal>(&mut g, &mut d, ev).unwrap();
                    slot += 1;
                }
                (g, d)
            }

            fn obj(g: &St, slot: u16) -> u32 {
                g.obj(slot).map_or(0, |r| r.to_u32())
            }

            /// A random event of a folded kind; some are bad and change nothing.
            fn random_event(g: &St, p: &mut Pick) -> Event {
                let live = p.below(16 * N as u64) as u16;
                let a = obj(g, live);
                let seat = p.below(N as u64) as u8;
                let owner = g.slots[live as usize].owner() as usize;
                match p.below(14) {
                    0..=2 => {
                        let to = match p.below(5) {
                            0 => zone::library(owner),
                            1 => zone::hand(owner),
                            2 => zone::graveyard(owner),
                            3 => zone::battlefield(N),
                            _ => zone::exile(N),
                        };
                        Event::zone_move(
                            1,
                            a,
                            pack_dest(to, Pos::FromTop(p.below(4) as u16)),
                            Cause::Effect,
                        )
                    }
                    3 => {
                        let top = g.zone_slots(zone::library(seat as usize)).first().copied();
                        Event::draw(1, seat, top.map_or(0, |t| obj(g, t)))
                    }
                    4 => Event::tap(1, a),
                    5 => Event::untap(1, a),
                    6 => Event::gain_life(1, seat, p.below(9) as u32, 0),
                    7 => Event::lose_life(1, seat, p.below(9) as u32, 0),
                    8 => Event::new(EventKind::MarkDamage, 1)
                        .with_a(a)
                        .with_c(p.below(6) as u32),
                    9 => Event::new(EventKind::AddCounters, 1)
                        .with_a(a)
                        .with_c((1 + p.below(6) as u32) | ((1 + p.below(4) as u32) << 8)),
                    10 => {
                        let mut r = Rng::new(g.rng().unwrap());
                        let v = r.chance(Purpose::Die, 6).unwrap();
                        Event::chance(1, Purpose::Die, 6, v, SourceFlag::Rng)
                    }
                    11 => Event::shuffle(1, seat, 0, SourceFlag::Rng),
                    12 => Event::new(EventKind::Tally, 1)
                        .with_seat(seat)
                        .with_c((5 + p.below(40) as u32) | (1 << 8)),
                    _ => {
                        if g.obj(live).is_none() {
                            Event::zone_move(
                                1,
                                live as u32,
                                pack_dest(zone::battlefield(N), Pos::Bottom),
                                Cause::Create,
                            )
                            .with_b(900 | (seat as u32) << 24)
                        } else {
                            Event::zone_move(1, a, pack_dest(zone::NONE, Pos::Top), Cause::Cease)
                        }
                    }
                }
            }

            /// Encodes and decodes `g` armed; asserts the decoded store is
            /// byte-equal (the mark buffer aside: an L0 blob carries none) and
            /// re-encodes to the same bytes.
            fn round_trip(g: &St, buf: &mut [u8], again: &mut [u8], into: &mut St) {
                let armed = gx_alloc::check::arm();
                let n = g.encode(buf).unwrap();
                into.decode(&buf[..n]).unwrap();
                let m = into.encode(again).unwrap();
                assert_eq!(armed.disarm(), 0, "encode and decode allocate nothing");
                assert!(n <= St::BYTES);
                assert_eq!(&buf[..n], &again[..m], "re-encoding gives the same bytes");
                let mut same = Box::new(*into);
                same.mark_buffer = g.mark_buffer;
                assert!(*same == *g, "decode(encode(s)) is byte-equal to s");
            }

            /// The empty store round trips, decoding over a store that held a game.
            #[test]
            fn the_empty_store_round_trips() {
                let (mut into, _) = game(9);
                let (mut buf, mut again) = (vec![0u8; St::BYTES], vec![0u8; St::BYTES]);
                let empty = Box::new(St::EMPTY);
                round_trip(&empty, &mut buf, &mut again, &mut into);
                assert!(*into == St::EMPTY);
                assert_eq!(gx_blob::schema::$m::objects(&empty), 0);
            }

            /// Ledger v2's header fields round trip: `winners` (seat-header
            /// byte 5) and the `game_over` flag (byte 7 bit 1), CR 104.2
            /// (13-seat-header.toml). Every padding row, `pad_order` among
            /// them, is never sent and decodes to zero.
            #[test]
            fn end_of_game_fields_and_padding_round_trip() {
                let (mut g, _) = game(11);
                g.header.seat_fields[5] = 0b0101;
                g.header.seat_fields[7] |= gx_state::event::verify::GAME_OVER;
                let (mut buf, mut again) = (vec![0u8; St::BYTES], vec![0u8; St::BYTES]);
                let mut into = Box::new(St::EMPTY);
                into.pad_slots.fill(0xa5);
                into.pad_order.fill(0xa5);
                into.pad_control.fill(0xa5);
                into.pad_end.fill(0xa5);
                round_trip(&g, &mut buf, &mut again, &mut into);
                let h = { into.header };
                assert_eq!(h.seat_fields[5], 0b0101, "winners");
                assert_ne!(h.seat_fields[7] & gx_state::event::verify::GAME_OVER, 0);
                assert!(into.pad_order.iter().all(|&b| b == 0));
                assert!(
                    into.pad_slots
                        .iter()
                        .chain(&into.pad_control)
                        .chain(&into.pad_end)
                        .all(|&b| b == 0)
                );
            }

            /// Stores after seeded random `emit` sequences round trip (#93).
            #[test]
            fn stores_after_random_emits_round_trip() {
                let (mut buf, mut again) = (vec![0u8; St::BYTES], vec![0u8; St::BYTES]);
                let mut into = Box::new(St::EMPTY);
                for seed in 1..=4u64 {
                    let (mut g, mut d) = game(seed);
                    let mut p = Pick(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    let mut folded = 0;
                    for i in 0..400 {
                        let ev = random_event(&g, &mut p);
                        folded += em::<NoJournal>(&mut g, &mut d, ev).is_ok() as u32;
                        if i % 40 == 39 {
                            round_trip(&g, &mut buf, &mut again, &mut into);
                        }
                    }
                    assert!(folded > 150, "seed {seed}: only {folded} folded");
                    let n = g.encode(&mut buf).unwrap();
                    assert_eq!(&buf[..4], b"GXB1");
                    assert_eq!(buf[hdr!(seats)], N as u8, "header seats");
                    assert!(n <= St::BYTES);
                }
            }

            /// A store rolled back to a mark encodes as it did before the mark
            /// (CR 734.1, D6), and a store with a mark open is refused (D10).
            #[test]
            fn a_rolled_back_store_encodes_as_before_the_mark() {
                let (mut g, mut d) = game(5);
                let mut p = Pick(77);
                let (mut before, mut after) = (vec![0u8; St::BYTES], vec![0u8; St::BYTES]);
                for round in 0..20 {
                    let n0 = g.encode(&mut before).unwrap();
                    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                    for _ in 0..1 + p.below(20) {
                        let ev = random_event(&g, &mut p);
                        let _ = em::<Undo>(&mut g, &mut d, ev);
                    }
                    // An open mark makes an L1 blob carrying it (F33): see
                    // tests/fx_blob.rs for its round trip.
                    let mut l1 = vec![0u8; St::MAX_BYTES];
                    let k = g.encode(&mut l1).unwrap();
                    assert_eq!(l1[hdr!(level)], schema::LEVEL_L1);
                    assert!(k > n0);
                    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
                    let armed = gx_alloc::check::arm();
                    g.encode(&mut after).unwrap();
                    assert_eq!(armed.disarm(), 0);
                    assert!(
                        before == after,
                        "round {round}: rollback encodes as before the mark"
                    );
                    for _ in 0..p.below(6) {
                        let ev = random_event(&g, &mut p);
                        let _ = em::<NoJournal>(&mut g, &mut d, ev);
                    }
                }
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                close_mark(&mut *g, m).unwrap();
                g.encode(&mut after).unwrap();
            }

            /// Every truncation point gives `Truncated` and leaves the store as it was.
            #[test]
            fn every_truncation_point_is_an_error() {
                let (g, _) = game(3);
                let mut buf = vec![0u8; St::BYTES];
                let n = g.encode(&mut buf).unwrap();
                let (mut into, _) = game(4);
                let keep = Box::new(*into);
                let armed = gx_alloc::check::arm();
                for k in 0..n {
                    match into.decode(&buf[..k]) {
                        Err(CodecError::Truncated { at, need }) => assert!(at + need > k, "at {k}"),
                        e => panic!("truncated at {k}: {e:?}"),
                    }
                }
                assert_eq!(armed.disarm(), 0);
                assert!(*into == *keep, "a failed decode writes nothing");
            }

            /// Magic, schema, seats, level, tag, version, length, trailing
            /// bytes and the hash each give their own error.
            #[test]
            fn each_framing_fault_has_its_own_error() {
                let (g, _) = game(6);
                let mut buf = vec![0u8; St::BYTES + 1];
                let n = g.encode(&mut buf).unwrap();
                let s = &schema::$m::SECTIONS;
                let mut into = Box::new(St::EMPTY);
                let fault = |f: &dyn Fn(&mut Vec<u8>), into: &mut St| {
                    let mut b = buf[..n].to_vec();
                    f(&mut b);
                    into.decode(&b)
                };
                assert_eq!(
                    fault(&|b| b[hdr!(magic)] = b'X', &mut into),
                    Err(CodecError::Magic(*b"XXB1"))
                );
                let want = St::SCHEMA;
                assert_eq!(
                    fault(&|b| put_u16(b, hdr!(schema), want ^ 1), &mut into),
                    Err(CodecError::Schema {
                        found: want ^ 1,
                        want
                    })
                );
                assert_eq!(
                    fault(&|b| b[hdr!(seats)] = 3, &mut into),
                    Err(CodecError::Seats {
                        found: 3,
                        want: N as u8
                    })
                );
                assert_eq!(
                    fault(&|b| b[hdr!(level)] = 2, &mut into),
                    Err(CodecError::Level(2))
                );
                // A blob from another CR edition is refused (F28).
                assert_eq!(
                    fault(
                        &|b| put_u32(b, hdr!(cr_edition), schema::CR_EDITION ^ 1),
                        &mut into
                    ),
                    Err(CodecError::Edition {
                        found: schema::CR_EDITION ^ 1,
                        want: schema::CR_EDITION
                    })
                );
                let i = 3;
                let at = frame_at(s, i);
                assert_eq!(
                    fault(&|b| put_u16(b, at + frame::TAG, 99), &mut into),
                    Err(CodecError::Tag {
                        at,
                        found: 99,
                        want: s[i].tag
                    })
                );
                let v = s[i].version;
                assert_eq!(
                    fault(&|b| put_u16(b, at + frame::VERSION, v ^ 0x8000), &mut into),
                    Err(CodecError::Version {
                        tag: s[i].tag,
                        found: v ^ 0x8000,
                        want: v
                    })
                );
                assert_eq!(
                    fault(&|b| put_u32(b, at + frame::LEN, 1), &mut into),
                    Err(CodecError::Length {
                        tag: s[i].tag,
                        found: 1,
                        want: s[i].bytes as u32
                    })
                );
                assert_eq!(
                    fault(&|b| b.push(0), &mut into),
                    Err(CodecError::Trailing { at: n })
                );
                assert_eq!(fault(&|b| b[n - 1] ^= 1, &mut into), Err(CodecError::Hash));
                assert!(*into == St::EMPTY, "no failed decode wrote the store");
                assert_eq!(
                    g.encode(&mut buf[..n - 1]),
                    Err(CodecError::Space {
                        need: n,
                        have: n - 1
                    })
                );
                assert_eq!(
                    g.encode_with(&Holey, &mut buf),
                    Err(CodecError::Order { cix: 3 })
                );
                // Only the identity order until `canon` rewrites references (F33).
                assert_eq!(
                    g.encode_with(&Past(1), &mut buf),
                    Err(CodecError::Order { cix: 0 })
                );
            }

            /// Sections follow the store: tags from 1 in order, lengths from
            /// the region types, the whole blob from the sections.
            #[test]
            fn sections_follow_the_store_layout() {
                let s = &schema::$m::SECTIONS;
                assert!(s.iter().enumerate().all(|(i, x)| x.tag as usize == i + 1));
                let slots = s.iter().find(|x| x.name == "slots").unwrap();
                assert_eq!(slots.bytes, 64 * schema::$m::SLOTS);
                assert_eq!(frame_at(s, s.len()), St::BYTES);
                assert!(
                    St::BYTES < core::mem::size_of::<St>(),
                    "no mark buffer, no padding"
                );
                assert!(St::MAX_BYTES > St::BYTES);
                assert_eq!(St::SEATS as usize, N);
            }
        }
    };
}

suite!(n2, 2);
suite!(n4, 4);
suite!(n8, 8);

/// One schema version serves every seat count (12: "one schema serves every
/// seat count"), and a blob of one seat count never decodes into the other.
#[test]
fn one_schema_for_both_seat_counts() {
    use gx_state::store::{n4, n8};
    assert_eq!(n4::Store::SCHEMA, n8::Store::SCHEMA);
    let small = Box::new(n4::Store::EMPTY);
    let mut buf = vec![0u8; n4::Store::BYTES];
    small.encode(&mut buf).unwrap();
    let mut big = Box::new(n8::Store::EMPTY);
    assert_eq!(
        big.decode(&buf),
        Err(CodecError::Seats { found: 4, want: 8 })
    );
}

/// The two-seat layout (D30) shares the schema version, and a four-seat
/// blob never decodes into it.
#[test]
fn one_schema_for_two_seats() {
    use gx_state::store::{n2, n4};
    assert_eq!(n2::Store::SCHEMA, n4::Store::SCHEMA);
    let four = Box::new(n4::Store::EMPTY);
    let mut buf = vec![0u8; n4::Store::BYTES];
    four.encode(&mut buf).unwrap();
    let mut two = Box::new(n2::Store::EMPTY);
    assert_eq!(
        two.decode(&buf),
        Err(CodecError::Seats { found: 4, want: 2 })
    );
}
