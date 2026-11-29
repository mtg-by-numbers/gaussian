//! The bookkeeping worst cases that size the undo mark buffer (01 "Bookkeeping
//! worst cases", 03 "Undo marks"; D6, D17): each measured transition runs under
//! one `Undo` mark, its journal bytes are pinned to the ledger's arithmetic, and
//! rollback gives the store byte-equal to the one at the mark. The four-seat
//! and the eight-seat stores each hold their own seat count's worst case.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, pend, pending_to_bytes,
};
use gx_state::event::{Event, EventKind, SourceFlag, emit, open_mark, rollback};
use gx_state::journal::{MARK_BUFFER_BYTES, MarkBuffer, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{
    UNDO_DRAW as DRAW, UNDO_MOVE as MOVE, UNDO_SHUFFLE_99 as SHUFFLE_99, mark_buffer_bytes,
    undo_control,
};
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// One seat's share of the mass reshuffle: 60 moves into the library, one
/// 99-card shuffle, seven draws (10,288 B).
const RESHUFFLE_SEAT: usize = 60 * MOVE + SHUFFLE_99 + 7 * DRAW;
/// The spell's own move and its LKI write (104 + 88 B).
const SPELL: usize = MOVE + 88;
/// Four `Full` marks, 24 B each.
const FULL_MARKS: usize = 4 * 24;

/// The mass reshuffle and the board wipe at one seat count: `table` seats
/// 99 cards a seat (39 library, 10 hand, 50 graveyard), the design case of
/// 01's worst-case table.
macro_rules! cases {
    ($m:ident, $n:literal) => {
        mod $m {
            use super::*;
            pub use gx_state::store::$m::{Derived as Dv, MARK_BYTES, Marks, S, Store as St};

            fn create(g: &mut St, d: &mut Dv, slot: u16, owner: u8, z: u8) {
                let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b((1000 + slot as u32) | ((owner as u32) << 24));
                emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
            }

            fn mv(g: &mut St, d: &mut Dv, slot: u16, to: u8, cause: Cause) {
                let o = g.obj(slot).unwrap().to_u32();
                let ev = Event::zone_move(1, o, pack_dest(to, Pos::Bottom), cause);
                emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).unwrap();
            }

            pub fn table() -> (Box<St>, Box<Dv>) {
                let mut g = Box::new(St::EMPTY);
                g.set_rng(&Xoshiro256::from_seed(7));
                let mut d = Box::new(Dv::ZERO);
                for s in 0..$n as u8 {
                    for i in 0..99u16 {
                        let z = match i {
                            0..39 => zone::library(s as usize),
                            39..49 => zone::hand(s as usize),
                            _ => zone::graveyard(s as usize),
                        };
                        create(&mut g, &mut d, s as u16 * 99 + i, s, z);
                    }
                }
                (g, d)
            }

            /// The buffer holds the reshuffle at this seat count with the spell,
            /// the control stack below the mark and four `Full` marks.
            pub fn capacity() -> usize {
                assert_eq!(MARK_BYTES, mark_buffer_bytes($n, S));
                let need = $n * RESHUFFLE_SEAT + SPELL + undo_control(S) + FULL_MARKS;
                assert!(Marks::CAPACITY >= need);
                assert!(Marks::CAPACITY - need < 64, "rounded to one line, no more");
                Marks::CAPACITY
            }

            /// Each seat shuffles its hand and graveyard into its library, then
            /// draws seven, all under one mark; returns the record bytes used.
            pub fn mass_reshuffle() -> usize {
                let (mut g, mut d) = table();
                let at_mark = g.clone();
                // Every slot list is built before arming (REVIEW-220 F8).
                let froms: Vec<Vec<u16>> = (0..$n as usize)
                    .map(|s| {
                        let mut from: Vec<u16> = g.zone_slots(zone::hand(s)).to_vec();
                        from.extend_from_slice(g.zone_slots(zone::graveyard(s)));
                        from
                    })
                    .collect();
                let armed = gx_alloc::check::arm();
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                for (s, from) in froms.iter().enumerate() {
                    assert_eq!(from.len(), 60);
                    for &slot in from {
                        mv(&mut g, &mut d, slot, zone::library(s), Cause::Effect);
                    }
                    let before = g.mark_buffer.head();
                    let ev = Event::shuffle(1, s as u8, 0, SourceFlag::Rng);
                    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                    assert_eq!(g.mark_buffer.head() - before, SHUFFLE_99);
                    for _ in 0..7 {
                        let top = g.zone_slots(zone::library(s))[0];
                        let ev = Event::draw(1, s as u8, g.obj(top).unwrap().to_u32());
                        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                    }
                }
                let used = g.mark_buffer.head();
                assert_eq!(used, $n * RESHUFFLE_SEAT);
                let left = SPELL + undo_control(S) + FULL_MARKS;
                assert!(g.mark_buffer.free() >= left);
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
                assert_eq!(armed.disarm(), 0, "the worst case allocates nothing");
                assert!(*g == *at_mark, "rollback is byte-equal");
                used
            }

            /// A board wipe of 10 permanents a seat under one mark; returns the
            /// record bytes its moves used.
            pub fn board_wipe() -> usize {
                let (mut g, mut d) = table();
                let field = zone::battlefield($n);
                for s in 0..$n as usize {
                    let lib: Vec<u16> = g.zone_slots(zone::library(s))[..10].to_vec();
                    for slot in lib {
                        let o = g.obj(slot).unwrap().to_u32();
                        let ev = Event::zone_move(0, o, pack_dest(field, Pos::Bottom), Cause::Play);
                        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                    }
                }
                let at_mark = g.clone();
                let dying: Vec<u16> = g.zone_slots(field).to_vec();
                assert_eq!(dying.len(), 10 * $n);
                let armed = gx_alloc::check::arm();
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                for &slot in &dying {
                    let owner = (slot / 99) as usize;
                    mv(&mut g, &mut d, slot, zone::graveyard(owner), Cause::Destroy);
                }
                let used = g.mark_buffer.head();
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
                assert_eq!(armed.disarm(), 0, "the worst case allocates nothing");
                assert!(*g == *at_mark, "rollback is byte-equal");
                used
            }

            /// The same wipe with every record *measured* (REVIEW-main-c078104 F36):
            /// 10 permanents a seat die (a `ZoneMove` each), four watchers a seat
            /// that also die see the other nine leave (the sizing wipe: 36 pending
            /// records a seat, each with a subject and a source image, the
            /// first holder of an image taking a row and every later one a
            /// reference), plus 4 more records a seat to make the ledger's 40, and
            /// 5 tokens a seat cease. Returns (journal bytes, LKI row writes, shared
            /// reference writes, pending-row writes, ceases) as emitted.
            pub fn measured_wipe() -> (usize, usize, usize, usize, usize, [[usize; 3]; 2]) {
                let (mut g, mut d) = table();
                let field = zone::battlefield($n);
                for s in 0..$n as usize {
                    let lib: Vec<u16> = g.zone_slots(zone::library(s))[..10].to_vec();
                    for slot in lib {
                        let o = g.obj(slot).unwrap().to_u32();
                        let ev = Event::zone_move(0, o, pack_dest(field, Pos::Bottom), Cause::Play);
                        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                    }
                }
                // Five tokens a seat, made on the battlefield (111.1).
                let base = $n as u16 * 99;
                for i in 0..5 * $n as u16 {
                    let ev = Event::zone_move(
                        0,
                        (base + i) as u32,
                        pack_dest(field, Pos::Bottom),
                        Cause::Create,
                    )
                    .with_b(2000 + i as u32 | ((i as u32 / 5) << 24))
                    .with_flags(1);
                    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                }
                let at_mark = g.clone();
                let dying: Vec<u32> = g.zone_slots(field)[..10 * $n]
                    .iter()
                    .map(|&s| g.obj(s).unwrap().to_u32())
                    .collect();
                let tokens: Vec<u32> = (0..5 * $n as u16)
                    .map(|i| g.obj(base + i).unwrap().to_u32())
                    .collect();
                let armed = gx_alloc::check::arm();
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                let mut shapes = [[0usize; 3]; 2];
                let (mut lki_rows, mut refs, mut pends) = (0, 0, 0);
                let mut w = [0u16; 128];
                let mut seen = [false; 128];
                for s in 0..$n {
                    for watcher in 0..4usize {
                        for other in 0..10usize {
                            let (src, sub) = (s * 10 + watcher, s * 10 + other);
                            let p = Pending {
                                source: dying[src],
                                subject: dying[sub],
                                ability: 1,
                                source_lki: NO_LKI,
                                subject_lki: NO_LKI,
                                ..Pending::ZERO
                            };
                            assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
                            // The subject's image, then the source's unless it is the subject.
                            let own = src == sub;
                            let imgs: &[usize] = if own { &[sub] } else { &[sub, src] };
                            for (k, &o) in imgs.iter().enumerate() {
                                let at = TRIG_RECORD_WORDS + k * TRIG_LKI_WORDS;
                                w[at..at + TRIG_LKI_WORDS].fill(o as u16 + 1);
                            }
                            let n = TRIG_RECORD_WORDS + imgs.len() * TRIG_LKI_WORDS;
                            let cause = if own {
                                pend::SUBJECT_LKI | pend::SOURCE_IS_SUBJECT
                            } else {
                                pend::SUBJECT_LKI | pend::SOURCE_LKI
                            };
                            let before = g.mark_buffer.head();
                            let ev = Event::new(EventKind::TriggerPend, 1).with_cause(cause);
                            emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &w[..n]).unwrap();
                            let fresh = imgs.iter().filter(|&&o| !seen[o]).count();
                            let cost = g.mark_buffer.head() - before;
                            // One cost per (images, fresh rows) shape.
                            let shape = &mut shapes[imgs.len() - 1][fresh];
                            assert!(
                                *shape == 0 || *shape == cost,
                                "a record's cost is fixed by its shape"
                            );
                            *shape = cost;
                            for &o in imgs {
                                if seen[o] {
                                    refs += 1;
                                } else {
                                    seen[o] = true;
                                    lki_rows += 1;
                                }
                            }
                            pends += 1;
                        }
                    }
                }
                // The deaths (a move each), after the pends took their images.
                for (i, &o) in dying.iter().enumerate() {
                    let ev = Event::zone_move(
                        1,
                        o,
                        pack_dest(zone::graveyard(i / 10), Pos::Bottom),
                        Cause::Destroy,
                    );
                    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                }
                for &o in &tokens {
                    let ev = Event::zone_move(
                        1,
                        o,
                        pack_dest(gx_state::zone::NONE, Pos::Bottom),
                        Cause::Cease,
                    );
                    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                }
                let used = g.mark_buffer.head();
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
                assert_eq!(armed.disarm(), 0, "the worst case allocates nothing");
                assert!(*g == *at_mark, "rollback is byte-equal");
                (used, lki_rows, refs, pends, tokens.len(), shapes)
            }
        }
    };
}

