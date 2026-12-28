//! `gx-scenario::run::engine::views`: every change-driven view against a
//! rebuild from a zeroed `derived` (03 "Incremental behaviour", 06, 07, 08, 09;
//! D4, D6, D11).
//!
//! A mutant hook moves a slot outside `emit` ([`super::Game::move_slot_dirty`]).
//! A move that misses a dirty mark leaves a view stale, so a mutant can survive
//! or die for the wrong reason. [`off_rebuild`] is test support
//! ([`super::CoreEngine::views_off_rebuild`]): the run itself never calls it, so
//! nothing here is on a transition's path.

use super::{Game, Layout};
use gx_state::store::d06_layers::ChEntry;
use gx_view::chars;
use gx_view::derive::{self, Buffer, View, ViewId};

/// The views a pull refreshes, in dependency order (`derive::pull` closes over
/// the views below it, so one pass leaves all five current).
const VIEWS: [ViewId; 5] = [
    ViewId::Ce,
    ViewId::Chars,
    ViewId::TrigIndex,
    ViewId::ReplIndex,
    ViewId::SbaCand,
];

/// Pulls every view of `VIEWS` into `g.d`.
pub(super) fn pull_all<G: Layout>(g: &mut Game<G>) -> Result<(), String> {
    for v in VIEWS {
        derive::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk, v)
            .map_err(|e| format!("pulling {v:?} failed: {e:?}"))?;
    }
    Ok(())
}

/// A `chars` entry with its history counters cleared: `gen` and `changed`
/// count one buffer's own past, so an incremental read and a rebuild differ
/// there and nowhere else (06 "Data").
fn steady(e: ChEntry) -> ChEntry {
    ChEntry {
        r#gen: 0,
        changed: 0,
        ..e
    }
}

/// What a read of `derived` holds, copied out so a rebuild can be compared
/// against it.
#[derive(PartialEq, Eq)]
pub(super) struct Snapshot {
    chars: Vec<ChEntry>,
    ce_entries: Vec<u8>,
    ce_orders: Vec<u8>,
    trig_index: Vec<u8>,
    repl_index: Vec<u8>,
    sba_cand: Vec<u8>,
}

/// The `sba_cand` bytes a rebuild also writes: all but the trailing u32
/// control-follow stamp, a cache (`gx_view::sba_cand::follow_seen`) that a
/// rebuild zeroes and the next `follow::sync` fills again (06 "Control follow").
fn viewed(b: &[u8]) -> &[u8] {
    match b.get(..b.len().saturating_sub(4)) {
        Some(view) => view,
        None => b,
    }
}

impl Snapshot {
    /// The views as `v` holds them, `chars` history counters cleared.
    pub(super) fn of(v: &View<'_>) -> Snapshot {
        Snapshot {
            chars: (0..v.s)
                .map(|s| steady(chars::get(v, s).unwrap_or(ChEntry::ZERO)))
                .collect(),
            ce_entries: v.ce_entries.to_vec(),
            ce_orders: v.ce_orders.to_vec(),
            trig_index: v.trig_index.to_vec(),
            repl_index: v.repl_index.to_vec(),
            sba_cand: viewed(v.sba_cand).to_vec(),
        }
    }

    /// The regions where `other` differs, named for the failure message.
    pub(super) fn apart(&self, other: &Self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = Vec::new();
        for (name, x, y) in [
            ("ce entries", &self.ce_entries, &other.ce_entries),
            ("ce orders", &self.ce_orders, &other.ce_orders),
            ("trig_index", &self.trig_index, &other.trig_index),
            ("repl_index", &self.repl_index, &other.repl_index),
            ("sba_cand", &self.sba_cand, &other.sba_cand),
        ] {
            if x != y {
                names.push(name);
            }
        }
        if self.chars != other.chars {
            names.insert(0, "chars");
        }
        names
    }
}

/// Pulls the views incrementally, then again from a zeroed `derived`, and
/// compares them: `Err(regions)` names the views a missing dirty mark left
/// stale.
pub(super) fn off_rebuild<G: Layout>(g: &mut Game<G>) -> Result<(), String> {
    pull_all(g)?;
    let stale = Snapshot::of(&g.d.view());
    *g.d = *G::fresh_derived();
    pull_all(g)?;
    let differs = stale.apart(&Snapshot::of(&g.d.view()));
    if differs.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the incremental views differ from a rebuild in: {}",
            differs.join(", ")
        ))
    }
}

/// What a relation test compares between two boards: every slot's `chars`
/// entry (its history counters and copy value cleared), the trigger and
/// replacement index bytes, and the pending decision's legal codes with
/// its seat (CR 707.2: a copy has what the copied card has).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationView {
    /// The slot count.
    pub s: usize,
    pub chars: Vec<ChEntry>,
    pub trig_index: Vec<u8>,
    pub repl_index: Vec<u8>,
    /// The deciding seat and the legal codes, when a decision is pending.
    pub legal: Option<(u8, Vec<u32>)>,
}

/// A program-independent stand-in for a subtype id: a nonzero hash of its name (FNV-1a).
fn name_key(name: Option<&str>) -> u16 {
    let h = name.unwrap_or("").bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    // The fold to 16 bits; a zero maps to one, so a present subtype never reads as empty.
    u16::try_from((h ^ (h >> 16)) & 0xffff).map_or(1, |k| k.max(1))
}

impl<G: Layout> Game<G> {
    fn relation_view(&mut self) -> Result<RelationView, String> {
        pull_all(self)?;
        let v = self.d.view();
        let chars = (0..v.s)
            .map(|s| {
                let mut e = steady(chars::get(&v, s).unwrap_or(ChEntry::ZERO));
                // A subtype id numbers a name in the order the program met it, so two boards
                // built from different defs number one name two ways: compare by name.
                for id in &mut e.subtypes {
                    if *id != 0 {
                        *id = name_key(self.prog.subtype_name(*id));
                    }
                }
                // A name id too: cards with one name have the id of the first (CR 201.2a).
                if let Some(n) = self.prog.name_of(e.name) {
                    e.name = u32::from(name_key(Some(n)));
                }
                // `chars::copied`: how many faces an object under a copy effect has itself (CR 707.8a).
                // Only a copy has it, so it always tells one from its card, and no seat is shown it.
                e.set_n_sub(0);
                ChEntry {
                    copy: Default::default(),
                    ..e
                }
            })
            .collect();
        let (trig_index, repl_index, n) = (v.trig_index.to_vec(), v.repl_index.to_vec(), v.s);
        let legal = match self.pending().map_err(|e| format!("{e:?}"))? {
            Some(dec) => {
                let codes = self.legal_codes(&dec).map_err(|e| format!("{e:?}"))?;
                Some((dec.seat, codes))
            }
            None => None,
        };
        Ok(RelationView {
            s: n,
            chars,
            trig_index,
            repl_index,
            legal,
        })
    }
}

impl super::CoreEngine {
    /// Test support: the current game's [`RelationView`]; `None` before a setup.
    pub fn relation_view(&mut self) -> Option<Result<RelationView, String>> {
        use super::Either;
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.relation_view()),
            Some(Either::N4(g)) => Some(g.relation_view()),
            Some(Either::N8(g)) => Some(g.relation_view()),
            None => None,
        }
    }
}
