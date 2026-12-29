//! The event catalogue: the 16-byte row, the ordinary kinds in use, frozen ordinals,
//! the reserved-for-deferred kinds and the write-set invariants
//! (docs/hld/03-events-journal.md, "The event catalogue" and "Invariants and verify"; D5, D12, D24).

gx_alloc::install!();

use gx_state::event::kinds::{K_CAST, K_COMBAT, K_FACE, K_LIFE, K_TURN, K_ZONE};
use gx_state::event::{
    CatalogueError, DEFERRED, Event, EventKind, FREE, INTERNAL_USED, Purpose, SEAT_NONE,
    SourceFlag, USED, WRITES, check_catalogue, facet, write_set,
};

/// Every ordinal and name, written out from 03's catalogue. Renumbering,
/// renaming or inserting a kind fails here (03 "Kind numbering").
const GOLDEN: [(u8, &str); 96] = [
    (0, "ZoneMove"),
    (1, "Draw"),
    (2, "Shuffle"),
    (3, "LibraryOrder"),
    (4, "Reveal"),
    (5, "LookAt"),
    (6, "Conceal"),
    (7, "Tap"),
    (8, "Untap"),
    (9, "PhaseOut"),
    (10, "PhaseIn"),
    (11, "TurnFaceUp"),
    (12, "TurnFaceDown"),
    (13, "SetFace"),
    (14, "Attach"),
    (15, "Unattach"),
    (16, "ControlChange"),
    (17, "Designate"),
    (18, "Undesignate"),
    (19, "AddCounters"),
    (20, "RemoveCounters"),
    (21, "GainLife"),
    (22, "LoseLife"),
    (23, "MarkDamage"),
    (24, "ClearDamage"),
    (25, "DamageDealt"),
    (26, "AddMana"),
    (27, "SpendMana"),
    (28, "EmptyPool"),
    (29, "PushSpell"),
    (30, "PushAbility"),
    (31, "PopStack"),
    (32, "CastCommitted"),
    (33, "ChoiceMade"),
    (34, "SetDecision"),
    (35, "FramePush"),
    (36, "FramePop"),
    (37, "FrameSet"),
    (38, "TurnBegin"),
    (39, "StepBegin"),
    (40, "StepEnd"),
    (41, "PriorityTo"),
    (42, "AddTurn"),
    (43, "AddStep"),
    (44, "SkipNext"),
    (45, "DeclareAttacker"),
    (46, "DeclareBlocker"),
    (47, "RemoveFromCombat"),
    (48, "CeAdd"),
    (49, "CeEnd"),
    (50, "ShieldUse"),
    (51, "DelayedAdd"),
    (52, "DelayedEnd"),
    (53, "TriggerPend"),
    (54, "TriggerPut"),
    (55, "LinkSet"),
    (56, "LinkClear"),
    (57, "Chance"),
    (58, "SeatLeaves"),
    (59, "GameOver"),
    (60, "Restart"),
    (61, "Tally"),
    (62, "Act"),
    (63, "GameSetup"),
    (64, "StackWord"),
    (65, "DropTurn"),
    (70, "CombatSnap"),
    (76, "CopyStack"),
    (80, "ShieldEnd"),
    (81, "SbaChecked"),
    (82, "EmptyBatch"),
    (83, "TailOwed"),
    (84, "DeathtouchSeen"),
    (85, "PendingLki"),
    (86, "ShieldAdd"),
    (87, "MarkOpen"),
    (88, "MarkClose"),
    (89, "TargetLki"),
    (90, "SaveLine"),
    (91, "LibraryRandomBottom"),
    (92, "GroupLki"),
    (93, "SourceLki"),
    (94, "ReselectAttack"),
    (96, "StickerPut"),
    (97, "StickerRemove"),
    (98, "OwnerChange"),
    (99, "SeatSetup"),
    (100, "SubgameBegin"),
    (101, "SubgameEnd"),
    (102, "MarkerPass"),
    (103, "MarkerDrop"),
    (128, "PatchAdd"),
    (129, "PatchRef"),
    (130, "BandJoin"),
    (131, "SetLki"),
    (132, "StopBlock"),
];

/// Every ordinal names the kind 03 gives it, and nothing else is defined.
#[test]
fn golden_ordinals_pin_every_kind() {
    let armed = gx_alloc::check::arm();
    assert_eq!(EventKind::COUNT, GOLDEN.len());
    for (i, &(ord, name)) in GOLDEN.iter().enumerate() {
        let k = EventKind::from_u8(ord).unwrap_or_else(|| panic!("ordinal {ord} undefined"));
        assert_eq!(k.ordinal(), ord);
        assert_eq!(k.name(), name, "ordinal {ord}");
        assert_eq!(EventKind::ALL[i], k);
    }
    let defined = (0..=255u8)
        .filter(|&v| EventKind::from_u8(v).is_some())
        .count();
    assert_eq!(defined, GOLDEN.len());
    assert_eq!(armed.disarm(), 0);
}