cases!(n4, 4);
cases!(n8, 8);

/// The wipe's arithmetic at N seats and S slots (01): the spell, 10 deaths a
/// seat with their LKI writes (104 + 88 B), 40 `TriggerPend` rows a seat (80 B
/// each), 5 token ceases a seat, and the control stack below the mark.
/// This is the ledger's *stated* arithmetic (88 B an LKI write, 80 B a
/// `TriggerPend`), kept so the doc's figure stays pinned; the wipe measured from
/// emitted records is `measured_wipe_fits_one_undo_mark`, which is larger.
const fn wipe(n: usize, s: usize) -> usize {
    SPELL + 10 * n * (MOVE + 88) + 40 * n * 80 + 5 * n * MOVE + undo_control(s)
}

#[test]
fn record_costs_are_the_ledgers() {
    assert_eq!(RESHUFFLE_SEAT, 10_288);
    assert_eq!(undo_control(n4::S), 4_024);
    assert_eq!(undo_control(n8::S), 7_984);
    assert_eq!(MarkBuffer::<MARK_BUFFER_BYTES>::CAPACITY, 45_496);
    assert_eq!(n4::MARK_BYTES, MARK_BUFFER_BYTES);
    assert_eq!(n8::MARK_BYTES, 90_624);
    assert_eq!(n4::MARK_BYTES % 64, 0);
    assert_eq!(n8::MARK_BYTES % 64, 0);
    assert_eq!(n4::capacity(), 45_496);
    assert_eq!(n8::capacity(), 90_616);
}

