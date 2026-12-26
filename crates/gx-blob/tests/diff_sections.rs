//! Every non-slot section in `gx_blob::schema::n4::SECTIONS` prints a named
//! line under its facet, and no slot section (`slots`, `free`, `order`,
//! `zones`) prints a section line (docs/hld/12-state-blob.md "Algorithms":
//! diff; #95).

gx_alloc::install!();

use std::collections::BTreeSet;

use gx_blob::canon::n4::{Work as CanonWork, canon};
use gx_blob::codec::blob_hash;
use gx_blob::diff::{Work, diff};
use gx_blob::redact::N4;
use gx_blob::schema::d12_state_blob::BlobHeader;
use gx_blob::schema::{Section, frame};
use gx_blob::{DiffError, Report, StoreCodec};
use gx_state::event::{Event, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::store::n4::{Derived, S, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};

const LABELS: [&str; 2] = ["left", "right"];

fn em(g: &mut Store, d: &mut Derived, ev: Event) {
    emit::<NoJournal, (), Store>(g, d, &mut (), &ev, &[]).unwrap();
}

/// Libraries and hands for four seats, and five creatures on the battlefield.
fn game() -> (Box<Store>, Box<Derived>) {
    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(Derived::ZERO);
    let mut slot = 0u32;
    for s in 0..4usize {
        for (z, k) in [(zone::library(s), 6), (zone::hand(s), 2)] {
            for _ in 0..k {
                let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b((100 + slot) | (s as u32) << 24);
                em(&mut g, &mut d, ev);
                slot += 1;
            }
        }
    }
    for i in 0..5u32 {
        let ev = Event::zone_move(
            0,
            slot,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(700 | (i % 2) << 24);
        em(&mut g, &mut d, ev);
        slot += 1;
    }
    (g, d)
}

/// The canonical blob of `g`.
fn export(g: &Store) -> Vec<u8> {
    let mut w = Box::new(CanonWork::ZERO);
    let mut out = Box::new(Store::EMPTY);
    let mut buf = vec![0u8; Store::BYTES];
    let n = canon(g, &mut w, &mut out)
        .unwrap()
        .encode(&mut buf)
        .unwrap();
    buf.truncate(n);
    buf
}

/// The diff of `a` and `b` as text, armed.
fn run(a: &[u8], b: &[u8], cap: usize) -> (Result<Report, DiffError>, String) {
    let mut w = Box::new(Work::<S>::ZERO);
    let mut out = vec![0u8; cap];
    let armed = gx_alloc::check::arm();
    let r = diff(&N4, a, b, LABELS, &mut w, &mut out);
    assert_eq!(armed.disarm(), 0, "diff allocates nothing");
    let n = match r {
        Ok(rep) => rep.bytes,
        Err(DiffError::Overflow { bytes, .. }) => bytes,
        Err(_) => 0,
    };
    (r, String::from_utf8(out[..n].to_vec()).unwrap())
}

/// Frame offset, payload start, and payload length of section `name`.
fn section_span(blob: &[u8], sections: &[Section], name: &str) -> (usize, usize, usize) {
    let mut at = BlobHeader::SIZE;
    for s in sections {
        let len = u32::from_le_bytes(blob[at + frame::LEN..at + frame::SIZE].try_into().unwrap())
            as usize;
        let start = at + frame::SIZE;
        if s.name == name {
            return (at, start, len);
        }
        at = start + len;
    }
    panic!("section `{name}` not found in layout");
}

/// Re-seals a mutated blob's hash so `check_blob` accepts it (same hash
/// calculation as `gx_blob::codec::seal`).
fn reseal(blob: &mut [u8]) {
    let (head, body) = blob.split_at(BlobHeader::SIZE);
    let hash = blob_hash(head, body).to_le_bytes();
    let at = core::mem::offset_of!(BlobHeader, hash);
    blob[at..at + 16].copy_from_slice(&hash);
}

/// Returns a copy of `base` with byte 0 of section `name` flipped and resealed.
/// For the sparse `pending` section (empty in `base`, mask only), flips bit 0 of
/// the free mask (row 0 becomes live) and appends one zero `Pending` row.
fn flip_section(base: &[u8], name: &str) -> Vec<u8> {
    let (frame_at, start, len) = section_span(base, N4.sections, name);
    let mask_bytes = gx_state::store::mask_words(gx_state::store::n4::PENDING_ROWS) * 4;
    let mut copy = if name == "pending" && len == mask_bytes {
        let row_bytes = gx_state::store::d08_triggers::Pending::SIZE;
        let mut out = base[..frame_at + frame::LEN].to_vec();
        out.extend_from_slice(&((mask_bytes + row_bytes) as u32).to_le_bytes());
        out.extend_from_slice(&base[start..start + len]);
        out[start] ^= 1;
        out.extend(core::iter::repeat_n(0u8, row_bytes));
        out.extend_from_slice(&base[start + len..]);
        out
    } else {
        let mut out = base.to_vec();
        out[start] ^= 1;
        out
    };
    reseal(&mut copy);
    copy
}

/// Every non-slot section in `gx_blob::schema::n4::SECTIONS` and the facet
/// `gx_blob::diff::section_facet` maps it to.
const SECTION_FACETS: &[(&str, &str)] = &[
    ("header", "GAME"),
    ("seats", "SEAT_STATUS"),
    ("seat_facts", "DESIGNATION"),
    ("facts", "DESIGNATION"),
    ("cmd_damage", "CMDR_DAMAGE"),
    ("lki", "LKI"),
    ("lki_free", "LKI"),
    ("lki_spill_pool", "LKI"),
    ("lki_spill", "LKI"),
    ("control", "CONTROL"),
    ("turn_plan", "TURN_PLAN"),
    ("frames", "CONTROL"),
    ("pending", "PENDING"),
    ("delayed", "DELAYED"),
    ("delayed_free", "DELAYED"),
    ("trig_records", "PENDING"),
    ("trig_free", "PENDING"),
    ("shields", "SHIELDS"),
    ("shields_free", "SHIELDS"),
    ("ce", "CE"),
    ("ce_free", "CE"),
    ("locked", "CE"),
    ("locked_free", "CE"),
    ("combat", "COMBAT"),
    ("combatants", "COMBAT"),
    ("block_pairs", "COMBAT"),
    ("targets", "STACK"),
    ("targets_free", "STACK"),
    ("counter_spill", "COUNTERS"),
    ("counter_free", "COUNTERS"),
    ("choices", "STACK"),
    ("choices_free", "STACK"),
    ("links", "LINK"),
    ("links_free", "LINK"),
    ("patches", "CHARS_BASE"),
    ("patches_free", "CHARS_BASE"),
    ("piles", "PILE"),
    ("piles_free", "PILE"),
    ("stickers", "STICKERS"),
    ("stickers_free", "STICKERS"),
    ("history", "HISTORY"),
];

/// Sections that map to `None` in `section_facet` (covered by object lines).
const SLOT_SECTIONS: &[&str] = &["slots", "free", "order", "zones"];

/// Sections whose payload is zero bytes in the n4 layout and cannot be flipped
/// (empty: every n4 store region has a non-zero payload).
const EMPTY: &[(&str, &str)] = &[];

/// Every slot-field facet from I95a (`tests/diff_fields.rs`).
const SLOT_FIELD_FACETS: &[&str] = &[
    "ZONE",
    "INCARNATION",
    "OWNER",
    "DESIGNATION",
    "CONTROLLER",
    "CHARS_BASE",
    "KNOWN",
    "TAPPED",
    "PHASING",
    "FACE_DOWN",
    "COUNTERS",
    "DAMAGE",
    "DEATHTOUCHED",
    "TIMESTAMP",
    "CONTROL_SINCE",
    "ATTACH",
    "COMBAT",
    "STACK",
    "PILE",
    "NEST",
];

/// Every object facet `diff` can emit on slot-section changes: I95a's slot
/// fields plus `ORDER` (object position from `zones` and `order`).
const OBJECT_FACETS: &[&str] = &[
    "ZONE",
    "INCARNATION",
    "ORDER",
    "OWNER",
    "DESIGNATION",
    "CONTROLLER",
    "CHARS_BASE",
    "KNOWN",
    "TAPPED",
    "PHASING",
    "FACE_DOWN",
    "COUNTERS",
    "DAMAGE",
    "DEATHTOUCHED",
    "TIMESTAMP",
    "CONTROL_SINCE",
    "ATTACH",
    "COMBAT",
    "STACK",
    "PILE",
    "NEST",
];

/// Every facet in `gx_state::event::facet::NAMES` that a section or slot field
/// maps to in `gx_blob::diff`.
const MAPPED_FACETS: &[&str] = &[
    "ZONE",
    "INCARNATION",
    "ORDER",
    "LKI",
    "TIMESTAMP",
    "CONTROLLER",
    "CONTROL_SINCE",
    "KNOWN",
    "TAPPED",
    "PHASING",
    "FACE_DOWN",
    "CHARS_BASE",
    "COUNTERS",
    "DAMAGE",
    "DEATHTOUCHED",
    "ATTACH",
    "DESIGNATION",
    "PILE",
    "HISTORY",
    "STACK",
    "CONTROL",
    "TURN_PLAN",
    "COMBAT",
    "CE",
    "SHIELDS",
    "DELAYED",
    "PENDING",
    "LINK",
    "SEAT_STATUS",
    "CMDR_DAMAGE",
    "GAME",
    "OWNER",
    "STICKERS",
    "NEST",
];

/// Facets in `gx_state::event::facet::NAMES` that do not have their own section
/// or slot field in `gx_blob::diff` (folded into coarse byte-compared sections:
/// `seats`, `history`, `turn_plan`, `header`).
const UNMAPPED_FACETS: &[&str] = &[
    "SEAT_COUNTERS",
    "LIFE",
    "LIFE_TALLY",
    "DRAW_TALLY",
    "CAST_TALLY",
    "ACT_LOG",
    "TALLY",
    "POOL",
    "TURN",
    "RNG",
    "TEAM",
    "MARKERS",
    "SEAT_MARKS",
];

fn expected_section_facet(name: &str) -> &'static str {
    SECTION_FACETS
        .iter()
        .find_map(|&(n, f)| (n == name).then_some(f))
        .unwrap_or_else(|| panic!("section `{name}` missing from SECTION_FACETS"))
}

fn collect_non_slot_facets(base: &[u8]) -> BTreeSet<String> {
    let mut printed = BTreeSet::new();
    for s in N4.sections {
        if SLOT_SECTIONS.contains(&s.name) {
            continue;
        }
        let want = expected_section_facet(s.name);
        if s.bytes == 0 {
            continue;
        }
        let copy = flip_section(base, s.name);
        let (r, text) = run(base, &copy, 4096);
        assert!(r.is_ok(), "section `{}`: {r:?}", s.name);
        let prefix = format!("{want} {} (+0):", s.name);
        assert!(
            text.lines().any(|l| l.starts_with(&prefix)),
            "section `{}` expected line starting with `{prefix}`:\n{text}",
            s.name
        );
        for line in text.lines() {
            if let Some(first) = line.split_whitespace().next() {
                printed.insert(first.to_string());
            }
        }
    }
    printed
}

fn collect_slot_section_facets(base: &[u8]) -> BTreeSet<String> {
    let object_facets: BTreeSet<&str> = OBJECT_FACETS.iter().copied().collect();
    let mut printed = BTreeSet::new();
    for &name in SLOT_SECTIONS {
        let copy = flip_section(base, name);
        let (r, text) = run(base, &copy, 16384);
        let rep = r.unwrap_or_else(|e| panic!("slot section `{name}`: {e:?}"));
        if name == "free" {
            assert_eq!(
                rep,
                Report { lines: 0, bytes: 0 },
                "slot section `free` should print no line:\n{text}"
            );
            continue;
        }
        assert!(
            rep.lines > 0,
            "slot section `{name}` expected at least one object line"
        );
        for line in text.lines() {
            let first = line.split_whitespace().next().unwrap_or("");
            assert!(
                object_facets.contains(first),
                "slot section `{name}` printed non-object facet `{first}`:\n{line}"
            );
            let second = line.split_whitespace().nth(1).unwrap_or("");
            assert_ne!(
                second, name,
                "slot section `{name}` printed a section line:\n{line}"
            );
            printed.insert(first.to_string());
        }
    }
    printed
}

#[test]
fn every_section_prints_a_line_under_its_facet() {
    let empty_got: BTreeSet<&str> = N4
        .sections
        .iter()
        .filter(|s| s.bytes == 0)
        .map(|s| s.name)
        .collect();
    let empty_want: BTreeSet<&str> = EMPTY.iter().map(|&(n, _)| n).collect();
    assert_eq!(empty_got, empty_want, "EMPTY must match zero-byte sections");

    let all_sections: BTreeSet<&str> = N4.sections.iter().map(|s| s.name).collect();
    let listed: BTreeSet<&str> = SECTION_FACETS
        .iter()
        .map(|&(n, _)| n)
        .chain(SLOT_SECTIONS.iter().copied())
        .collect();
    assert_eq!(
        all_sections, listed,
        "SECTION_FACETS + SLOT_SECTIONS must equal N4.sections"
    );

    let (g, _) = game();
    let base = export(&g);
    let _ = collect_non_slot_facets(&base);
}

#[test]
fn no_slot_section_prints_a_section_line() {
    let (g, _) = game();
    let base = export(&g);
    let _ = collect_slot_section_facets(&base);
}

#[test]
fn printed_and_slot_field_facets_equal_mapped_names() {
    let (g, _) = game();
    let base = export(&g);

    let mut union: BTreeSet<String> = collect_non_slot_facets(&base);
    union.extend(collect_slot_section_facets(&base));
    union.extend(SLOT_FIELD_FACETS.iter().map(|&s| s.to_string()));

    let mapped: BTreeSet<String> = MAPPED_FACETS.iter().map(|&s| s.to_string()).collect();
    assert_eq!(union, mapped);

    let all_names: BTreeSet<&str> = facet::NAMES.iter().copied().collect();
    let mapped_refs: BTreeSet<&str> = MAPPED_FACETS.iter().copied().collect();
    let unmapped_refs: BTreeSet<&str> = UNMAPPED_FACETS.iter().copied().collect();
    assert!(
        mapped_refs.is_disjoint(&unmapped_refs),
        "MAPPED_FACETS and UNMAPPED_FACETS must not overlap"
    );
    let combined: BTreeSet<&str> = mapped_refs.union(&unmapped_refs).copied().collect();
    assert_eq!(
        combined, all_names,
        "MAPPED_FACETS + UNMAPPED_FACETS must partition gx_state::event::facet::NAMES"
    );
}
