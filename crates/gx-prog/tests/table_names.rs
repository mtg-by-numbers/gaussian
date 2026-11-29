//! The name table (CR 201.4, docs/hld/02-ir-program-filters.md): sorted,
//! deduplicated, looked up by name in log time, ids stable for one table; and
//! building and reading it allocates nothing. Names are basic land types and
//! invented names only.

gx_alloc::install!();

use gx_prog::table::{NameError, NameId, NameTable, pack};

const NAMES: [&str; 10] = [
    "Quill Warden",
    "Forest",
    "Ashen Lantern",
    "Island",
    "Zephyr Moth",
    "Forest",
    "Brine Oracle",
    "Mire Sentinel",
    "Ashen Lantern",
    "Kettle Imp",
];

#[test]
fn pack_sorts_dedups_and_looks_up() {
    let mut names = NAMES;
    let mut text = [0u8; 256];
    let mut ends = [0u32; 16];
    let armed = gx_alloc::check::arm();
    let t = pack(&mut names, &mut text, &mut ends).expect("packs");
    assert_eq!(t.len(), 8);
    let mut prev: Option<&str> = None;
    for (id, name) in t.iter() {
        assert_eq!(t.id(name), Some(id), "{name}");
        assert_eq!(t.name(id), Some(name));
        if let Some(p) = prev {
            assert!(p < name, "{p} before {name}");
        }
        prev = Some(name);
    }
    assert_eq!(t.name(NameId(0)), Some("Ashen Lantern"));
    assert_eq!(t.name(NameId(7)), Some("Zephyr Moth"));
    assert_eq!(t.name(NameId(8)), None);
    for missing in ["", "Ashen", "Ashen Lantern ", "forest", "Zzz", "A"] {
        assert_eq!(t.id(missing), None, "{missing:?}");
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn ids_do_not_depend_on_input_order() {
    let mut a = NAMES;
    let mut b = NAMES;
    b.reverse();
    let (mut ta, mut tb) = ([0u8; 256], [0u8; 256]);
    let (mut ea, mut eb) = ([0u32; 16], [0u32; 16]);
    let armed = gx_alloc::check::arm();
    let x = pack(&mut a, &mut ta, &mut ea).expect("packs");
    let y = pack(&mut b, &mut tb, &mut eb).expect("packs");
    assert_eq!(x, y);
    for name in NAMES {
        assert_eq!(x.id(name), y.id(name));
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn new_refuses_bad_tables() {
    let armed = gx_alloc::check::arm();
    assert!(NameTable::new("ForestIsland", &[6, 12]).is_ok(), "sorted");
    assert_eq!(
        NameTable::new("IslandForest", &[6, 12]),
        Err(NameError::Unsorted(1))
    );
    assert_eq!(
        NameTable::new("IslandIsland", &[6, 12]),
        Err(NameError::Duplicate(1))
    );
    assert_eq!(NameTable::new("Island", &[0, 6]), Err(NameError::Empty(0)));
    assert_eq!(NameTable::new("Island", &[7]), Err(NameError::BadEnd(0)));
    assert_eq!(NameTable::new("Island", &[3, 2]), Err(NameError::BadEnd(1)));
    assert_eq!(NameTable::new("IslandX", &[6]), Err(NameError::Trailing));
    assert_eq!(NameTable::new("Ïsland", &[1, 7]), Err(NameError::BadEnd(0)));
    let ok = NameTable::new("IslandSwamp", &[6, 11]).expect("sorted");
    assert_eq!(ok.id("Swamp"), Some(NameId(1)));
    assert!(NameTable::EMPTY.is_empty());
    assert_eq!(NameTable::EMPTY.id("Swamp"), None);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn pack_reports_full_buffers_and_empty_names() {
    let armed = gx_alloc::check::arm();
    let mut names = NAMES;
    let mut text = [0u8; 8];
    let mut ends = [0u32; 16];
    assert_eq!(
        pack(&mut names, &mut text, &mut ends),
        Err(NameError::TextFull)
    );
    let mut names = NAMES;
    let mut text = [0u8; 256];
    let mut ends = [0u32; 3];
    assert_eq!(
        pack(&mut names, &mut text, &mut ends),
        Err(NameError::EndsFull)
    );
    let mut names = ["Swamp", ""];
    let mut ends = [0u32; 3];
    assert_eq!(
        pack(&mut names, &mut text, &mut ends),
        Err(NameError::Empty(0))
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn every_name_of_a_larger_table_is_found() {
    // 512 invented names "Name 000" to "Name 511"; the buffers are built
    // before the allocator is armed, the lookups run armed.
    let mut store = [[0u8; 8]; 512];
    for (i, s) in store.iter_mut().enumerate() {
        s.copy_from_slice(format!("Name {i:03}").as_bytes());
    }
    let mut names: Vec<&str> = store
        .iter()
        .map(|s| std::str::from_utf8(s).unwrap())
        .collect();
    let mut text = vec![0u8; 512 * 8];
    let mut ends = vec![0u32; 512];
    let t = pack(&mut names, &mut text, &mut ends).expect("packs");
    let armed = gx_alloc::check::arm();
    for (id, name) in t.iter() {
        assert_eq!(t.id(name), Some(id));
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(t.len(), 512);
}

/// Review F9: a packed table exposes its two arrays, so a program can store
/// them and reopen the same table (ids unchanged) with `NameTable::new`.
#[test]
fn packed_arrays_reopen_as_the_same_table() {
    let mut names = NAMES;
    let mut text = [0u8; 256];
    let mut ends = [0u32; 16];
    let armed = gx_alloc::check::arm();
    let t = pack(&mut names, &mut text, &mut ends).expect("packs");
    assert_eq!(t.ends().len(), t.len());
    assert_eq!(t.ends().last().copied(), u32::try_from(t.text().len()).ok());
    assert!(t.text().starts_with("Ashen LanternBrine Oracle"));
    let again = NameTable::new(t.text(), t.ends()).expect("reopens");
    assert_eq!(again, t);
    for (id, name) in t.iter() {
        assert_eq!(again.name(id), Some(name));
    }
    assert_eq!(armed.disarm(), 0);
}
