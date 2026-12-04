//! The facts registry (`gx_state::facts`, D-ARCH1): its containers tile the
//! 64-bit word, single bits sit inside `opt` and `desig`, designation ids are
//! unique, the seat fields tile the 16-byte record, and the registry agrees
//! with the generated `SlotFacts` and `SeatFacts` records.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Facts word and seat facts".

gx_alloc::install!();

use gx_state::event::designation as des;
use gx_state::facts::{self, CARRY_MASK, Field, OBJECT, SEAT};
use gx_state::store::d01_store_identity_zones::{SeatFacts, SlotFacts};

/// The containers, in word order, with whether a stack-to-battlefield move
/// carries them.
const CONTAINERS: [(&str, Field); 9] = [
    ("alt", facts::ALT),
    ("zone", facts::ZONE),
    ("opt", facts::OPT),
    ("spent", facts::SPENT),
    ("reserve_spent", facts::SPENT_RESERVE),
    ("ref_seat", facts::REF_SEAT),
    ("echo_seat", facts::ECHO_SEAT),
    ("desig", facts::DESIG),
    ("reserve", facts::RESERVE),
];

fn mask(f: Field) -> u64 {
    (((1u128 << f.width) - 1) as u64) << f.shift
}

#[test]
fn containers_tile_the_word() {
    let mut seen = 0u64;
    for (name, f) in CONTAINERS {
        assert_eq!(seen & mask(f), 0, "{name} overlaps");
        seen |= mask(f);
    }
    assert_eq!(seen, u64::MAX);
}

#[test]
fn carry_mask_is_the_union_of_the_carried_containers() {
    let union = CONTAINERS
        .iter()
        .filter(|(_, f)| f.carry)
        .fold(0, |m, (_, f)| m | mask(*f));
    assert_eq!(union, CARRY_MASK);
    assert_eq!(CARRY_MASK, 0x0FFF_FFFF);
}

#[test]
fn single_bits_lie_in_opt_or_desig_and_do_not_overlap() {
    let bits = [
        facts::GIFT,
        facts::BARGAINED,
        facts::EVIDENCE,
        facts::CASUALTY,
        facts::OFFSPRING,
        facts::BUYBACK,
        facts::MONSTROUS,
        facts::RENOWNED,
        facts::SUSPECTED,
        facts::UNEARTHED,
        facts::ECHO_ASKED,
        facts::EXHAUSTED_0,
        facts::EXHAUSTED_1,
        facts::TRIBUTE_PAID,
        facts::DOOR_0,
        facts::DOOR_1,
        facts::PHASED_INDIRECT,
    ];
    let mut seen = 0u64;
    for b in bits {
        assert_eq!(b.width, 1);
        let m = mask(b);
        assert!(
            m & (mask(facts::OPT) | mask(facts::DESIG)) == m,
            "{b:?} outside opt and desig"
        );
        assert_eq!(seen & m, 0, "{b:?} overlaps");
        seen |= m;
        assert_eq!(b.carry, m & mask(facts::OPT) != 0);
    }
}

const _: () =
    assert!(facts::MARK_SRC.shift == 48 && facts::MARK_SRC.width == 1 && !facts::MARK_SRC.carry);

#[test]
fn mark_src_is_an_uncarried_reserve_hint() {
    let m = mask(facts::MARK_SRC);
    assert_eq!(m & mask(facts::RESERVE), m, "MARK_SRC outside reserve");
    assert_eq!(m & CARRY_MASK, 0, "MARK_SRC is not carried by a zone move");
}

#[test]
fn designation_ids_are_unique_and_appended() {
    let mut ids: Vec<u8> = OBJECT.iter().map(|e| e.id).collect();
    ids.extend(SEAT.iter().map(|e| e.id));
    let existing = [
        des::MONARCH,
        des::INITIATIVE,
        des::CITYS_BLESSING,
        des::SPEED,
        des::CMDR_RETURN,
        des::COMMANDER,
        des::PROTECTOR,
    ];
    for id in &ids {
        assert!(*id >= 12, "id {id} collides with an earlier designation");
        assert!(!existing.contains(id));
    }
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "duplicate designation id");
    assert!(!ids.contains(&14), "id 14 is reserved for suspected");
    assert_eq!(sorted.first(), Some(&12));
    assert_eq!(sorted.last(), Some(&42));
    for id in &ids {
        assert!(facts::object_entry(*id).is_some() != facts::seat_entry(*id).is_some());
    }
}