/// The ordinary kinds are in use below the reserved range, each with a non-empty write-set (D24).
#[test]
fn ordinary_kinds_in_use_each_with_a_write_set() {
    let armed = gx_alloc::check::arm();
    let below = EventKind::ALL
        .iter()
        .filter(|k| k.ordinal() < EventKind::RESERVED_FROM)
        .count();
    assert_eq!(below, 83);
    assert_eq!((USED & ((1u128 << 96) - 1)).count_ones(), 83);
    for k in EventKind::ALL {
        assert_ne!(k.writes(), 0, "{} has no write-set", k.name());
        assert_eq!(
            k.writes() & !facet::ALL,
            0,
            "{} writes an unknown facet",
            k.name()
        );
    }
    for (o, w) in WRITES.iter().enumerate().take(128) {
        assert_eq!(*w != 0, USED & (1u128 << o) != 0, "ordinal {o}");
    }
    // The move group, the trigger records its fold frees (08 "Lifetimes", F24),
    // and live shields carried across permanent-spell resolution (CR 400.7b).
    assert_eq!(
        WRITES[EventKind::ZoneMove as usize],
        write_set::MOVE | facet::PENDING | facet::SHIELDS
    );
    assert_eq!(check(USED, DEFERRED, &WRITES), Ok(()));
    assert_eq!(armed.disarm(), 0);
}

/// A 113th ordinary kind fails the catalogue check, wherever its ordinal
/// (D24; 03 "Failure modes"); so does an ordinary kind in the reserved range.
#[test]
fn more_than_one_hundred_twelve_kinds_fails() {
    let armed = gx_alloc::check::arm();
    let full_below = (1u128 << 96) - 1;
    assert_eq!(check(full_below, 0, &writes_for(full_below)), Ok(()));
    // 96 ordinary kinds plus today's eight reserved ones still pass.
    let with_deferred = full_below | DEFERRED;
    assert_eq!(
        check(with_deferred, DEFERRED, &writes_for(with_deferred)),
        Ok(())
    );
    // 96 below plus the whole high range 104 to 119 is 112 ordinary kinds: still passes.
    let high = ((1u128 << 16) - 1) << 104;
    let full = with_deferred | high;
    assert_eq!(check(full, DEFERRED, &writes_for(full)), Ok(()));
    // A 113th ordinary kind, at the first reserved ordinal past the range.
    let too_many = full | (1u128 << 120);
    assert_eq!(
        check(too_many, DEFERRED, &writes_for(too_many)),
        Err(CatalogueError::TooManyKinds(113))
    );
    // Today's catalogue plus one ordinary kind at 104 passes; at 120 it is unplanned.
    let at_104 = USED | (1u128 << 104);
    assert_eq!(check(at_104, DEFERRED, &writes_for(at_104)), Ok(()));
    let unplanned = USED | (1u128 << 120);
    assert_eq!(
        check(unplanned, DEFERRED, &writes_for(unplanned)),
        Err(CatalogueError::UnplannedReserved(120))
    );
    // A reserved-for-deferred kind in the ordinary high range.
    let deferred_high = USED | (1u128 << 110);
    assert_eq!(
        check(
            deferred_high,
            DEFERRED | (1u128 << 110),
            &writes_for(deferred_high)
        ),
        Err(CatalogueError::DeferredBelowRange(110))
    );
    // A reserved-for-deferred kind below 96.
    let low = USED | (1u128 << 71);
    assert_eq!(
        check(low, DEFERRED | (1u128 << 71), &writes_for(low)),
        Err(CatalogueError::DeferredBelowRange(71))
    );
    assert_eq!(armed.disarm(), 0);
}

/// [`check_catalogue`] over the live internal kinds.
fn check(used: u128, deferred: u128, w: &[u64; 256]) -> Result<(), CatalogueError> {
    check_catalogue(used, deferred, INTERNAL_USED, w)
}

fn writes_for(used: u128) -> [u64; 256] {
    let mut w = [0u64; 256];
    for (i, x) in w.iter_mut().enumerate().take(128) {
        if used & (1u128 << i) != 0 {
            *x = facet::TALLY;
        }
    }
    for i in 0..128 {
        if INTERNAL_USED & (1u128 << i) != 0 {
            w[128 + i] = WRITES[128 + i];
        }
    }
    w
}

