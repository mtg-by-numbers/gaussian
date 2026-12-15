//! Bot view v1 builder, card facts table, and gaussian -> canonical bit maps
//! for `xengine`'s `canon-heuristic` policy (`gx_oracle::canon::BotView`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::combat;
use gx_oracle::canon::{
    BotView, CardFacts, FactsRow, MAX_DECK_NAME, MAX_SEATS, PermFacts, Pick, REF_NONE,
    SeatProjection, StartGame, act, canon_heuristic, dealt_index, fnv1a64, is_dealt_ref, seat_ref,
    unpack, view_kw, view_status, view_types,
};
use gx_oracle::trace::PermChars;
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_role;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

use crate::canon_state::{ProjBuffers, RefTable};

/// Returned when a dealt ref has no row in the run's facts table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactsMiss;

/// Why [`view_at`] could not build a canonical [`BotView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewError {
    Unencodable(&'static str),
    Derive,
}

/// Maps gaussian 02-signature card type bits to canonical `view_types` bits;
/// every other bit is dropped.
pub const fn map_types(g: u16) -> u8 {
    let mut out = 0u8;
    if g & types::LAND != 0 {
        out |= view_types::LAND;
    }
    if g & types::CREATURE != 0 {
        out |= view_types::CREATURE;
    }
    if g & types::ARTIFACT != 0 {
        out |= view_types::ARTIFACT;
    }
    if g & types::ENCHANTMENT != 0 {
        out |= view_types::ENCHANTMENT;
    }
    if g & types::PLANESWALKER != 0 {
        out |= view_types::PLANESWALKER;
    }
    if g & types::INSTANT != 0 {
        out |= view_types::INSTANT;
    }
    if g & types::SORCERY != 0 {
        out |= view_types::SORCERY;
    }
    if g & types::BATTLE != 0 {
        out |= view_types::BATTLE;
    }
    out
}

/// Maps gaussian 02-signature keyword bits (after layer 6) to canonical
/// `view_kw` bits; every other bit is dropped.
pub const fn map_keywords(g: u64) -> u8 {
    let mut out = 0u8;
    if g & kw::FLYING != 0 {
        out |= view_kw::FLYING;
    }
    if g & kw::REACH != 0 {
        out |= view_kw::REACH;
    }
    if g & kw::DEATHTOUCH != 0 {
        out |= view_kw::DEATHTOUCH;
    }
    if g & kw::MENACE != 0 {
        out |= view_kw::MENACE;
    }
    if g & kw::HASTE != 0 {
        out |= view_kw::HASTE;
    }
    if g & kw::DEFENDER != 0 {
        out |= view_kw::DEFENDER;
    }
    out
}

/// Maps gaussian slot status bits to canonical `view_status` bits.
pub const fn map_status(g: u16) -> u8 {
    let mut out = 0u8;
    if g & status::ATTACKING != 0 {
        out |= view_status::ATTACKING;
    }
    if g & status::SICK != 0 {
        out |= view_status::SICK;
    }
    out
}

