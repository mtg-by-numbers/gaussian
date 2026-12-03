//! Uniqueness, block placement, and `by_name`/`defs` lockstep checks for
//! `gx-view`'s replacement and triggered test-card stubs.

gx_alloc::install!();

use gx_view::repl_index::stub as rstub;
use gx_view::trig_index::stub as tstub;
use std::collections::BTreeMap;

/// Every stub id is unique across both stub tables, sits inside its table's
/// reserved block, and every stub name maps bijectively to its id.
#[test]
fn stub_ids_and_names_are_unique() {
    let mut ids: BTreeMap<u16, (&str, &str)> = BTreeMap::new();
    let mut names: BTreeMap<&str, u16> = BTreeMap::new();

    for e in rstub::ALL {
        assert!(
            (rstub::FIRST..=rstub::LAST).contains(&e.id),
            "{} id {:#06X} is outside reserved stub space {:#06X}..={:#06X}",
            e.name,
            e.id,
            rstub::FIRST,
            rstub::LAST,
        );
        let in_legacy = (0xFF00..=0xFFFE).contains(&e.id);
        let in_section_low = (0xF000..=0xFDFF).contains(&e.id) && (e.id & 0x00FF) < 0x80;
        assert!(
            in_legacy || in_section_low,
            "replacement stub {} id {:#06X} must be in 0xFs00..=0xFs7F (or legacy 0xFF00..=0xFFFE)",
            e.name,
            e.id,
        );
        if let Some((table, prev)) = ids.insert(e.id, ("repl_index::stub", e.name)) {
            panic!(
                "duplicate stub id {:#06X}: repl_index::stub {:?} collides with {table} {prev:?}",
                e.id, e.name
            );
        }
        if let Some(prev) = names.insert(e.name, e.id) {
            panic!(
                "duplicate stub name {:?}: {:#06X} and {prev:#06X}",
                e.name, e.id
            );
        }
        assert_eq!(rstub::by_name(e.name), Some(e.id), "{}", e.name);
        assert_eq!(
            tstub::by_name(e.name),
            None,
            "{} is not a trigger stub",
            e.name
        );
    }

    for e in tstub::ALL {
        assert!(
            (rstub::FIRST..=rstub::LAST).contains(&e.id),
            "{} id {:#06X} is outside reserved stub space {:#06X}..={:#06X}",
            e.name,
            e.id,
            rstub::FIRST,
            rstub::LAST,
        );
        let in_legacy = (0xFE00..=0xFEFF).contains(&e.id);
        let in_section_high = (0xF000..=0xFDFF).contains(&e.id) && (e.id & 0x00FF) >= 0x80;
        assert!(
            in_legacy || in_section_high,
            "triggered stub {} id {:#06X} must be in 0xFs80..=0xFsFF (or legacy 0xFE00..=0xFEFF)",
            e.name,
            e.id,
        );
        if let Some((table, prev)) = ids.insert(e.id, ("trig_index::stub", e.name)) {
            panic!(
                "duplicate stub id {:#06X}: trig_index::stub {:?} collides with {table} {prev:?}",
                e.id, e.name
            );
        }
        if let Some(prev) = names.insert(e.name, e.id) {
            panic!(
                "duplicate stub name {:?}: {:#06X} and {prev:#06X}",
                e.name, e.id
            );
        }
        assert_eq!(tstub::by_name(e.name), Some(e.id), "{}", e.name);
        assert_eq!(
            rstub::by_name(e.name),
            Some(e.id),
            "{} reachable through repl_index::stub::by_name",
            e.name,
        );
    }

    // No id is reachable from two distinct names.
    let mut reached_by: BTreeMap<u16, &str> = BTreeMap::new();
    for (&name, &expected) in &names {
        let id = rstub::by_name(name).expect("registered stub resolves");
        assert_eq!(id, expected);
        if let Some(other) = reached_by.insert(id, name) {
            panic!("id {id:#06X} is reachable from both {other:?} and {name:?}");
        }
    }

    assert_eq!(rstub::by_name(""), None);
    assert_eq!(rstub::by_name("Stub No Such Card"), None);
    assert_eq!(tstub::by_name(""), None);
    assert_eq!(tstub::by_name("Stub No Such Card"), None);
}