#[test]
fn seat_fields_tile_the_record() {
    // The one reserve range: `reserve` at 14.
    let mut covered = [false; 16];
    for (off, len) in facts::SEAT_RESERVE
        .iter()
        .copied()
        .chain(SEAT.iter().map(|e| (e.offset, e.bytes)))
    {
        for b in off..off + len {
            assert!(!covered[usize::from(b)], "byte {b} is claimed twice");
            covered[usize::from(b)] = true;
        }
    }
    assert!(
        covered.iter().all(|c| *c),
        "every byte of the record is named"
    );
}

/// A word with only container `f` all ones, seen as the generated record.
fn slot_facts(w: u64) -> SlotFacts {
    let b = w.to_le_bytes();
    SlotFacts {
        bits_alt: b[0],
        opt: b[1],
        bits_spent: b[2],
        bits_ref_seat: b[3],
        desig: u16::from_le_bytes([b[4], b[5]]),
        reserve: u16::from_le_bytes([b[6], b[7]]),
    }
}

#[test]
fn the_registry_matches_the_generated_slot_facts_record() {
    assert_eq!(SlotFacts::SIZE, 8);
    for (name, f) in CONTAINERS {
        let ones = (1u64 << f.width) - 1;
        let r = slot_facts(facts::put(0, f, ones));
        let got = [
            ("alt", u64::from(r.alt())),
            ("zone", u64::from(r.zone())),
            ("opt", u64::from(r.opt)),
            ("spent", u64::from(r.spent())),
            ("reserve_spent", u64::from(r.reserve_spent())),
            ("ref_seat", u64::from(r.ref_seat())),
            ("echo_seat", u64::from(r.echo_seat())),
            ("desig", u64::from(r.desig)),
            ("reserve", u64::from(r.reserve)),
        ];
        for (n, v) in got {
            assert_eq!(
                v,
                if n == name { ones } else { 0 },
                "container {name}, field {n}"
            );
        }
        assert_eq!(facts::get(facts::put(0, f, ones), f), ones);
    }
}

#[test]
fn the_registry_matches_the_generated_seat_facts_record() {
    use gx_state::store::d01_store_identity_zones::seat_facts_at as at;
    assert_eq!(SeatFacts::SIZE, 16);
    let offsets = [
        (des::TURNS_TAKEN, at::TURNS_TAKEN),
        (des::RING_BEARER, at::RING_BEARER),
        (des::RING_LEVEL, at::RING_LEVEL),
        (des::ROOM, at::ROOM),
        (des::DUNGEON, at::DUNGEON),
        (des::DUNGEONS_DONE, at::DUNGEONS_DONE),
        (des::START_LIFE, at::START_LIFE),
        (des::EXPERIENCE, at::EXPERIENCE),
        (des::TICKETS, at::TICKETS),
    ];
    assert_eq!(offsets.len(), SEAT.len());
    for (id, off) in offsets {
        let e = facts::seat_entry(id).unwrap();
        assert_eq!(usize::from(e.offset), off, "seat field {id}");
        let mut rec = SeatFacts::ZERO;
        let bytes = facts::seat_facts_to_bytes(&rec);
        let mut b = bytes;
        for k in 0..usize::from(e.bytes) {
            b[usize::from(e.offset) + k] = 0xFF;
        }
        rec = facts::seat_facts_from_bytes(&b);
        let ones = if e.bytes == 1 { 0xFF } else { 0xFFFF };
        let all = [
            (des::TURNS_TAKEN, u32::from(rec.turns_taken)),
            (des::RING_BEARER, u32::from(rec.ring_bearer)),
            (des::RING_LEVEL, u32::from(rec.ring_level)),
            (des::ROOM, u32::from(rec.room)),
            (des::DUNGEON, u32::from(rec.dungeon)),
            (des::DUNGEONS_DONE, u32::from(rec.dungeons_done)),
            (des::START_LIFE, u32::from(rec.start_life)),
            (des::EXPERIENCE, u32::from(rec.experience)),
            (des::TICKETS, u32::from(rec.tickets)),
        ];
        for (other, v) in all {
            assert_eq!(
                v,
                if other == id { ones } else { 0 },
                "field {id}, view {other}"
            );
        }
        assert_eq!(rec.reserve, 0);
    }
}
