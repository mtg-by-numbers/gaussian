//! F33: the blob's open-mark L1 form, the order hook, the header in the
//! hash and the store checks on decode (docs/hld/12-state-blob.md
//! "Decisions": L1 contents; "Invariants and verify": round trip; CR 734.1
//! through D6 and D10). Encode and decode run armed and allocate nothing.

gx_alloc::install!();

use gx_blob::codec::{HASHED_HEADER, blob_hash};
use gx_blob::schema::{self, d12_state_blob::BlobHeader};
use gx_blob::{CodecError, Invalid, ObjectOrder, StoreCodec};
use gx_state::event::{Event, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};

macro_rules! hdr {
    ($f:ident) => {
        core::mem::offset_of!(BlobHeader, $f)
    };
}

/// Twelve cards in seat 0's library and four creatures on the battlefield.
fn game() -> (Box<Store>, Box<Derived>) {
    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(Derived::ZERO);
    for slot in 0..16u32 {
        let z = if slot < 12 {
            zone::library(0)
        } else {
            zone::battlefield(4)
        };
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(slot);
        emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    (g, d)
}

/// Re-seals a hand-edited blob so only the edited fact is wrong.
fn reseal(b: &mut [u8]) {
    let (head, body) = b.split_at(BlobHeader::SIZE);
    let h = blob_hash(head, body).to_le_bytes();
    b[hdr!(hash)..hdr!(hash) + 16].copy_from_slice(&h);
}

/// A blob taken with an undo mark open is L1, carries the mark, decodes
/// into a fresh store, and rolls back there to the blob before the mark
/// (D10: "L1 ... reopens its undo mark"; CR 734.1). Before F33 the encode
/// was refused with `OpenMark`.
#[test]
fn a_blob_with_an_open_mark_round_trips_and_rolls_back() {
    let (mut g, mut d) = game();
    let mut before = vec![0u8; Store::MAX_BYTES];
    let n0 = g.encode(&mut before).unwrap();
    assert_eq!(before[hdr!(level)], schema::LEVEL_L0);
    let m = open_mark::<Undo, (), Store>(&mut g, &()).unwrap();
    for slot in 12..16u32 {
        let r = g.obj(slot as u16).unwrap().to_u32();
        let ev = Event::tap(1, r);
        emit::<Undo, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let (mut l1, mut again) = (vec![0u8; Store::MAX_BYTES], vec![0u8; Store::MAX_BYTES]);
    let mut into = Box::new(Store::EMPTY);
    let armed = gx_alloc::check::arm();
    let n = g.encode(&mut l1).unwrap();
    into.decode(&l1[..n]).unwrap();
    let k = into.encode(&mut again).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(l1[hdr!(level)], schema::LEVEL_L1);
    assert!(n > n0, "the mark section follows the regions");
    assert_eq!(&l1[..n], &again[..k], "re-encoding gives the same bytes");
    assert!(
        *into == *g,
        "the decoded store, mark buffer included, is the source's"
    );
    let mut dd = Box::new(Derived::ZERO);
    rollback::<Undo, (), Store>(&mut into, &mut dd, &mut (), m, &mut [], &[]).unwrap();
    let mut after = vec![0u8; Store::MAX_BYTES];
    let n1 = into.encode(&mut after).unwrap();
    assert_eq!(
        &before[..n0],
        &after[..n1],
        "rollback after import gives blob k-1"
    );
}

/// A malformed mark section is refused and writes nothing.
#[test]
fn a_bad_mark_section_is_refused() {
    let (mut g, _) = game();
    let mut b = vec![0u8; Store::MAX_BYTES];
    let l0_end = g.encode(&mut b).unwrap();
    open_mark::<Undo, (), Store>(&mut g, &()).unwrap();
    let n = g.encode(&mut b).unwrap();
    let mut b = b[..n].to_vec();
    // The cursor's open-mark count (byte 4 of the payload): zero marks.
    let at = l0_end + schema::frame::SIZE + 4;
    b[at] = 0;
    reseal(&mut b);
    let mut into = Box::new(Store::EMPTY);
    assert_eq!(
        into.decode(&b),
        Err(CodecError::Invalid(Invalid::Marks(
            gx_state::journal::WireError::Open(0)
        )))
    );
    assert!(*into == Store::EMPTY);
}

/// Every header field before the hash is hashed (F33): before, a changed
/// object count or card table length decoded as if nothing had changed.
#[test]
fn header_fields_are_in_the_hash() {
    let (g, _) = game();
    let mut b = vec![0u8; Store::MAX_BYTES];
    let n = g.encode(&mut b).unwrap();
    assert_eq!(HASHED_HEADER, hdr!(hash));
    let mut into = Box::new(Store::EMPTY);
    for at in [hdr!(objects), hdr!(card_table_len)] {
        let mut x = b[..n].to_vec();
        x[at] ^= 1;
        assert_eq!(into.decode(&x), Err(CodecError::Hash), "header byte {at}");
    }
    assert!(*into == Store::EMPTY);
}

/// A hashed blob whose store facts disagree is refused before any byte is
/// written (F33): the object count, the level, a card table, the slot
/// high-water mark (which the old decode checked after writing).
#[test]
fn store_facts_are_checked_before_writing() {
    let (g, _) = game();
    let mut b = vec![0u8; Store::MAX_BYTES];
    let n = g.encode(&mut b).unwrap();
    let (mut into, _) = game();
    into.header.next_ts = 777;
    let keep = Box::new(*into);
    let cases: [Case<'_>; 4] = [
        (
            &|x| x[hdr!(objects)] = 3,
            CodecError::Invalid(Invalid::Objects { found: 3, want: 16 }),
        ),
        (&|x| x[hdr!(level)] = 1, CodecError::Invalid(Invalid::Level)),
        (
            &|x| x[hdr!(card_table_len)] = 1,
            CodecError::Invalid(Invalid::CardTable),
        ),
        (
            &|x| {
                // A live-looking byte in the last slot, past the high-water mark.
                let s = &schema::n4::SECTIONS;
                let mut at = BlobHeader::SIZE;
                for sec in s.iter().take_while(|x| x.name != "slots") {
                    at += schema::frame::SIZE + sec.bytes;
                }
                let slots = s.iter().find(|x| x.name == "slots").unwrap();
                at += schema::frame::SIZE + slots.bytes - 1;
                x[at] = 1;
            },
            CodecError::SlotHigh {
                slot: schema::n4::SLOTS - 1,
            },
        ),
    ];
    for (edit, want) in cases {
        let mut x = b[..n].to_vec();
        edit(&mut x);
        reseal(&mut x);
        assert_eq!(into.decode(&x), Err(want));
        assert!(*into == *keep, "{want:?}: a refused blob writes nothing");
    }
}

/// A hand edit of a blob and the error it must give.
type Case<'a> = (&'a dyn Fn(&mut Vec<u8>), CodecError);

/// Two slots swapped.
struct Swap;
impl ObjectOrder for Swap {
    fn slot(&self, cix: usize) -> Option<usize> {
        Some(match cix {
            0 => 1,
            1 => 0,
            c => c,
        })
    }
}

/// A non-identity order is refused until `canon` rewrites references
/// (F33): before, the slot array was permuted and every `ObjRef` and slot
/// index kept naming the old slot.
#[test]
fn a_non_identity_order_is_refused() {
    let (g, _) = game();
    let mut b = vec![0u8; Store::MAX_BYTES];
    assert_eq!(
        g.encode_with(&Swap, &mut b),
        Err(CodecError::Order { cix: 0 })
    );
}

/// The section table of a build before attackers kept their defending player (CR 508.5): the
/// combatant's last two bytes were one reserve word.
fn before_the_defending_seat() -> [schema::Section; schema::n4::COUNT] {
    let z = gx_state::store::d10_combat::Combatant::ZERO;
    let fields = [
        schema::shape_of(&z.obj),
        schema::shape_of(&z.target),
        schema::shape_of(&z.declared_target),
        schema::shape_of(&z.flags),
        schema::shape_of(&z.bits_band),
        schema::shape_of(&0u16),
    ];
    // `Wire::SHAPE` of a record of these fields, in an array.
    let (seed, record, array) = (0xcbf2_9ce4_8422_2325, 0x52, 0x41);
    let shape = fields
        .into_iter()
        .fold(schema::mix(seed, record), schema::mix);
    let mut old = schema::n4::SECTIONS;
    let at = old.iter().position(|s| s.name == "combatants").unwrap();
    old[at].version = schema::fold16(schema::mix(shape, array));
    assert_ne!(old[at].version, schema::n4::SECTIONS[at].version);
    old
}

/// A game saved before that split is refused by the name of its schema and changes nothing, and is
/// not read with a wrong defending player.
#[test]
fn a_blob_from_before_the_defending_seat_is_refused_by_name() {
    let (g, _) = game();
    let mut b = vec![0u8; Store::MAX_BYTES];
    let n = g.encode(&mut b).unwrap();
    b.truncate(n);
    let old = schema::schema_of(&before_the_defending_seat());
    b[hdr!(schema)..hdr!(schema) + 2].copy_from_slice(&old.to_le_bytes());
    reseal(&mut b);
    let mut into = g.clone();
    let want = schema::n4::SCHEMA;
    let refused = into.decode(&b);
    assert_eq!(refused, Err(CodecError::Schema { found: old, want }));
    assert!(*into == *g, "nothing was read");
}
