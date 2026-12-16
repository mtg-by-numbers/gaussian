//! Canonicalization of `seat_facts.ring_bearer` and `facts`, and pre-write
//! validation of `facts[slot_high..]` (issue #1456 items 3, 4, 5; HLD 01, HLD 12).

gx_alloc::install!();

use gx_blob::codec::{blob_hash, hash};
use gx_blob::schema::d12_state_blob::BlobHeader;
use gx_blob::schema::{self, Section, frame};
use gx_blob::{CodecError, StoreCodec};
use gx_state::event::{Event, EventKind as K, designation as des, emit};
use gx_state::facts;
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// Payload start offset of section `name`.
fn payload_start(sections: &[Section], name: &str) -> usize {
    let mut at = BlobHeader::SIZE;
    for s in sections {
        let start = at + frame::SIZE;
        if s.name == name {
            return start;
        }
        at = start + s.bytes;
    }
    panic!("section `{name}` not found in layout");
}

/// Re-seals a mutated blob's hash so `check_blob` accepts it.
fn reseal(blob: &mut [u8]) {
    let (head, body) = blob.split_at(BlobHeader::SIZE);
    let digest = blob_hash(head, body).to_le_bytes();
    let at = core::mem::offset_of!(BlobHeader, hash);
    blob[at..at + 16].copy_from_slice(&digest);
}

/// Extracts the 16-byte header hash from an encoded blob.
fn header_hash(blob: &[u8]) -> [u8; 16] {
    let at = core::mem::offset_of!(BlobHeader, hash);
    blob[at..at + 16].try_into().unwrap()
}