pub(crate) fn deck_key(name: &str) -> &str {
    if name.len() <= MAX_DECK_NAME {
        return name;
    }
    let mut end = MAX_DECK_NAME;
    while end > 0 && !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Card facts keyed by `(deck_name, expanded_deck_index)` -> `(mana_value, types)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactsTable {
    rows: BTreeMap<String, BTreeMap<u16, (u8, u8)>>,
}

impl FactsTable {
    /// Builds the card facts table for `decks` (`(file_name, expanded_card_ids)`)
    /// from gaussian's compiled front face (`Program::face(card, 0)`).
    pub fn from_decks<P: Program>(decks: &[(&str, &[u16])], book: &P) -> Self {
        let mut rows: BTreeMap<String, BTreeMap<u16, (u8, u8)>> = BTreeMap::new();
        for &(name, expanded) in decks {
            let dk = deck_key(name);
            let entries = rows.entry(dk.to_owned()).or_default();
            for (idx, &card) in expanded.iter().enumerate() {
                let face = book.face(card, 0);
                entries.insert(idx as u16, (face.mana_value, map_types(face.types)));
            }
        }
        Self { rows }
    }

    /// Looks up `(mana_value, types)` for `(deck, index)`.
    pub fn get(&self, deck: &str, index: u16) -> Option<(u8, u8)> {
        self.rows.get(deck)?.get(&index).copied()
    }

    /// Joins `r` against `start` and returns `(mana_value, types)`. Created
    /// refs yield `(0, 0)`; a dealt ref with no row yields `Err(FactsMiss)`.
    pub fn lookup_ref(&self, start: &StartGame, r: u16) -> Result<(u8, u8), FactsMiss> {
        if !is_dealt_ref(r) {
            return Ok((0, 0));
        }
        let (seat, idx) = dealt_index(start, r).ok_or(FactsMiss)?;
        let deck = start.seats[usize::from(seat)].deck();
        self.get(deck, idx).ok_or(FactsMiss)
    }

    /// Formats the `# facts/1` file contents.
    pub fn format(&self, commit: &str) -> String {
        let mut out = format!("# facts/1 engine=gaussian commit={commit}\n");
        for (deck, entries) in &self.rows {
            for (&idx, &(mv, ty)) in entries {
                let _ = writeln!(out, "{deck}\t{idx}\t{mv}\t{ty:02x}");
            }
        }
        out
    }

    /// Parses a facts file from text.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut rows: BTreeMap<String, BTreeMap<u16, (u8, u8)>> = BTreeMap::new();
        for (line_no, line) in text.lines().enumerate() {
            let Some(row) =
                FactsRow::parse(line).map_err(|e| format!("line {}: {e}", line_no + 1))?
            else {
                continue;
            };
            let val = (row.mana_value, row.types);
            let entries = rows.entry(row.deck.to_owned()).or_default();
            if let Some(&prev) = entries.get(&row.index)
                && prev != val
            {
                return Err(format!(
                    "line {}: conflicting facts row for {}[{}]",
                    line_no + 1,
                    row.deck,
                    row.index
                ));
            }
            entries.insert(row.index, val);
        }
        Ok(Self { rows })
    }

    /// Reads and parses a facts file from disk.
    pub fn read_file(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Verifies that every row in `self` for any deck present in `own` matches
    /// `own` exactly.
    pub fn verify_against(&self, own: &Self) -> Result<(), String> {
        for (deck, entries) in &self.rows {
            let Some(own_entries) = own.rows.get(deck) else {
                continue;
            };
            for (&idx, &(mv, ty)) in entries {
                match own_entries.get(&idx) {
                    Some(&(omv, oty)) if (mv, ty) == (omv, oty) => {}
                    Some(&(omv, oty)) => {
                        return Err(format!(
                            "facts mismatch for {deck}[{idx}]: file has mv={mv} types={ty:02x}, gaussian has mv={omv} types={oty:02x}"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "facts mismatch for {deck}[{idx}]: index not present in loaded deck"
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Reusable buffers for building and serialising [`BotView`] without per-decision
/// heap allocations, plus the per-declaration cache (grain rule 7).
#[derive(Default)]
pub struct ViewBuffers {
    pub proj: ProjBuffers,
    pub seat: u8,
    pub mulligans: u8,
    pub hand: Vec<CardFacts>,
    pub castable: Vec<CardFacts>,
    pub perm: Vec<PermFacts>,
    pub declared: Vec<Pick>,
    pub bytes: Vec<u8>,
    pub decl_cached: bool,
    hand_slots: Vec<u16>,
    bf_status: Vec<u16>,
    atk_raw: Vec<(u16, Option<u8>, Option<u16>)>,
    atk_targets: Vec<(u16, u16)>,
}

impl ViewBuffers {
    pub fn begin_declaration(&mut self) {
        self.declared.clear();
        self.decl_cached = false;
    }

    pub fn end_declaration(&mut self) {
        self.declared.clear();
        self.decl_cached = false;
    }

    pub fn push_declared(&mut self, pick: Pick) {
        self.declared.push(pick);
    }

    /// Evaluates `canon_heuristic` on the current buffered view without hashing
    /// or serialising view bytes (used in perf mode when `!record_trace`).
    pub fn pick(&self, opts: &[u64], dec_kind: u8, purpose: u64, seed: u64) -> u16 {
        let mut seat_projs = [SeatProjection {
            life: 0,
            lost: 0,
            poison: 0,
            hand_count: 0,
            library_count: 0,
            commander_tax: 0,
            commander_damage: &[],
        }; MAX_SEATS];
        let n = self.proj.seat_projs(&mut seat_projs);
        let view = BotView {
            projection: self.proj.as_projection(&seat_projs[..n]),
            seat: self.seat,
            mulligans: self.mulligans,
            hand: &self.hand,
            castable: &self.castable,
            perm: &self.perm,
            declared: &self.declared,
        };
        canon_heuristic(&view, opts, dec_kind, purpose, seed)
    }

    /// Evaluates `canon_heuristic` on the current buffered view and returns
    /// `(chosen_index, view_hash)`. When `want_bytes` is true, `self.bytes` is
    /// populated with the exact view bytes.
    pub fn pick_and_hash(
        &mut self,
        opts: &[u64],
        dec_kind: u8,
        purpose: u64,
        seed: u64,
        want_bytes: bool,
    ) -> (u16, u64) {
        let mut seat_projs = [SeatProjection {
            life: 0,
            lost: 0,
            poison: 0,
            hand_count: 0,
            library_count: 0,
            commander_tax: 0,
            commander_damage: &[],
        }; MAX_SEATS];
        let n = self.proj.seat_projs(&mut seat_projs);
        let view = BotView {
            projection: self.proj.as_projection(&seat_projs[..n]),
            seat: self.seat,
            mulligans: self.mulligans,
            hand: &self.hand,
            castable: &self.castable,
            perm: &self.perm,
            declared: &self.declared,
        };
        let hash = if want_bytes {
            self.bytes.resize(view.byte_len(), 0);
            let written = view.bytes(&mut self.bytes);
            self.bytes.truncate(written);
            fnv1a64(&self.bytes)
        } else {
            view.hash()
        };
        let chosen = canon_heuristic(&view, opts, dec_kind, purpose, seed);
        (chosen, hash)
    }
}

/// Inputs to [`view_at`] that describe the posed canonical decision.
pub struct ViewAtArgs<'a> {
    pub start: &'a StartGame,
    pub facts: &'a FactsTable,
    pub n_seats: usize,
    pub seat: u8,
    pub mulligans: u8,
    pub opts: &'a [u64],
}

/// Also fills `proj.bf_chars`, each permanent's layer results for the `C`
/// record, but a phased-out one's: it is treated as though it does not exist
/// (CR 702.26b), and partner B keeps it out of its battlefield. Overwrites every battlefield entry's `controller` in `proj` with the
/// layer-2 `chars` controller (CR 613.1b, D12): a slot's own controller is the
/// last folded control change, and a continuous effect that has not been folded
/// in yet is only in the layer walk. Both the bot view and the `S` records read
/// it, so the two never disagree.
pub fn overlay_controllers<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    proj: &mut ProjBuffers,
) -> Result<(), ViewError> {
    chars::pull(&*g, &mut *d, book, &mut *x).map_err(|_| ViewError::Derive)?;
    let ch_view = d.view();
    proj.bf_chars.clear();
    for idx in 0..proj.bf_slots.len() {
        let si = usize::from(proj.bf_slots[idx]);
        let Some(bf) = proj.battlefield.get_mut(idx) else {
            continue;
        };
        let e = chars::get(&ch_view, si);
        if let Some(e) = &e {
            bf.controller = e.controller();
        }
        let phased = EmitStore::regions(&mut *g)
            .slots
            .get(si)
            .is_some_and(|s| s.status & status::PHASED_OUT != 0);
        if phased {
            continue;
        }
        proj.bf_chars.push(PermChars {
            obj_ref: bf.obj_ref,
            power: chars::power(&ch_view, si).unwrap_or(0),
            toughness: chars::toughness(&ch_view, si).unwrap_or(0),
            types: e.map_or(0, |e| map_types(chars::types(&e))),
            colours: e.map_or(0, |e| chars::colours(&e) & 0x1F),
        });
    }
    Ok(())
}

/// The cast options whose card is not in hand, with their facts, sorted by ref.
fn collect_castable(buf: &mut ViewBuffers, args: &ViewAtArgs<'_>) -> Result<(), ViewError> {
    buf.castable.clear();
    for &code in args.opts {
        let u = unpack(code);
        if u.act != act::CAST {
            continue;
        }
        if buf.hand.binary_search_by_key(&u.a, |c| c.card).is_ok() {
            continue;
        }
        if buf.castable.iter().any(|c| c.card == u.a) {
            continue;
        }
        let (mana_value, types) = args
            .facts
            .lookup_ref(args.start, u.a)
            .map_err(|_| ViewError::Unencodable("facts"))?;
        buf.castable.push(CardFacts {
            card: u.a,
            mana_value,
            types,
        });
    }
    buf.castable.sort_unstable_by_key(|c| c.card);
    Ok(())
}

/// Captures the store's current state into `buf` as an XB-1 [`BotView`].
pub fn view_at<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    refs: &mut RefTable,
    args: &ViewAtArgs<'_>,
    buf: &mut ViewBuffers,
) -> Result<(), ViewError> {
    buf.proj.capture(g, refs, args.n_seats, Some(args.seat));
    buf.seat = args.seat;
    buf.mulligans = args.mulligans;
    overlay_controllers(g, d, x, book, &mut buf.proj)?;

    buf.hand_slots.clear();
    buf.bf_status.clear();
    buf.atk_raw.clear();
    {
        let r = EmitStore::regions(g);
        buf.hand_slots.extend_from_slice(zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::hand(usize::from(args.seat)),
        ));
        for &sl in &buf.proj.bf_slots {
            let st = r.slots.get(usize::from(sl)).map_or(0, |s| s.status);
            buf.bf_status.push(st);
        }
        let rows = combat::rows(&*r.combat);
        for c in r.combatants.get(..rows).unwrap_or(&[]) {
            if c.flags & combat_role::MASK != combat_role::ATTACKER {
                continue;
            }
            let Some(atk_slot) = resolve(r.slots, ObjRef::from_u32(c.obj)) else {
                continue;
            };
            if (c.target as usize) < args.n_seats {
                buf.atk_raw.push((atk_slot, Some(c.target as u8), None));
            } else {
                let tgt_slot = resolve(r.slots, ObjRef::from_u32(c.target));
                buf.atk_raw.push((atk_slot, None, tgt_slot));
            }
        }
    }

    buf.atk_targets.clear();
    for i in 0..buf.atk_raw.len() {
        let (atk_slot, seat_opt, tgt_opt) = buf.atk_raw[i];
        let def_ref = match (seat_opt, tgt_opt) {
            (Some(s), _) => seat_ref(s),
            (None, Some(ts)) => refs.ref_of(g, ts).unwrap_or(REF_NONE),
            (None, None) => REF_NONE,
        };
        buf.atk_targets.push((atk_slot, def_ref));
    }

    buf.hand.clear();
    for i in 0..buf.hand_slots.len() {
        let slot = buf.hand_slots[i];
        let Some(card_ref) = refs.ref_of(g, slot) else {
            return Err(ViewError::Unencodable("hand card has no ref"));
        };
        let (mana_value, types) = args
            .facts
            .lookup_ref(args.start, card_ref)
            .map_err(|_| ViewError::Unencodable("facts"))?;
        buf.hand.push(CardFacts {
            card: card_ref,
            mana_value,
            types,
        });
    }
    buf.hand.sort_unstable_by_key(|c| c.card);

    collect_castable(buf, args)?;

    buf.perm.clear();
    let ch_view = d.view();
    for (&slot, &slot_status) in buf.proj.bf_slots.iter().zip(buf.bf_status.iter()) {
        let si = usize::from(slot);
        let ch = chars::get(&ch_view, si);
        let types = ch.map_or(0, |e| map_types(chars::types(&e)));
        let keywords = ch.map_or(0, |e| map_keywords(chars::keywords(&e)));
        let power = chars::power(&ch_view, si).unwrap_or(0);
        let toughness = chars::toughness(&ch_view, si).unwrap_or(0);
        let st = map_status(slot_status);
        let combat_ref = if (slot_status & status::ATTACKING) != 0 {
            buf.atk_targets
                .iter()
                .find_map(|&(aslot, dref)| (aslot == slot).then_some(dref))
                .unwrap_or(REF_NONE)
        } else {
            REF_NONE
        };
        buf.perm.push(PermFacts {
            power,
            toughness,
            types,
            keywords,
            status: st,
            combat: combat_ref,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "canon_view_tests.rs"]
mod tests;