/// The other catalogue faults are caught too: an empty write-set, a write-set
/// at a free ordinal, and `ZONE` without `INCARNATION` (CR 400.7).
#[test]
fn broken_catalogues_are_named() {
    let armed = gx_alloc::check::arm();
    let mut w = WRITES;
    w[7] = 0;
    assert_eq!(
        check(USED, DEFERRED, &w),
        Err(CatalogueError::EmptyWriteSet(7))
    );
    let mut w = WRITES;
    w[71] = facet::TAPPED;
    assert_eq!(
        check(USED, DEFERRED, &w),
        Err(CatalogueError::WritesAtFree(71))
    );
    let mut w = WRITES;
    w[EventKind::Tap as usize] = facet::ZONE;
    assert_eq!(
        check(USED, DEFERRED, &w),
        Err(CatalogueError::ZoneWithoutIncarnation(7))
    );
    assert_eq!(armed.disarm(), 0);
}

/// An internal kind (128 to 255, D5) is held to the write-set rules, has no kind mask bit and
/// takes no part in the ordinary count.
#[test]
fn internal_kinds_follow_the_write_set_rules() {
    let armed = gx_alloc::check::arm();
    let mut w = WRITES;
    w[200] = facet::TALLY;
    assert_eq!(
        check_catalogue(USED, DEFERRED, INTERNAL_USED | (1u128 << 72), &w),
        Ok(())
    );
    assert_eq!(
        check_catalogue(USED, DEFERRED, INTERNAL_USED, &w),
        Err(CatalogueError::WritesAtFree(200))
    );
    assert_eq!(
        check_catalogue(USED, DEFERRED, INTERNAL_USED | (1u128 << 72), &WRITES),
        Err(CatalogueError::EmptyWriteSet(200))
    );
    w[200] = facet::ZONE;
    assert_eq!(
        check_catalogue(USED, DEFERRED, INTERNAL_USED | (1u128 << 72), &w),
        Err(CatalogueError::ZoneWithoutIncarnation(200))
    );
    // PatchAdd (128) is the first internal kind: empty mask, writes CHARS_BASE, no bucket.
    assert_eq!(EventKind::INTERNAL_FROM, 128);
    assert_eq!(EventKind::INTERNAL_COUNT, 5);
    assert_eq!(INTERNAL_USED, 31);
    assert!(EventKind::PatchAdd.is_internal());
    assert_eq!(EventKind::PatchAdd.mask(), 0);
    assert_eq!(EventKind::PatchAdd.writes(), facet::CHARS_BASE);
    assert_eq!(
        gx_state::event::bucket::id(EventKind::PatchAdd, gx_state::zone::ZoneClass::Other),
        gx_state::event::bucket::NONE
    );
    for k in EventKind::ALL {
        assert_eq!(k.is_internal(), k.ordinal() >= 128, "{}", k.name());
        assert_eq!(k.mask() == 0, k.is_internal(), "{}", k.name());
    }
    // A row whose kind byte is internal and undefined has an empty write-set and no kind.
    let mut e = Event::new(EventKind::Tap, 0);
    e.kind = 133;
    assert_eq!(e.write_set(), 0);
    assert_eq!(e.event_kind(), None);
    assert_eq!(armed.disarm(), 0);
}

/// Reserved kinds 96 to 103 carry 15's names and write-sets; 104 to 127 stay
/// free (104 to 119 for ordinary growth, 120 to 127 reserved) (D23, D24; docs/hld/15-everything-in.md "Reserved event kinds").
#[test]
fn reserved_kinds_match_everything_in() {
    let armed = gx_alloc::check::arm();
    let want: [(u8, &str, u64); 8] = [
        (96, "StickerPut", facet::STICKERS | facet::TIMESTAMP),
        (97, "StickerRemove", facet::STICKERS),
        (98, "OwnerChange", facet::OWNER | facet::CHARS_BASE),
        (99, "SeatSetup", facet::TEAM),
        (100, "SubgameBegin", facet::NEST | facet::CONTROL),
        (101, "SubgameEnd", facet::NEST | facet::CONTROL),
        (102, "MarkerPass", facet::MARKERS),
        (103, "MarkerDrop", facet::MARKERS),
    ];
    let mut mask = 0u128;
    for (ord, name, writes) in want {
        let k = EventKind::from_u8(ord).expect("reserved kind defined");
        assert_eq!(k.name(), name);
        assert_eq!(k.writes(), writes, "{name}");
        assert!(k.is_deferred());
        mask |= k.mask();
    }
    assert_eq!(DEFERRED, mask);
    for o in 104..128u8 {
        assert_eq!(EventKind::from_u8(o), None);
        assert_eq!(WRITES[o as usize], 0);
    }
    assert!(
        EventKind::ALL
            .iter()
            .filter(|k| k.ordinal() < 96)
            .all(|k| !k.is_deferred())
    );
    assert_eq!(
        FREE,
        [
            (66, 69, false),
            (71, 75, false),
            (77, 79, false),
            (95, 95, false),
            (104, 119, false),
            (120, 127, true)
        ]
    );
    // The reserved facets are written only by reserved kinds, but the stickers by every move too (CR 123.5).
    for k in EventKind::ALL {
        if !k.is_deferred() {
            let reserved = facet::RESERVED & !facet::STICKERS;
            assert_eq!(k.writes() & reserved, 0, "{}", k.name());
        }
    }
    assert_eq!(armed.disarm(), 0);
}