/// `by_name` and `defs` stay in step: every name maps to an id that has defs
/// (except `VANILLA`, which explicitly has none), and every `u16` card id with
/// defs has a name in `by_name`.
#[test]
fn by_name_and_defs_stay_in_step() {
    let mut repl_by_id: BTreeMap<u16, &str> = BTreeMap::new();
    for e in rstub::ALL {
        let id = rstub::by_name(e.name).expect("repl stub resolves by name");
        assert_eq!(id, e.id);
        let defs = rstub::defs(id);
        assert!(
            !defs.is_empty(),
            "repl stub {} ({id:#06X}) has no defs",
            e.name
        );
        assert_eq!(defs, e.defs, "repl stub {} defs mismatch", e.name);
        repl_by_id.insert(id, e.name);
    }

    let mut trig_by_id: BTreeMap<u16, &str> = BTreeMap::new();
    for e in tstub::ALL {
        let id = tstub::by_name(e.name).expect("trig stub resolves by name");
        assert_eq!(id, e.id);
        let defs = tstub::defs(id);
        assert_eq!(defs, e.defs, "trig stub {} defs mismatch", e.name);
        if id == tstub::VANILLA {
            assert!(defs.is_empty(), "VANILLA has no triggered abilities");
        } else {
            assert!(
                !defs.is_empty(),
                "trig stub {} ({id:#06X}) has no defs",
                e.name
            );
        }
        trig_by_id.insert(id, e.name);
    }

    // Exhaustive u16 scan: every card id with defs has a name in `by_name`,
    // and no card id carries defs in both tables.
    for card in 0u16..=u16::MAX {
        let has_repl = !rstub::defs(card).is_empty();
        let has_trig = !tstub::defs(card).is_empty();
        assert!(
            !(has_repl && has_trig),
            "card id {card:#06X} has defs in both repl_index::stub and trig_index::stub",
        );
        if has_repl {
            let name = repl_by_id
                .get(&card)
                .copied()
                .unwrap_or_else(|| panic!("repl_index::stub::defs({card:#06X}) has no name"));
            assert_eq!(rstub::by_name(name), Some(card));
        }
        if has_trig {
            let name = trig_by_id
                .get(&card)
                .copied()
                .unwrap_or_else(|| panic!("trig_index::stub::defs({card:#06X}) has no name"));
            assert_eq!(tstub::by_name(name), Some(card));
            assert_eq!(rstub::by_name(name), Some(card));
        }
    }
}

/// Legacy stubs keep their existing ids and names, and lookups allocate nothing.
#[test]
fn existing_stubs_keep_their_ids_and_names() {
    let legacy_repl: &[(u16, &str)] = &[
        (rstub::DRAW_TWO, "Stub Draw Two"),
        (rstub::DRAW_TO_LIFE, "Stub Draw To Life"),
        (rstub::DIE_TO_EXILE, "Stub Die To Exile"),
        (rstub::PREVENT_SELF, "Stub Prevent Self"),
        (rstub::DOUBLE_COUNTERS, "Stub Double Counters"),
        (rstub::OPPONENTS_CANT_GAIN, "Stub Opponents Cant Gain"),
        (rstub::GAIN_PLUS_ONE, "Stub Gain Plus One"),
        (rstub::SKIP_STEP, "Stub Skip Step"),
        (rstub::MAY_DRAW_TWO, "Stub May Draw Two"),
        (rstub::PREVENT_FROM_OPPONENTS, "Stub Prevent From Opponents"),
        (rstub::DESTROY_TO_EXILE, "Stub Destroy To Exile"),
        (rstub::DOUBLE_PREVENT_ONE, "Stub Double Prevent One"),
        (rstub::DESTROY_SELF_TO_EXILE, "Stub Destroy Self To Exile"),
        (rstub::SKIP_STEP_GAIN, "Stub Skip Step Gain"),
        (rstub::MAY_KEEP_DAMAGE, "Stub May Keep Damage"),
        (rstub::MAY_ENTER, "Stub May Enter"),
        (rstub::NOBODY_LOSES, "Stub Nobody Loses"),
        (rstub::NOT_DESTROYED, "Stub Not Destroyed"),
        (rstub::MAY_EXILE_ENTERING, "Stub May Exile Entering"),
        (rstub::DIE_TO_HAND, "Stub Die To Hand"),
        (rstub::OPPONENTS_CANT_LOSE, "Stub Opponents Cant Lose"),
        (rstub::CANT_TRANSFORM, "Stub Cant Transform"),
        (rstub::CANT_ENTER, "Stub Cant Enter"),
        (rstub::MAY_SKIP_COPY, "Stub May Skip Copy"),
        (rstub::SELF_CANT_LOSE, "Stub Self Cant Lose"),
        (rstub::DROPS_ALL_LEAVES, "Stub Drops All Leaves"),
    ];
    let legacy_trig: &[(u16, &str)] = &[
        (tstub::DEATH_WATCH, "Stub Death Watch"),
        (tstub::OWN_DEATH_WATCH, "Stub Own Death Watch"),
        (tstub::UPKEEP_GAIN, "Stub Upkeep Gain"),
        (tstub::UPKEEP_IF_TEN, "Stub Upkeep If Ten"),
        (tstub::ENTER_WATCH, "Stub Enter Watch"),
        (tstub::NO_CREATURES, "Stub No Creatures"),
        (tstub::BATCH_DEATH_WATCH, "Stub Batch Death Watch"),
        (tstub::VANILLA, "Stub Vanilla"),
    ];

    assert_eq!(rstub::DRAW_TWO, 0xFF00);
    assert_eq!(rstub::CANT_ENTER, 0xFF16);
    assert_eq!(rstub::MAY_SKIP_COPY, 0xF700);
    assert_eq!(rstub::SELF_CANT_LOSE, 0xF100);
    assert_eq!(rstub::DROPS_ALL_LEAVES, 0xF101);
    assert_eq!(tstub::DEATH_WATCH, 0xFE00);
    assert_eq!(tstub::VANILLA, 0xFE07);

    let armed = gx_alloc::check::arm();
    for &(id, name) in legacy_repl {
        assert_eq!(rstub::by_name(name), Some(id));
        assert!(!rstub::defs(id).is_empty());
    }
    for &(id, name) in legacy_trig {
        assert_eq!(tstub::by_name(name), Some(id));
        assert_eq!(rstub::by_name(name), Some(id));
    }
    assert_eq!(armed.disarm(), 0);
}
