//! Every slot field in `gx_blob::diff::FIELDS` prints a named line under its
//! facet (docs/hld/12-state-blob.md "Algorithms": diff; #95).

gx_alloc::install!();

use std::collections::BTreeSet;

use gx_blob::canon::n4::{Work as CanonWork, canon};
use gx_blob::diff::{Work, diff, field_names};
use gx_blob::redact::N4;
use gx_blob::{DiffError, Report, StoreCodec};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::n4::{Derived, S, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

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

/// How a row changes the object under test.
enum Mutate {
    /// A write to its slot record.
    OnSlot(fn(&mut Slot)),
    /// An event on the store, given the object's slot.
    OnStore(fn(&mut Store, &mut Derived, u16)),
}
use Mutate::{OnSlot, OnStore};

struct Row {
    field: &'static str,
    facet: &'static str,
    mutate: Mutate,
}

/// Live object in `game()` (slot 0 in seat 0's library, incarnation 1).
const OTHER_OBJ: u32 = ObjRef {
    slot: 0,
    incarnation: 1,
}
.to_u32();

/// Every row of `gx_blob::diff::FIELDS`, in `FIELDS` order.
const ROWS: &[Row] = &[
    Row {
        field: "zone",
        facet: "ZONE",
        mutate: OnStore(|g, d, s| {
            // The store's own move, so `order` and `zones` stay consistent.
            let r = g.obj(s).unwrap().to_u32();
            let to = pack_dest(zone::exile(4), Pos::Top);
            em(g, d, Event::zone_move(1, r, to, Cause::Effect));
        }),
    },
    Row {
        field: "incarnation",
        facet: "INCARNATION",
        mutate: OnSlot(|s| s.incarnation = s.incarnation.wrapping_add(1)),
    },
    Row {
        field: "owner",
        facet: "OWNER",
        mutate: OnSlot(|s| s.set_owner(2)),
    },
    Row {
        field: "cmdr",
        facet: "OWNER",
        mutate: OnSlot(|s| s.cmdr = 1),
    },
    Row {
        field: "protector",
        facet: "DESIGNATION",
        mutate: OnSlot(|s| s.cmdr = 1 << 2),
    },
    Row {
        field: "controller",
        facet: "CONTROLLER",
        mutate: OnSlot(|s| s.set_controller(1)),
    },
    Row {
        field: "ctl_base",
        facet: "CONTROLLER",
        mutate: OnSlot(|s| s.ctl_base = 2),
    },
    Row {
        field: "chars_base",
        facet: "CHARS_BASE",
        mutate: OnSlot(|s| s.ctl_base = 0x10),
    },
    Row {
        field: "known",
        facet: "KNOWN",
        mutate: OnSlot(|s| s.known ^= 1),
    },
    Row {
        field: "revealed",
        facet: "KNOWN",
        mutate: OnSlot(|s| s.status |= status::REVEALED),
    },
    Row {
        field: "tapped",
        facet: "TAPPED",
        mutate: OnSlot(|s| s.status |= status::TAPPED),
    },
    Row {
        field: "phased_out",
        facet: "PHASING",
        mutate: OnSlot(|s| s.status |= status::PHASED_OUT),
    },
    Row {
        field: "face_down",
        facet: "FACE_DOWN",
        mutate: OnSlot(|s| s.status |= status::FACE_DOWN),
    },
    Row {
        field: "down",
        facet: "FACE_DOWN",
        mutate: OnSlot(|s| s.down = 1),
    },
    Row {
        field: "card",
        facet: "CHARS_BASE",
        mutate: OnSlot(|s| s.card = 701),
    },
    Row {
        field: "face",
        facet: "CHARS_BASE",
        mutate: OnSlot(|s| s.face = 1),
    },
    Row {
        field: "base",
        facet: "CHARS_BASE",
        mutate: OnSlot(|s| s.base = 1),
    },
    Row {
        field: "status",
        facet: "CHARS_BASE",
        mutate: OnSlot(|s| s.status |= status::FLIPPED),
    },
    Row {
        field: "counters_0",
        facet: "COUNTERS",
        mutate: OnSlot(|s| s.counters_0 = 1 | 2 << 8),
    },
    Row {
        field: "counters_1",
        facet: "COUNTERS",
        mutate: OnSlot(|s| s.counters_1 = 1 | 2 << 8),
    },
    Row {
        field: "counters_2",
        facet: "COUNTERS",
        mutate: OnSlot(|s| s.counters_2 = 1 | 2 << 8),
    },
    Row {
        field: "spill",
        facet: "COUNTERS",
        mutate: OnSlot(|s| s.spill = 0),
    },
    Row {
        field: "damage",
        facet: "DAMAGE",
        mutate: OnSlot(|s| s.damage = 3),
    },
    Row {
        field: "deathtouched",
        facet: "DEATHTOUCHED",
        mutate: OnSlot(|s| s.status |= status::DEATHTOUCHED),
    },
    Row {
        field: "timestamp",
        facet: "TIMESTAMP",
        mutate: OnSlot(|s| s.timestamp = u32::MAX),
    },
    Row {
        field: "sick",
        facet: "CONTROL_SINCE",
        mutate: OnSlot(|s| s.status ^= status::SICK),
    },
    Row {
        field: "attached",
        facet: "ATTACH",
        mutate: OnSlot(|s| s.attached = OTHER_OBJ),
    },
    Row {
        field: "attach_head",
        facet: "ATTACH",
        mutate: OnSlot(|s| s.attach_head = 1),
    },
    Row {
        field: "attach_next",
        facet: "ATTACH",
        mutate: OnSlot(|s| s.attach_next = 1),
    },
    Row {
        field: "combat",
        facet: "COMBAT",
        mutate: OnSlot(|s| s.status |= status::ATTACKING),
    },
    Row {
        field: "stack_source",
        facet: "STACK",
        mutate: OnSlot(|s| s.stack_source = OTHER_OBJ),
    },
    Row {
        field: "cast",
        facet: "STACK",
        mutate: OnSlot(|s| s.cast_x = 1),
    },
    Row {
        field: "runs",
        facet: "STACK",
        mutate: OnSlot(|s| s.targets_at = 1),
    },
    Row {
        field: "pile",
        facet: "PILE",
        mutate: OnSlot(|s| s.pile = 1),
    },
    Row {
        field: "stickered",
        facet: "STICKERS",
        mutate: OnSlot(|s| s.status |= status::STICKERED),
    },
    Row {
        field: "origin",
        facet: "NEST",
        mutate: OnSlot(|s| s.origin = 1),
    },
];

/// Every facet name `gx_blob::diff::FIELDS` uses.
const EXPECTED_FACETS: &[&str] = &[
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
    "STICKERS",
];

#[test]
fn every_slot_field_prints_a_line_under_its_facet() {
    let (g, _) = game();
    assert_eq!(g.obj(0).map(ObjRef::to_u32), Some(OTHER_OBJ));
    let base = export(&g);
    let s = g.zone_slots(zone::battlefield(4))[2];

    for row in ROWS {
        let (mut h, mut dh) = game();
        match row.mutate {
            OnSlot(f) => f(&mut h.slots[usize::from(s)]),
            OnStore(f) => f(&mut h, &mut dh, s),
        }
        let (r, text) = run(&base, &export(&h), 4096);
        assert!(r.is_ok(), "field {}: {r:?}", row.field);

        // Changing `owner` or `card` breaks `diff`'s `(owner, card)` pairing
        // key (`pair_stable` and `pair_greedy` never pair across them), so
        // `diff` reports them as unpaired `ZONE` lines (`present vs absent`
        // and `absent vs present`) rather than `OWNER`/`CHARS_BASE`. Their
        // facets are still proved by `cmdr` and `chars_base`/`face`/`base`/`status`.
        if matches!(row.field, "owner" | "card") {
            let want_new = if row.field == "owner" {
                "seat2/card700"
            } else {
                "seat0/card701"
            };
            assert!(
                text.lines()
                    .any(|l| l.starts_with("ZONE ") && l.contains("present vs absent")),
                "field `{}` missing unpaired old object:\n{text}",
                row.field
            );
            assert!(
                text.lines().any(|l| {
                    l.starts_with("ZONE ")
                        && l.contains(want_new)
                        && l.contains("absent vs present")
                }),
                "field `{}` missing unpaired new object `{want_new}`:\n{text}",
                row.field
            );
            continue;
        }

        let prefix = format!("{} ", row.facet);
        let field_tag = format!("({})", row.field);
        let ok = text
            .lines()
            .any(|l| l.starts_with(&prefix) && l.contains(&field_tag));
        assert!(
            ok,
            "field `{}` expected facet `{}`:\n{text}",
            row.field, row.facet
        );
    }

    let rows: Vec<(&str, &str)> = ROWS.iter().map(|r| (r.field, r.facet)).collect();
    let fields: Vec<(&str, &str)> = field_names().collect();
    assert_eq!(rows, fields, "ROWS drifted from gx_blob::diff::FIELDS");
    let want: BTreeSet<&str> = EXPECTED_FACETS.iter().copied().collect();
    let used: BTreeSet<&str> = fields.iter().map(|&(_, facet)| facet).collect();
    assert_eq!(used, want, "EXPECTED_FACETS drifted from FIELDS' facets");
}

/// A player host in `attached` (an incarnation-0 value, CR 701.3a) survives
/// the canonical blob unchanged and the diff names it as an `attached` line
/// (owner decision 12-16 00:10Z, design-1215 #3247).
#[test]
fn a_player_host_round_trips_and_diffs() {
    use gx_state::event::emit::{host_seat, player_host};
    use gx_state::event::EventKind as K;

    let (mut g, mut d) = game();
    let s = g.zone_slots(zone::battlefield(4))[2];
    let plain = export(&g);
    let a = g.obj(s).unwrap().to_u32();
    let ev = Event::new(K::Attach, 0)
        .with_a(a)
        .with_b(player_host(2).to_u32());
    em(&mut g, &mut d, ev);
    let blob = export(&g);

    let mut f = Box::new(Store::EMPTY);
    f.decode(&blob).unwrap();
    let hosted: Vec<_> = f
        .slots
        .iter()
        .filter_map(|x| host_seat(x.attached))
        .collect();
    assert_eq!(hosted, vec![2], "the seat host is kept as it is");
    let (r, text) = run(&plain, &blob, 4096);
    assert!(r.is_ok(), "{r:?}");
    assert!(
        text.lines().any(|l| l.starts_with("ATTACH ") && l.contains("(attached)")),
        "{text}"
    );
}