/// Four seats: 4 x 10,288 = 41,152 B under one mark, which leaves 4,344 B for
/// the spell's move and LKI (192 B), the control stack below the mark
/// (4,016 B), four `Full` marks (96 B) and 40 B of rounding.
#[test]
fn mass_reshuffle_fits_one_undo_mark() {
    assert_eq!(n4::mass_reshuffle(), 41_152);
    assert_eq!(n4::capacity() - 41_152, 192 + 4_016 + 96 + 40);
}

/// Eight seats hold their own worst case: 8 x 10,288 = 82,304 B under one
/// mark, past the u16 cursor's 65,535, plus 192 + 7,976 + 96 B (D17).
#[test]
fn eight_seats_hold_their_mass_reshuffle() {
    assert_eq!(n8::mass_reshuffle(), 82_304);
    assert_eq!(n8::capacity() - 82_304, 192 + 7_976 + 96 + 48);
}

/// A board wipe of 40 permanents at four seats journals 4,160 B of moves; with
/// the LKI writes, 160 `TriggerPend` rows and 20 token ceases of 01's
/// arithmetic it is 26,776 B, under the reshuffle. At eight seats, 80
/// permanents: 8,320 B of moves, 53,296 B in all (48-byte turn plan, F26).
#[test]
fn board_wipe_moves_fit_one_undo_mark() {
    assert_eq!(n4::board_wipe(), 40 * MOVE);
    assert_eq!(n8::board_wipe(), 80 * MOVE);
    assert_eq!(wipe(4, n4::S), 26_776);
    assert_eq!(wipe(8, n8::S), 53_296);
    assert!(wipe(4, n4::S) <= n4::capacity());
    assert!(wipe(8, n8::S) <= n8::capacity());
}

