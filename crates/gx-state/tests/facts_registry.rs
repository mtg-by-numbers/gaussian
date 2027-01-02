//! The facts registry (`gx_state::facts`, D-ARCH1): its containers tile the
//! 64-bit word, single bits sit inside `opt` and `desig`, designation ids are
//! unique, the seat fields tile the 16-byte record, and the registry agrees
//! with the generated `SlotFacts` and `SeatFacts` records.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Facts word and seat facts".

gx_alloc::install!();

use gx_state::event::Event;
use gx_state::event::{EventKind as K, designation as des, emit, open_mark, rollback};
use gx_state::facts::{self, At, CARRY_MASK, Field, OBJECT, SEAT};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::{SeatFacts, SlotFacts};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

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
        facts::OWN_FLASH,
        facts::CAST_BY_OTHER,
        facts::HARNESSED,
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
        facts::PREPARED,
        facts::PHASE_IN_AFTER_LEAVER,
        facts::SADDLED,
        facts::HELD_WHILE_OUT,
    ];
    let carried = mask(facts::OPT) | mask(facts::SPENT_RESERVE);
    let mut seen = 0u64;
    for b in bits {
        assert_eq!(b.width, 1);
        let m = mask(b);
        assert!(
            m & (carried | mask(facts::DESIG)) == m,
            "{b:?} outside opt, reserve_spent and desig"
        );
        assert_eq!(seen & m, 0, "{b:?} overlaps");
        seen |= m;
        assert_eq!(b.carry, m & carried != 0);
    }
}

/// The first bit that `fields` hold twice or not at all.
fn untiled(fields: &[Field]) -> Option<u32> {
    let mut seen = 0u64;
    for f in fields {
        if seen & mask(*f) != 0 {
            return Some((seen & mask(*f)).trailing_zeros());
        }
        seen |= mask(*f);
    }
    (seen != u64::MAX).then(|| seen.trailing_ones())
}

/// Every bit of the word has one owner: a designation, a field with no id or the list of free bits. A fact that takes a free bit leaves that list.
#[test]
fn every_bit_of_the_word_is_given_once_or_free() {
    let mut all: Vec<Field> = OBJECT.iter().map(|e| e.field).collect();
    all.extend(facts::NO_ID);
    all.extend(facts::FREE);
    assert_eq!(untiled(&all), None);
    for f in &all {
        let carried = mask(*f) & CARRY_MASK;
        assert_eq!(carried, if f.carry { mask(*f) } else { 0 }, "{f:?}");
    }
    // A bit given twice, and a bit that nothing names.
    let held = facts::HELD_WHILE_OUT;
    let mut twice = all.clone();
    twice.push(held);
    assert_eq!(untiled(&twice), Some(46));
    all.retain(|f| *f != held);
    assert_eq!(untiled(&all), Some(46));
}

