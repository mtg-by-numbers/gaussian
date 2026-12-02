//! Every slot field in `gx_blob::diff::FIELDS` prints a named line under its
//! facet (docs/hld/12-state-blob.md "Algorithms": diff; #95).

gx_alloc::install!();

use std::collections::BTreeSet;

use gx_blob::canon::n4::{Work as CanonWork, canon};
use gx_blob::diff::{Work, diff};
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

struct Row {
    field: &'static str,
    facet: &'static str,
    mutate: fn(&mut Slot),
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
        mutate: |s| s.zone = zone::exile(4),
    },
    Row {
        field: "incarnation",
        facet: "INCARNATION",
        mutate: |s| s.incarnation = s.incarnation.wrapping_add(1),
    },
    Row {
        field: "owner",
        facet: "OWNER",
        mutate: |s| s.set_owner(2),
    },
    Row {
        field: "cmdr",
        facet: "OWNER",
        mutate: |s| s.cmdr = 1,
    },
    Row {
        field: "protector",
        facet: "DESIGNATION",
        mutate: |s| s.cmdr = 1 << 2,
    },
    Row {
        field: "controller",
        facet: "CONTROLLER",
        mutate: |s| s.set_controller(1),
    },
    Row {
        field: "ctl_base",
        facet: "CONTROLLER",
        mutate: |s| s.ctl_base = 2,
    },
    Row {
        field: "chars_base",
        facet: "CHARS_BASE",
        mutate: |s| s.ctl_base = 0x10,
    },
    Row {
        field: "known",
        facet: "KNOWN",
        mutate: |s| s.known ^= 1,
    },
    Row {
        field: "revealed",
        facet: "KNOWN",
        mutate: |s| s.status |= status::REVEALED,
    },
    Row {
        field: "tapped",
        facet: "TAPPED",
        mutate: |s| s.status |= status::TAPPED,
    },
    Row {
        field: "phased_out",
        facet: "PHASING",
        mutate: |s| s.status |= status::PHASED_OUT,
    },
    Row {
        field: "face_down",
        facet: "FACE_DOWN",
        mutate: |s| s.status |= status::FACE_DOWN,
    },
    Row {
        field: "down",
        facet: "FACE_DOWN",
        mutate: |s| s.down = 1,
    },
    Row {
        field: "card",
        facet: "CHARS_BASE",
        mutate: |s| s.card = 701,
    },
    Row {
        field: "face",
        facet: "CHARS_BASE",
        mutate: |s| s.face = 1,
    },
    Row {
        field: "base",
        facet: "CHARS_BASE",
        mutate: |s| s.base = 1,
    },
    Row {
        field: "status",
        facet: "CHARS_BASE",
        mutate: |s| s.status |= status::FLIPPED,
    },
    Row {
        field: "counters_0",
        facet: "COUNTERS",
        mutate: |s| s.counters_0 = 1 | 2 << 8,
    },
    Row {
        field: "counters_1",
        facet: "COUNTERS",
        mutate: |s| s.counters_1 = 1 | 2 << 8,
    },
    Row {
        field: "counters_2",
        facet: "COUNTERS",
        mutate: |s| s.counters_2 = 1 | 2 << 8,
    },
    Row {
        field: "spill",
        facet: "COUNTERS",
        mutate: |s| s.spill = 0,
    },
    Row {
        field: "damage",
        facet: "DAMAGE",
        mutate: |s| s.damage = 3,
    },
    Row {
        field: "deathtouched",
        facet: "DEATHTOUCHED",
        mutate: |s| s.status |= status::DEATHTOUCHED,
    },
    Row {
        field: "timestamp",
        facet: "TIMESTAMP",
        mutate: |s| s.timestamp = u32::MAX,
    },
    Row {
        field: "sick",
        facet: "CONTROL_SINCE",
        mutate: |s| s.status ^= status::SICK,
    },
    Row {
        field: "attached",
        facet: "ATTACH",
        mutate: |s| s.attached = OTHER_OBJ,
    },
    Row {
        field: "attach_head",
        facet: "ATTACH",
        mutate: |s| s.attach_head = 1,
    },
    Row {
        field: "attach_next",
        facet: "ATTACH",
        mutate: |s| s.attach_next = 1,
    },
    Row {
        field: "combat",
        facet: "COMBAT",
        mutate: |s| s.status |= status::ATTACKING,
    },
    Row {
        field: "stack_source",
        facet: "STACK",
        mutate: |s| s.stack_source = OTHER_OBJ,
    },
    Row {
        field: "cast",
        facet: "STACK",
        mutate: |s| s.cast_x = 1,
    },
    Row {
        field: "runs",
        facet: "STACK",
        mutate: |s| s.targets_at = 1,
    },
    Row {
        field: "pile",
        facet: "PILE",
        mutate: |s| s.pile = 1,
    },
    Row {
        field: "origin",
        facet: "NEST",
        mutate: |s| s.origin = 1,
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
];

#[test]
fn every_slot_field_prints_a_line_under_its_facet() {
    let (g, _) = game();
    assert_eq!(g.obj(0).map(ObjRef::to_u32), Some(OTHER_OBJ));
    let base = export(&g);
    let s = g.zone_slots(zone::battlefield(4))[2] as usize;

    for row in ROWS {
        let mut h = Box::new(*g);
        (row.mutate)(&mut h.slots[s]);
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
        // Changing `zone`, `face` or `incarnation` alters how objects pair, so
        // other lines may appear; assert only the facet name on some line.
        let pairing = matches!(row.field, "zone" | "face" | "incarnation");
        let field_tag = format!("({})", row.field);
        let ok = text
            .lines()
            .any(|l| l.starts_with(&prefix) && (pairing || l.contains(&field_tag)));
        assert!(
            ok,
            "field `{}` expected facet `{}`:\n{text}",
            row.field, row.facet
        );
    }

    let got: BTreeSet<&str> = ROWS.iter().map(|r| r.facet).collect();
    let want: BTreeSet<&str> = EXPECTED_FACETS.iter().copied().collect();
    assert_eq!(got, want);
}