/// REVIEW-main-c078104 F36: the wipe measured from emitted events. A
/// `TriggerPend` row journals 120 B with one image and 192 B with two (the
/// record, its free word and trigger record, and 72 B for each image row it
/// takes a reference on); the first holder of an image adds 16 B for the free
/// word. The ledger's stated 80 B a pending row and 88 B an LKI write were
/// arithmetic from before those folds landed. Measured, the four-seat wipe is
/// 36,448 B with the control stack (4,024 B) under the 45,496 B buffer, not
/// 26,776 B; at eight seats 72,896 B + 7,984 B under 90,616 B.
#[test]
fn measured_wipe_fits_one_undo_mark() {
    let (used, rows, refs, pends, ceases, shapes) = n4::measured_wipe();
    assert_eq!((rows, pends, ceases), (40, 160, 20));
    assert_eq!(shapes, [[120, 136, 0], [192, 208, 0]]);
    assert_eq!(refs, 264);
    // 40 deaths and 20 ceases are a move each; 16 records name one image,
    // 144 two; each of the 40 images is first held once (+16 B).
    assert_eq!(used, 60 * MOVE + 16 * 120 + 144 * 192 + 40 * 16);
    assert!(used + undo_control(n4::S) <= n4::capacity());
    let (used8, rows8, _, pends8, ceases8, shapes8) = n8::measured_wipe();
    assert_eq!((rows8, pends8, ceases8), (80, 320, 40));
    assert_eq!(shapes8, shapes);
    assert!(used8 + undo_control(n8::S) <= n8::capacity());
    assert_eq!(used8, 2 * used);
}