/// ZONE-INCARNATION (03 "Invariants and verify", CR 400.7): for every kind,
/// `ZONE` in `WRITES[kind]` implies `INCARNATION` in it; `Shuffle` and
/// `LibraryRandomBottom` are the kinds with `INCARNATION` and no `ZONE`; the
/// `ZONE` writers are exactly `K_ZONE`.
#[test]
fn zone_implies_incarnation() {
    let armed = gx_alloc::check::arm();
    let mut zone_writers = 0u128;
    let mut inc_without_zone = 0u128;
    for (o, &w) in WRITES.iter().enumerate() {
        if w & facet::ZONE != 0 {
            assert_ne!(w & facet::INCARNATION, 0, "ordinal {o}");
            zone_writers |= 1u128 << o;
        } else if w & facet::INCARNATION != 0 {
            inc_without_zone |= 1u128 << o;
        }
    }
    assert_eq!(
        inc_without_zone,
        EventKind::Shuffle.mask() | EventKind::LibraryRandomBottom.mask()
    );
    assert_eq!(zone_writers, K_ZONE);
    assert_eq!(armed.disarm(), 0);
}

/// The kind masks 07 and 08 cite hold exactly 03's members.
#[test]
fn kind_masks_hold_their_members() {
    let armed = gx_alloc::check::arm();
    assert_eq!(K_LIFE.count_ones(), 2);
    assert_eq!(K_COMBAT.count_ones(), 5);
    assert_eq!(K_TURN.count_ones(), 3);
    assert_eq!(
        K_CAST,
        EventKind::CastCommitted.mask() | EventKind::PushAbility.mask()
    );
    assert_eq!(
        K_FACE & EventKind::SetFace.mask(),
        EventKind::SetFace.mask()
    );
    assert_eq!(armed.disarm(), 0);
}

/// The row is 16 bytes, round-trips through its little-endian form, and the
/// typed constructors fill the operands 03's payload column names.
#[test]
fn event_row_round_trips_and_constructors_fill_payloads() {
    let armed = gx_alloc::check::arm();
    assert_eq!(core::mem::size_of::<Event>(), 16);
    let e = Event::zone_move(7, 0x0102_0304, 0x00ab_cdef, gx_state::zone::Cause::Exile);
    assert_eq!(e.event_kind(), Some(EventKind::ZoneMove));
    assert_eq!(
        (e.batch, e.a, e.c(), e.cause, e.seat()),
        (7, 0x0102_0304, 0x00ab_cdef, 3, SEAT_NONE)
    );
    assert_eq!(
        e.write_set(),
        write_set::MOVE | facet::PENDING | facet::SHIELDS
    );
    let b = e.to_bytes();
    assert_eq!(b[0], 0);
    assert_eq!(&b[4..8], &[4, 3, 2, 1]);
    assert_eq!(Event::from_bytes(&b), e);

    let c = Event::chance(9, Purpose::Die, 20, 13, SourceFlag::Tape);
    assert_eq!(c.event_kind(), Some(EventKind::Chance));
    assert_eq!(
        (c.cause, c.a, c.b, c.flags()),
        (Purpose::Die as u8, 20, 13, SourceFlag::Tape as u8)
    );
    assert_eq!(Event::from_bytes(&c.to_bytes()), c);

    let s = Event::shuffle(9, 2, 40, SourceFlag::Rng);
    assert_eq!((s.seat(), s.c(), s.flags()), (2, 40, 0));
    assert_eq!(s.write_set() & facet::INCARNATION, facet::INCARNATION);

    let d = Event::draw(1, 3, 77);
    assert_eq!(d.write_set() & facet::DRAW_TALLY, facet::DRAW_TALLY);
    let l = Event::lose_life(1, 0, 4, 12);
    assert_eq!((l.seat(), l.b, l.a), (0, 4, 12));
    assert_eq!(Event::tap(1, 5).write_set(), facet::TAPPED);
    assert_eq!(armed.disarm(), 0);
}