/// A `Field` constant that no list of the registry names would pass the test above while its bit stood as free. Each is
/// named by `OBJECT` or `NO_ID`, or is a view: a container of [`CONTAINERS`] or the byte of the turn's history.
#[test]
fn every_field_constant_stands_in_a_list_of_the_registry() {
    let source = include_str!("../src/facts.rs");
    let list = |name: &str| {
        let from = source.find(&["pub const ", name, ": "].concat()).expect(name);
        let to = source[from..].find("];").expect("the list's end");
        &source[from..from + to]
    };
    let listed = [list("OBJECT"), list("NO_ID")].concat();
    let listed: Vec<&str> = listed
        .split(|c: char| c != '_' && !c.is_ascii_alphanumeric())
        .collect();
    let views = [
        "ALT",
        "ZONE",
        "OPT",
        "SPENT",
        "SPENT_RESERVE",
        "REF_SEAT",
        "ECHO_SEAT",
        "DESIG",
        "RESERVE",
        "TURN_HISTORY",
    ];
    assert_eq!(views.len(), CONTAINERS.len() + 1);
    let missing: Vec<&str> = source
        .lines()
        .filter_map(|l| l.strip_prefix("pub const ")?.split_once(": Field ="))
        .map(|(name, _)| name)
        .filter(|n| !views.contains(n) && !listed.contains(n))
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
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
    assert_eq!(des::SUSPECTED, 14);
    assert_eq!(sorted.first(), Some(&12));
    assert_eq!(sorted.last(), Some(&59));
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
        (des::CONTROLLED_BY, at::CTL_BY),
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
            (des::CONTROLLED_BY, u32::from(rec.ctl_by)),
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

/// CR 723.3a prepared (bit 43, id 43) and CR 702.26n phases in after a departed
/// controller's turn would have begun (bit 44, id 44): battlefield flags in
/// `desig`, not carried across zones.
#[test]
fn prepared_and_phase_in_after_leaver_are_uncarried_battlefield_flags() {
    for (f, bit, id) in [
        (facts::PREPARED, 43u8, 43u8),
        (facts::PHASE_IN_AFTER_LEAVER, 44, 44),
    ] {
        assert_eq!((f.shift, f.width, f.carry), (bit, 1, false));
        assert_eq!(mask(f) & mask(facts::DESIG), mask(f));
        assert_eq!(mask(f) & CARRY_MASK, 0);
        let e = facts::object_entry(id).expect("registered");
        assert_eq!(e.at, At::Battlefield);
        assert!(facts::seat_entry(id).is_none());
    }
    assert_eq!(des::PREPARED, 43);
    assert_eq!(des::PHASE_IN_AFTER_LEAVER, 44);
}

#[test]
fn designate_sets_and_clears_prepared_and_phase_in_after_leaver_and_undoes() {
    type St = n4::Store;
    type Dv = n4::Derived;
    for (f, id) in [
        (facts::PREPARED, des::PREPARED),
        (facts::PHASE_IN_AFTER_LEAVER, des::PHASE_IN_AFTER_LEAVER),
    ] {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(5));
        let mut d = Box::new(Dv::ZERO);
        let mv = Event::zone_move(
            0,
            0,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mv, &[]).unwrap();
        let o = g.obj(0).unwrap().to_u32();
        let snap = *g;
        let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
        let des_ev = |k| Event::new(k, 1).with_a(o).with_c(u32::from(id));
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &des_ev(K::Designate), &[]).unwrap();
        assert_eq!(g.facts[0], mask(f));
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &des_ev(K::Undesignate), &[]).unwrap();
        assert_eq!(g.facts[0], 0);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &des_ev(K::Designate), &[]).unwrap();
        assert_eq!(g.facts[0], mask(f));
        rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "rollback is byte-equal");
    }
}

/// CR 508.7a, 506.4: the declared defending player (bits 49 to 52, id 45) is
/// a value in the reserve, beside `MARK_SRC`, of a permanent or (another meaning, CR 508.5) of an
/// ability on the stack, never carried;
/// `Designate` writes `seat + 1`, `Undesignate` clears it, and a rollback
/// restores the word.
#[test]
fn attacked_seat_is_an_uncarried_battlefield_value_in_the_reserve() {
    let f = facts::ATTACKED_SEAT;
    assert_eq!((f.shift, f.width, f.carry), (49, 4, false));
    assert_eq!(mask(f) & mask(facts::RESERVE), mask(f));
    assert_eq!(mask(f) & mask(facts::MARK_SRC), 0);
    assert_eq!(mask(f) & CARRY_MASK, 0);
    let e = facts::object_entry(des::ATTACKED_SEAT).expect("registered");
    assert!(e.value && e.at == At::StackOrBattlefield && e.field == f);
    assert!(facts::seat_entry(des::ATTACKED_SEAT).is_none());
    type St = n4::Store;
    type Dv = n4::Derived;
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    let mv = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(100);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mv, &[]).unwrap();
    let o = g.obj(0).unwrap().to_u32();
    let snap = *g;
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let ev = |k| {
        Event::new(k, 1)
            .with_a(o)
            .with_c(u32::from(des::ATTACKED_SEAT) | 3 << 8)
    };
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev(K::Designate), &[]).unwrap();
    assert_eq!(facts::get(g.facts[0], f), 3);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev(K::Undesignate), &[]).unwrap();
    assert_eq!(g.facts[0], 0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev(K::Designate), &[]).unwrap();
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "rollback is byte-equal");
    // A seat value past the seat count is refused (four seats: 1 to 4).
    let five = Event::new(K::Designate, 1)
        .with_a(o)
        .with_c(u32::from(des::ATTACKED_SEAT) | 5 << 8);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &five, &[]).is_err());
}