macro_rules! suite {
    ($m:ident, $n:literal) => {
        mod $m {
            use super::*;
            use gx_blob::canon::$m::{Work, canon};
            use gx_state::store::$m;

            type St = $m::Store;
            type Dv = $m::Derived;
            const N: usize = $n;
            const BF: u8 = zone::battlefield(N);

            fn em(g: &mut St, d: &mut Dv, ev: Event) {
                emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
            }

            fn create_bf(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: usize) {
                let ev = Event::zone_move(0, slot, pack_dest(BF, Pos::Bottom), Cause::Create)
                    .with_b(card | (owner as u32) << 24);
                em(g, d, ev);
            }

            fn obj(g: &St, slot: u16) -> u32 {
                g.obj(slot).unwrap().to_u32()
            }

            fn designate_ring_bearer(g: &mut St, d: &mut Dv, seat: u8, slot: u16) {
                let ev = Event::new(K::Designate, 1)
                    .with_seat(seat)
                    .with_c(u32::from(des::RING_BEARER) | (u32::from(slot + 1) << 8));
                em(g, d, ev);
            }

            fn designate_monstrous(g: &mut St, d: &mut Dv, slot: u16) {
                let ev = Event::new(K::Designate, 1)
                    .with_a(obj(g, slot))
                    .with_c(u32::from(des::MONSTROUS));
                em(g, d, ev);
            }

            fn canon_export(g: &St) -> (Vec<u8>, Vec<usize>) {
                let mut w = Box::new(Work::ZERO);
                let mut out = Box::new(St::EMPTY);
                let mut buf = vec![0u8; St::BYTES];
                let armed = gx_alloc::check::arm();
                let c = canon(g, &mut w, &mut out).unwrap();
                let n = c.encode(&mut buf).unwrap();
                assert_eq!(armed.disarm(), 0, "canon and encode allocate nothing");
                buf.truncate(n);
                let cix = (0..$m::S).map(|s| w.cix(s).unwrap()).collect();
                (buf, cix)
            }

            pub(super) fn run_canon_rewrites_and_refines_ring_bearer() {
                let mut swapped = false;
                for (card0, card1, rb_slot) in [(20u32, 10u32, 0u16), (10u32, 20u32, 1u16)] {
                    let rb_card = if rb_slot == 0 { card0 } else { card1 };
                    let other_card = if rb_slot == 0 { card1 } else { card0 };
                    let mut g = Box::new(St::EMPTY);
                    let mut d = Box::new(Dv::ZERO);
                    create_bf(&mut g, &mut d, 0, card0, 0);
                    create_bf(&mut g, &mut d, 1, card1, 0);
                    designate_ring_bearer(&mut g, &mut d, 0, rb_slot);
                    assert_eq!(g.seat_facts[0].ring_bearer, rb_slot + 1);

                    let (blob, cix) = canon_export(&g);
                    if cix[usize::from(rb_slot)] != usize::from(rb_slot) {
                        swapped = true;
                    }

                    let mut decoded = Box::new(St::EMPTY);
                    let armed = gx_alloc::check::arm();
                    decoded.decode(&blob).unwrap();
                    assert_eq!(armed.disarm(), 0, "decode allocates nothing");

                    let rb = decoded.seat_facts[0].ring_bearer;
                    assert_eq!(
                        rb,
                        (cix[usize::from(rb_slot)] + 1) as u16,
                        "ring_bearer must be rewritten to card {rb_card}'s canonical slot + 1"
                    );
                    assert_eq!(
                        u32::from(decoded.slots[usize::from(rb - 1)].card),
                        rb_card,
                        "decoded ring_bearer must point to card {rb_card}, not card {other_card}"
                    );
                    assert_eq!(decoded.seat_facts[1].ring_bearer, 0);
                }
                assert!(
                    swapped,
                    "one of the two slot placements must move the ring-bearer to a new CIx"
                );
            }

            pub(super) fn run_canon_ring_bearer_permutation_invariant() {
                let make = |rb_slot: u16| {
                    let mut g = Box::new(St::EMPTY);
                    let mut d = Box::new(Dv::ZERO);
                    create_bf(&mut g, &mut d, 0, 500, 0);
                    create_bf(&mut g, &mut d, 1, 500, 0);
                    g.slots[1].timestamp = g.slots[0].timestamp;
                    designate_ring_bearer(&mut g, &mut d, 0, rb_slot);
                    canon_export(&g)
                };

                let (blob_a, _) = make(0);
                let (blob_b, _) = make(1);
                assert_eq!(
                    header_hash(&blob_a),
                    header_hash(&blob_b),
                    "ring_bearer canonical blob header hashes must be permutation-invariant"
                );
                assert_eq!(
                    hash(&blob_a),
                    hash(&blob_b),
                    "ring_bearer canonical blob hashes must be permutation-invariant"
                );
                assert_eq!(
                    blob_a, blob_b,
                    "ring_bearer canonical blobs must be byte-identical across slot permutations"
                );
            }

            pub(super) fn run_canon_facts_word_is_permutation_invariant() {
                let make = |monstrous_slot: u16| {
                    let mut g = Box::new(St::EMPTY);
                    let mut d = Box::new(Dv::ZERO);
                    create_bf(&mut g, &mut d, 0, 500, 0);
                    create_bf(&mut g, &mut d, 1, 500, 0);
                    g.slots[1].timestamp = g.slots[0].timestamp;
                    designate_monstrous(&mut g, &mut d, monstrous_slot);
                    assert_eq!(
                        g.facts[usize::from(monstrous_slot)],
                        facts::MONSTROUS.mask()
                    );
                    assert_eq!(g.facts[usize::from(1 - monstrous_slot)], 0);
                    canon_export(&g)
                };

                let (blob_a, _) = make(0);
                let (blob_b, _) = make(1);
                assert_eq!(
                    header_hash(&blob_a),
                    header_hash(&blob_b),
                    "facts word canonical blob header hashes must be permutation-invariant"
                );
                assert_eq!(
                    hash(&blob_a),
                    hash(&blob_b),
                    "facts word canonical blob hashes must be permutation-invariant"
                );
                assert_eq!(
                    blob_a, blob_b,
                    "facts word canonical blobs must be byte-identical across slot permutations"
                );
            }

            /// The trigger-record sweep's hint is engine bookkeeping (08
            /// "Lifetimes"): it never reaches the canonical blob, so two
            /// game-equal stores whose hint differs give one blob.
            pub(super) fn run_canon_blob_masks_mark_src() {
                let make = |hint: bool| {
                    let mut g = Box::new(St::EMPTY);
                    let mut d = Box::new(Dv::ZERO);
                    create_bf(&mut g, &mut d, 0, 500, 0);
                    create_bf(&mut g, &mut d, 1, 501, 0);
                    if hint {
                        g.facts[0] |= facts::MARK_SRC.mask();
                    }
                    canon_export(&g)
                };

                let (plain, _) = make(false);
                let (hinted, _) = make(true);
                assert_eq!(
                    hash(&hinted),
                    hash(&plain),
                    "MARK_SRC must not change the canonical blob hash"
                );
                assert_eq!(hinted, plain, "MARK_SRC must not change the canonical blob");
                let mut decoded = Box::new(St::EMPTY);
                decoded.decode(&hinted).unwrap();
                assert_eq!(decoded.facts[0], 0, "the canonical blob drops the hint");
            }

            pub(super) fn run_canon_live_rules_excl_permutation_invariant() {
                use gx_state::event::emit::ce_flag;
                use gx_state::store::d06_layers::CeRecord;
                let build = |slot_a: u32, slot_b: u32| {
                    let mut g = Box::new(St::EMPTY);
                    let mut d = Box::new(Dv::ZERO);
                    create_bf(&mut g, &mut d, slot_a, 100, 1);
                    create_bf(&mut g, &mut d, slot_b, 100, 1);
                    let excl = obj(&g, slot_a as u16);
                    let mut r = CeRecord::ZERO;
                    r.routine = 7;
                    r.layer = 10;
                    r.set_flags(ce_flag::RULES);
                    r.regs = [excl as u16 as i16, (excl >> 16) as u16 as i16, 1];
                    g.ce[0] = r;
                    g.ce_free[0] &= !1;
                    let mut out = Box::new(St::EMPTY);
                    let mut w = Box::new(Work::ZERO);
                    let c = canon(&g, &mut w, &mut out).unwrap();
                    let mut blob = vec![0u8; St::BYTES];
                    let n = c.encode(&mut blob).unwrap();
                    blob.truncate(n);
                    let mut dec = Box::new(St::EMPTY);
                    dec.decode(&blob).unwrap();
                    let got = u32::from(dec.ce[0].regs[0] as u16)
                        | (u32::from(dec.ce[0].regs[1] as u16) << 16);
                    assert_eq!(got & 0xFFFF, w.cix(slot_a as usize).unwrap() as u32);
                    assert_eq!(dec.ce[0].regs[2], 1);
                    blob
                };
                assert_eq!(build(0, 1), build(1, 0));
            }

            pub(super) fn run_decode_rejects_nonzero_facts_past_slot_high() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                create_bf(&mut g, &mut d, 0, 100, 0);
                create_bf(&mut g, &mut d, 1, 101, 0);
                let hi = usize::from(g.header.slot_high);
                assert!(hi < $m::S);

                let mut blob = vec![0u8; St::BYTES];
                let n = g.encode(&mut blob).unwrap();
                blob.truncate(n);

                let start = payload_start(&schema::$m::SECTIONS, "facts");
                blob[start + hi * 8] = 1;
                reseal(&mut blob);

                let mut into = Box::new(St::EMPTY);
                into.header.next_ts = 777;
                let keep = Box::new(*into);

                let armed = gx_alloc::check::arm();
                let res = into.decode(&blob);
                assert_eq!(armed.disarm(), 0, "rejected decode allocates nothing");
                assert_eq!(res, Err(CodecError::SlotHigh { slot: hi }));
                assert!(
                    *into == *keep,
                    "refused blob must leave destination unchanged"
                );
            }
        }
    };
}

suite!(n4, 4);
suite!(n8, 8);

#[test]
fn canon_rewrites_and_refines_ring_bearer() {
    n4::run_canon_rewrites_and_refines_ring_bearer();
    n8::run_canon_rewrites_and_refines_ring_bearer();
}

#[test]
fn canon_ring_bearer_permutation_invariant() {
    n4::run_canon_ring_bearer_permutation_invariant();
    n8::run_canon_ring_bearer_permutation_invariant();
}

#[test]
fn canon_facts_word_is_permutation_invariant() {
    n4::run_canon_facts_word_is_permutation_invariant();
    n8::run_canon_facts_word_is_permutation_invariant();
}

#[test]
fn canon_blob_masks_mark_src() {
    n4::run_canon_blob_masks_mark_src();
    n8::run_canon_blob_masks_mark_src();
}

#[test]
fn canon_live_rules_excl_permutation_invariant() {
    n4::run_canon_live_rules_excl_permutation_invariant();
    n8::run_canon_live_rules_excl_permutation_invariant();
}

#[test]
fn decode_rejects_nonzero_facts_past_slot_high() {
    n4::run_decode_rejects_nonzero_facts_past_slot_high();
    n8::run_decode_rejects_nonzero_facts_past_slot_high();
}
