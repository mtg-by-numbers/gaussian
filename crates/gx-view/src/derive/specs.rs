//! The view table and its compile-time checks (D4; 00-overview).

use super::*;

/// The views of the module map, in dependency order (D4; 00-overview).
/// `sba_cand` holds only its seat checks today, which read no
/// characteristics, so it depends on nothing yet; its object checks will add
/// `chars` (09 "Read-sets and write-sets"). `cast_cand` reads `chars` and
/// each seat's `mana_potential` (05 "Flow", F2).
pub const SPECS: [Spec; COUNT] = [
    Spec {
        id: ViewId::Ce,
        name: "ce",
        deps: 0,
        slot_inputs: crate::ce::SLOT_INPUTS,
        seat_inputs: 0,
        built: true,
    },
    Spec {
        id: ViewId::Chars,
        name: "chars",
        deps: ViewId::Ce.bit(),
        slot_inputs: crate::chars::SLOT_INPUTS,
        seat_inputs: 0,
        built: true,
    },
    // `trig_index` depends on `ce` and `chars` (08); its sources' triggered
    // abilities are read through `trig_index::stub` until `chars` carries them.
    Spec {
        id: ViewId::TrigIndex,
        name: "trig_index",
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::trig_index::SLOT_INPUTS,
        seat_inputs: crate::trig_index::SEAT_INPUTS,
        built: true,
    },
    // `repl_index` depends on `ce` and `chars` (07). Its sources' abilities
    // are still read through `repl_index::stub` until `chars` carries them.
    Spec {
        id: ViewId::ReplIndex,
        name: "repl_index",
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::repl_index::SLOT_INPUTS,
        seat_inputs: crate::repl_index::SEAT_INPUTS,
        built: true,
    },
    Spec {
        id: ViewId::SbaCand,
        name: "sba_cand",
        // The object checks read `chars` (09 "Read-sets and write-sets").
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::sba_cand::SLOT_INPUTS,
        seat_inputs: crate::sba_cand::SEAT_INPUTS,
        built: true,
    },
    stub(ViewId::ManaPotential, "mana_potential", ViewId::Chars.bit()),
    stub(
        ViewId::CastCand,
        "cast_cand",
        ViewId::Chars.bit() | ViewId::ManaPotential.bit(),
    ),
    stub(ViewId::SeatView, "seat_view", ViewId::Chars.bit()),
];

const _: () = {
    let mut i = 0;
    while i < COUNT {
        assert!(SPECS[i].id as usize == i);
        // Dependency order: every dependency has a lower id.
        assert!((SPECS[i].deps as u32) >> i == 0);
        // A view not built reads nothing, so it never holds a dirty bit back.
        assert!(SPECS[i].built || SPECS[i].inputs() == 0);
        i += 1;
    }
    // View generations, the chars epoch and the fresh mask fit the 16 view
    // generations (D11) without overlapping.
    assert!(CHARS_EPOCH < FRESH_WORD && FRESH_WORD < VIEWS);
    assert!(CHARS_OUT < FRESH_WORD && CHARS_OUT != CHARS_EPOCH);
    assert!(CE_RECORDS == CHARS_OUT + 1 && CE_SEEN == CE_RECORDS + 1);
    assert!(TRIG_SEEN == CE_SEEN + 1 && REPL_SEEN == TRIG_SEEN + 1);
    assert!(REPL_SEEN < FRESH_WORD);
    assert!(gx_state::event::emit::SLOT_HIGH == REPL_SEEN + 1);
    assert!(gx_state::event::emit::SLOT_HIGH < FRESH_WORD);
    // gx-state's owed sets are the slot inputs of the two views that own one.
    assert!(owed_index(ViewId::TrigIndex).is_some() && owed_index(ViewId::ReplIndex).is_some());
    assert!(gx_state::event::emit::OWED_READS[0] == SPECS[ViewId::TrigIndex as usize].slot_inputs);
    assert!(gx_state::event::emit::OWED_READS[1] == SPECS[ViewId::ReplIndex as usize].slot_inputs);
    assert!(owed_index(ViewId::SbaCand).is_some());
    assert!(gx_state::event::emit::OWED_READS[2] == SPECS[ViewId::SbaCand as usize].slot_inputs);
    // gx-state's table of what each view reads (the fresh mask's source,
    // 03 "Incremental behaviour") is exactly these specs' inputs.
    let (mut reads, mut specs): (&[FacetSet], &[Spec]) = (&VIEW_READS, &SPECS);
    while let [r, reads_tail @ ..] = reads {
        let mine = match specs {
            [s, specs_tail @ ..] => {
                specs = specs_tail;
                s.inputs()
            }
            [] => 0,
        };
        assert!(*r == mine);
        reads = reads_tail;
    }
};