/// CR 120.2a, 120.3, 120.3d, 400.7, 403.4, 508.4, 508.6, 700.10, 701.15a: the
/// five per-object this-turn history flags sit in `RESERVE` bits 53..=57 (ids
/// 46 to 50), are `carry: false` battlefield flags tiled by `TURN_HISTORY`, clear on
/// zone move, survive in the LKI facts spill, and roll back byte-equally.
#[test]
fn turn_history_bits_are_registered_in_reserve_bits_53_to_57() {
    use gx_state::event::emit::{
        NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, lki_row_facts, pend,
        pending_to_bytes,
    };
    use gx_state::journal::Undo;
    use gx_state::store::d08_triggers::Pending;

    let flags = [
        (facts::ENTERED_THIS_TURN, 53u8, des::ENTERED_THIS_TURN, 46u8),
        (
            facts::WAS_DEALT_DAMAGE_THIS_TURN,
            54,
            des::WAS_DEALT_DAMAGE_THIS_TURN,
            47,
        ),
        (
            facts::ATTACKED_THIS_TURN,
            55,
            des::ATTACKED_THIS_TURN,
            48,
        ),
        (
            facts::DEALT_DAMAGE_THIS_TURN,
            56,
            des::DEALT_DAMAGE_THIS_TURN,
            49,
        ),
        (
            facts::ACTIVATED_THIS_TURN,
            57,
            des::ACTIVATED_THIS_TURN,
            50,
        ),
    ];
    let mut union = 0u64;
    for (f, shift, id, want_id) in flags {
        assert_eq!(id, want_id);
        assert_eq!((f.shift, f.width, f.carry), (shift, 1, false));
        let m = mask(f);
        assert_eq!(m & mask(facts::RESERVE), m, "outside reserve");
        assert_eq!(m & mask(facts::MARK_SRC), 0);
        assert_eq!(m & mask(facts::ATTACKED_SEAT), 0);
        assert_eq!(m & CARRY_MASK, 0, "must not carry across zones");
        assert_eq!(union & m, 0, "bits must not overlap");
        union |= m;
        let e = facts::object_entry(id).expect("turn history id registered");
        assert!(!e.value && e.at == At::Battlefield && e.field == f);
        assert!(facts::seat_entry(id).is_none());
    }
    assert_eq!(union, mask(facts::TURN_HISTORY));
    const { assert!(!facts::TURN_HISTORY.carry) };

    type St = n4::Store;
    type Dv = n4::Derived;
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(7));
    let mut d = Box::new(Dv::ZERO);
    let create = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(100);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &create, &[]).unwrap();
    let o = g.obj(0).unwrap().to_u32();

    // Designate, Undesignate, and rollback on each flag.
    for (f, _, id, _) in flags {
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let ev = |k| Event::new(k, 1).with_a(o).with_c(u32::from(id));
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::Designate), &[]).unwrap();
        assert_eq!(g.facts[0], mask(f));
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::Undesignate), &[]).unwrap();
        assert_eq!(g.facts[0], 0);
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::Designate), &[]).unwrap();
        assert_eq!(g.facts[0], mask(f));
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "rollback is byte-equal");
    }

    // Set all five flags, spill into LKI (CR 608.2h), then move to graveyard (CR 400.7).
    for (_, _, id, _) in flags {
        let ev = Event::new(K::Designate, 1).with_a(o).with_c(u32::from(id));
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    assert_eq!(facts::get(g.facts[0], facts::TURN_HISTORY), 0b11111);
    let saved_word = g.facts[0];

    let mut payload = [0u16; TRIG_RECORD_WORDS + TRIG_LKI_WORDS + facts::WORDS];
    let p = Pending {
        source: o,
        subject: o,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut payload));
    payload[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + TRIG_LKI_WORDS].fill(1);
    payload[TRIG_RECORD_WORDS + TRIG_LKI_WORDS..].copy_from_slice(&facts::to_words(saved_word));
    let pend_ev = Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI | pend::SUBJECT_FACTS);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &pend_ev, &payload).unwrap();
    let row = g.pending[0].subject_lki;
    assert_ne!(row, NO_LKI);

    // Move to graveyard: CR 400.7 clears all non-carried bits on the new object,
    // while the LKI facts spill retains all five bits.
    let to_gy = Event::zone_move(
        1,
        o,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Effect,
    );
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &to_gy, &[]).unwrap();
    assert_eq!(g.facts[0], 0, "CR 400.7: zone move clears turn-history bits");
    let spilled = lki_row_facts(&g.lki[usize::from(row)], &g.lki_spill).expect("LKI facts spill");
    assert_eq!(spilled, saved_word, "LKI spill preserves all five bits");
    assert_eq!(facts::get(spilled, facts::TURN_HISTORY), 0b11111);
}

