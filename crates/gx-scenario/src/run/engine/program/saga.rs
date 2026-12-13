//! `gx-scenario::run::engine::program::saga`: the `chapter` word compiled for
//! the engine (CR 715.1 to 715.4). A chapter is a trigger row of its def, read
//! by the engine as `On::Chapter`; the Saga subtype gives the face the
//! intrinsic entry lore counter (CR 715.3a). `row` runs for every def after
//! the base row is built; `link` once after the base links; `TRIGGERS` maps
//! the `chapter` event word the `chapter` word's trigger rows carry.

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::enter::flags;
use gx_prog::spell::{On, seat};
use gx_view::sba_cand::counter::LORE;

/// One row's Saga facts.
#[derive(Default)]
pub(super) struct SagaRow {
    /// Chapter number N of trigger `i`, `0` for a trigger that is not a chapter.
    pub(super) chapters: Vec<u8>,
    /// The face has the Saga subtype.
    pub(super) is_saga: bool,
    /// The face has read ahead (CR 702.155a).
    pub(super) read_ahead: bool,
}

/// The `chapter` event word: a chapter ability (CR 715.2b), seat unqualified.
pub(super) const TRIGGERS: &[TriggerWord] = &[TriggerWord {
    name: "chapter",
    on: |_| (On::Chapter, seat::ANY),
}];

/// The first entry counter pair holding nothing: no amount and no X flag.
fn free(row: &Row) -> Option<usize> {
    (0..2).find(|&k| {
        let bit = if k == 0 { flags::X0 } else { flags::X1 };
        row.entry.counters[k].1 == 0 && row.entry.flags & bit == 0
    })
}

/// The Saga part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    row.saga.is_saga = d.statics.subtypes.iter().any(|s| s == "Saga");
    row.saga.chapters = vec![0; d.triggered.len()];
    for &(i, n) in &d.saga.chapters {
        row.saga.chapters[i] = n;
    }
    // CR 702.155a: `ReadAheadIgnored` reads a read-ahead Saga as one without it.
    row.saga.read_ahead = d.saga.read_ahead && mutation != Mutation::ReadAheadIgnored;
    // CR 715.3a: a Saga without read ahead enters with one lore counter (one
    // with it chooses its count as it enters instead, CR 702.155b).
    if row.saga.is_saga && !row.saga.read_ahead && mutation != Mutation::SagaNoEntryCounter {
        let k = free(row).ok_or("a Saga def has at most 1 other entry counter")?;
        row.entry.counters[k] = (LORE, 1);
    }
    Ok(())
}

/// The Saga links: whether any row is a Saga (`Program::has_sagas`).
pub(super) fn link(
    p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    p.sagas = p.rows.iter().any(|r| r.saga.is_saga);
    Ok(())
}

/// `Program::saga_subtype`: the program's id of `Saga`.
pub(super) fn subtype(p: &ScenarioProgram) -> u16 {
    p.ids.get("Saga").unwrap_or(0)
}

/// `Program::read_ahead` (CR 702.155a): whether the printed face has it.
pub(super) fn read_ahead(p: &ScenarioProgram, card: u16, face: u8) -> bool {
    p.face_at(card, face).is_some_and(|r| r.saga.read_ahead)
}

/// `Program::final_chapter` (CR 715.2d): the greatest chapter number of the
/// printed face. `FinalChapterIsThree` caps it at three.
pub(super) fn final_chapter(p: &ScenarioProgram, card: u16, face: u8) -> u8 {
    let n = p
        .face_at(card, face)
        .and_then(|r| r.saga.chapters.iter().max().copied())
        .unwrap_or(0);
    match p.mutation {
        Mutation::FinalChapterIsThree => n.min(3),
        // CR 715.2e: the count of chapter abilities, not the greatest number.
        Mutation::FinalChapterIsChapterCount => p.face_at(card, face).map_or(0, |r| {
            r.saga.chapters.iter().filter(|&&c| c != 0).count() as u8
        }),
        _ => n,
    }
}

/// `Program::trigger_chapter` (CR 715.2b): the chapter number of trigger `i`,
/// `0` for a trigger that is not a chapter. `SagaHeldByAnyTrigger` reads a
/// Saga's every other trigger as chapter I.
pub(super) fn trigger_chapter(p: &ScenarioProgram, card: u16, face: u8, i: u8) -> u8 {
    let Some(r) = p.face_at(card, face) else {
        return 0;
    };
    match r.saga.chapters.get(usize::from(i)) {
        Some(0) if r.saga.is_saga && p.mutation == Mutation::SagaHeldByAnyTrigger => 1,
        Some(&n) => n,
        None => 0,
    }
}