/// `SPLICED` (CR 702.47b) is a 3-bit stack value in the reserve that no zone
/// move carries (CR 400.7) and a copy of the spell takes (CR 707.10).
#[test]
fn spliced_is_a_three_bit_uncarried_stack_value() {
    let f = facts::SPLICED;
    assert_eq!((f.shift, f.width, f.carry), (58, 3, false));
    let m = mask(f);
    assert_eq!(m & mask(facts::RESERVE), m, "outside reserve");
    assert_eq!(m & CARRY_MASK, 0, "must not carry across zones");
    assert_eq!(m & facts::COPY_MASK, m, "a copy has the same texts");
    assert_eq!(des::SPLICED, 52);
    let e = facts::object_entry(des::SPLICED).expect("registered");
    assert!(e.value && e.at == At::Stack && e.field == f);
    assert_eq!(e.max_value(4), 7);
}

/// `ARRIVED` (CR 400.7, 514.2; owner decision 12-16) is a 3-bit graveyard
/// value in the reserve (bits 61-63), neither carried
/// nor copied.
#[test]
fn arrived_is_a_three_bit_uncarried_graveyard_value() {
    let f = facts::ARRIVED;
    assert_eq!((f.shift, f.width, f.carry), (61, 3, false));
    let m = mask(f);
    assert_eq!(m & mask(facts::RESERVE), m, "outside reserve");
    assert_eq!(m & CARRY_MASK, 0, "must not carry across zones");
    assert_eq!(m & facts::COPY_MASK, 0, "a copy has none");
    assert_eq!(m & mask(facts::SPLICED), 0, "overlaps SPLICED");
    assert_eq!(des::ARRIVED, 53);
    let e = facts::object_entry(des::ARRIVED).expect("registered");
    assert!(e.value && e.at == At::Graveyard && e.field == f);
    assert_eq!(e.max_value(4), 7);
}

/// CR 702.171b, 400.7, 514.2: `SADDLED` is an uncarried one-bit battlefield
/// flag at facts bit 45 (id 54), outside `COPY_MASK`.
#[test]
fn saddled_is_an_uncarried_battlefield_flag_at_bit_45() {
    assert_eq!(mask(facts::SADDLED), 1u64 << 45);
    assert_eq!(des::SADDLED, 54);
    assert_eq!(facts::COPY_MASK & mask(facts::SADDLED), 0);
    assert_eq!(facts::CARRY_MASK & mask(facts::SADDLED), 0);
    let e = facts::object_entry(des::SADDLED).expect("registered");
    assert_eq!(mask(e.field), 1u64 << 45);
    // The candidate byte: bits 53 to 57 are bits 0 to 4, and nothing else is in it.
    assert_eq!(facts::turn_history_byte(1u64 << 45), 0);
    assert_eq!(facts::turn_history_byte(0x1F << 53), 0x1F);
    assert_eq!(facts::turn_history_byte(!0), 0x1F);
}

/// CR 701.60a, 400.7, 707.2: `SUSPECTED` is a battlefield flag (id 14) that no zone move carries
/// and no copy takes.
#[test]
fn suspected_is_an_uncarried_battlefield_flag() {
    let m = mask(facts::SUSPECTED);
    assert_eq!((facts::COPY_MASK & m, facts::CARRY_MASK & m), (0, 0));
    let e = facts::object_entry(des::SUSPECTED).expect("registered");
    assert!(!e.value && e.at == At::Battlefield && e.field == facts::SUSPECTED);
}
