//! `gx-bench::real::mech`: the keyword-mechanic face bytes and program
//! facts the real-card program serves (02 "Keyword mechanics from card
//! text"): each face's attachment kind, enchant restriction, protection
//! colours and landwalk types from its compiled row (`Row::mech`), and the
//! two facts the block check reads, whether any face has landwalk and the
//! subtype ids of the five basic land types (CR 301.5, 303.4, 702.5a,
//! 702.14c, 702.16a); each face's printed ward cost and the program's ward
//! table, the costs the compact ward code cannot hold, and each face's printed
//! "ward - pay N life" (CR 702.21a, 119.4).
//!
//! Cost: built once with the program; `Program::face` stays one copy of a
//! prebuilt face, and the facts are field reads (a ward cost is one row
//! read, asked only for a face with the ward bit). Nothing per event, per
//! decision or per slot.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_prog::spell::{GENERIC, Leg, Pips};
use gx_view::ce::part::Face;
use gx_view::ce::part::face_down;

/// The basic land types in [`Facts::basics`] order (CR 305.6).
const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// The program facts of the keyword mechanics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Some row has landwalk (`Program::has_landwalk`).
    landwalk: bool,
    /// The basic land types' subtype ids, Plains to Forest
    /// (`Program::basic_land_subtypes`).
    basics: [u16; 5],
    /// The subtype id of a "Cyberman artifact creature" put face down (`Program::face_down_subtype`, CR 708.2).
    cyberman: u16,
    /// The card types of each subtype id (`Program::subtype_types`, CR
    /// 205.3g to 205.3q), by id.
    kinds: Vec<u16>,
    /// The printed name of each subtype id (`Program::subtype_name`), by id;
    /// empty for id 0.
    names: Vec<String>,
    /// One past the highest subtype id a card or filter names; the creature types after it
    /// are numbered for a choice only ([`Self::named_end`]).
    named: u16,
    /// The ward table (`Program::ward_costs`, [`ward_table`]).
    ward: Vec<Pips>,
    /// The rows with a ward of more parts, in row order (`Program::ward_parts`).
    ward_rows: Vec<u16>,
    /// The protection qualities layer-6 grants name (`Program::granted_protection_filter`).
    granted_protection: Vec<gx_prog::filter::Filter>,
    /// What each of them keeps (`Program::granted_protection_keeps`).
    granted_keeps: Vec<u8>,
    /// Some row has rebound or gives it (`Program::has_rebound`, CR 702.88a).
    rebound: bool,
    /// Some row has an enchant filter (`Program::has_enchant_filters`, CR 702.5a).
    enchant_filters: bool,
}

/// The most entries a ward code can index (CR 702.21a; the ward code's
/// table index is 7 bits).
const WARD_MAX: usize = 128;

/// Whether the compact ward code holds `p` exactly: generic at most 15 and
/// at most one other lane, with count 1 (the rule `encode_ward` packs by).
fn compact(p: &Pips) -> bool {
    let generic = p.get(GENERIC).copied().unwrap_or(0);
    let mut lanes = p.iter().take(GENERIC).filter(|&&n| n > 0);
    generic <= 15 && lanes.next().is_none_or(|&n| n == 1) && lanes.next().is_none()
}

/// Every distinct printed ward cost of `rows` the compact ward code cannot
/// hold, in row order; an error past [`WARD_MAX`] entries.
pub(super) fn ward_table(rows: &[Row]) -> Result<Vec<Pips>, String> {
    let mut table: Vec<Pips> = Vec::new();
    for w in rows
        .iter()
        .filter(|r| r.ward_legs.is_empty())
        .filter_map(|r| r.mech.ward)
    {
        if !compact(&w) && !table.contains(&w) {
            table.push(w);
        }
    }
    if table.len() > WARD_MAX {
        return Err("ward table full".into());
    }
    Ok(table)
}

/// The printed ward cost of card id `card` (row `card - 1`), all zero when
/// it has none (`Program::ward_cost`, CR 702.21a).
pub(super) fn ward_cost(rows: &[Row], card: u16) -> Pips {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .and_then(|r| r.mech.ward)
        .unwrap_or([0; 8])
}

/// The rows of `rows` with a ward of more than mana or life alone, in order; an
/// error past [`WARD_MAX`] of them (CR 702.21a).
fn ward_rows(rows: &[Row]) -> Result<Vec<u16>, String> {
    let at = |(i, r): (u16, &Row)| (!r.ward_legs.is_empty()).then_some(i);
    let list: Vec<u16> = (0u16..).zip(rows).filter_map(at).collect();
    if list.len() > WARD_MAX {
        return Err("ward table full".into());
    }
    Ok(list)
}

/// The printed "hexproof from" `(colours, card types)` of card id `card`
/// (row `card - 1`), `(0, 0)` when it has none (`Program::hexproof_from`,
/// CR 702.11d).
pub(super) fn hexproof_from(rows: &[Row], card: u16) -> (u8, u16) {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .map_or((0, 0), |r| (r.mech.hexproof_colours, r.mech.hexproof_types))
}

/// Who must control what the Aura card id `card` (row `card - 1`) enchants
/// (`Program::enchant_controller`, CR 702.5a, 303.4a).
pub(super) fn enchant_controller(rows: &[Row], card: u16) -> u8 {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .map_or(0, |r| r.mech.enchant_controller)
}

/// The compiled enchant filter of the Aura card id `card` (row `card - 1`),
/// `Program::enchant_filter` (D-FILT-1, CR 702.5a, 303.4a).
pub(super) fn enchant_filter(rows: &[Row], card: u16) -> Option<&gx_prog::filter::Filter> {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .and_then(|r| r.enchant_filter.as_ref())
}

/// Whether card id `card` (row `card - 1`) has rebound (`Program::rebound`,
/// CR 702.88a).
pub(super) fn rebound(rows: &[Row], card: u16) -> bool {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .is_some_and(|r| r.mech.rebound)
}

/// Whether card id `card` (row `card - 1`) reads the zone it was cast from
/// (`Program::reads_cast_from`, CR 601.2a).
pub(super) fn reads_cast_from(rows: &[Row], card: u16) -> bool {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .is_some_and(|r| r.mech.cast_from)
}

impl Facts {
    /// The facts of `rows`, compiled with the subtype table `st` (the one
    /// table the program's faces and filters share). A basic land type no
    /// card names has id 0, which no land has.
    pub fn of(rows: &[Row], st: &Subtypes) -> Result<Self, String> {
        let mut basics = [0u16; 5];
        for (b, name) in basics.iter_mut().zip(BASICS) {
            *b = st.lookup(name);
        }
        // CR 205.3m, 614.1c: a creature type is chosen from every creature type,
        // not only the ones a card of the program names. The rest are numbered
        // after every id a card or filter took, so no other id moves.
        let named = u16::try_from(st.names().len() + 1).unwrap_or(u16::MAX);
        for name in gx_prog::subtype_kinds::names("creature") {
            st.id(name)?;
        }
        let (mut kinds, mut names) = (Vec::new(), Vec::new());
        for (name, id) in st.names() {
            kinds.resize(kinds.len().max(usize::from(id) + 1), 0);
            names.resize(kinds.len(), String::new());
            kinds[usize::from(id)] = gx_prog::subtype_kinds::kind_of(&name);
            names[usize::from(id)] = name;
        }
        let (granted_protection, granted_keeps) = st.protections_with(rows);
        Ok(Self {
            landwalk: rows.iter().any(|r| r.mech.landwalk != 0),
            basics,
            cyberman: st.lookup("Cyberman"),
            kinds,
            names,
            named,
            ward: ward_table(rows)?,
            ward_rows: ward_rows(rows)?,
            granted_protection,
            granted_keeps,
            rebound: rows.iter().any(Row::has_rebound),
            enchant_filters: rows.iter().any(|r| r.enchant_filter.is_some()),
        })
    }

    /// The printed "ward - pay N life" of card id `card` (row `card - 1`), or bit 7
    /// and the index of its ward of more parts, 0 when it has neither
    /// (`Program::ward_life`, CR 702.21a, 119.4).
    pub(super) fn ward_life(&self, rows: &[Row], card: u16) -> u8 {
        let Some((i, r)) = card
            .checked_sub(1)
            .and_then(|i| Some((i, rows.get(usize::from(i))?)))
        else {
            return 0;
        };
        if r.ward_legs.is_empty() {
            return r.mech.ward_life;
        }
        let at = self.ward_rows.binary_search(&i).ok();
        at.and_then(|k| u8::try_from(k).ok())
            .map_or(0, |k| 0x80 | k)
    }

    /// Entry `i` of the wards of more parts (`Program::ward_parts`, CR 702.21a).
    pub(super) fn ward_parts<'a>(&self, rows: &'a [Row], i: u8) -> Option<(Pips, &'a [Leg])> {
        let r = rows.get(usize::from(*self.ward_rows.get(usize::from(i))?))?;
        Some((r.mech.ward.unwrap_or([0; 8]), &r.ward_legs))
    }

    /// The card types subtype id `id` belongs to (CR 205.3g to 205.3q).
    pub fn subtype_types(&self, id: u16) -> u16 {
        self.kinds.get(usize::from(id)).copied().unwrap_or(0)
    }

    /// The printed name of subtype id `id`.
    pub fn subtype_name(&self, id: u16) -> Option<&str> {
        self.names
            .get(usize::from(id))
            .map(String::as_str)
            .filter(|n| !n.is_empty())
    }

    /// One past the highest subtype id the program numbers, ids from 1
    /// (a choice over creature types walks `1..end`, CR 205.3m).
    pub fn subtype_id_end(&self) -> u16 {
        u16::try_from(self.kinds.len()).unwrap_or(u16::MAX)
    }

    /// Whether some face has landwalk.
    pub fn landwalk(&self) -> bool {
        self.landwalk
    }

    /// The basic land types' subtype ids, Plains, Island, Swamp, Mountain,
    /// Forest.
    pub fn basics(&self) -> [u16; 5] {
        self.basics
    }

    /// The subtype that a face-down profile lists, 0 for none (CR 708.2).
    pub fn face_down_subtype(&self, profile: u8) -> u16 {
        match profile {
            face_down::CYBERMAN => self.cyberman,
            face_down::FOREST => self.basics[4],
            _ => 0,
        }
    }

    /// One past the highest subtype id a card or filter of the program names: the ids from here
    /// are creature types a player may choose that no object of the program has or is given.
    pub fn named_end(&self) -> u16 {
        self.named
    }

    /// The ward table, built once ([`ward_table`]).
    pub fn ward_costs(&self) -> &[Pips] {
        &self.ward
    }

    /// The quality of layer-6 protection grant `id` (1 to 255; CR 702.16a, 613.1f).
    pub fn granted_protection_filter(&self, id: u8) -> Option<&gx_prog::filter::Filter> {
        usize::from(id)
            .checked_sub(1)
            .and_then(|i| self.granted_protection.get(i))
    }

    /// The Auras that protection grant `id` does not remove (CR 702.16n).
    pub fn granted_protection_keeps(&self, id: u8) -> u8 {
        let i = usize::from(id).checked_sub(1);
        i.and_then(|i| self.granted_keeps.get(i))
            .copied()
            .unwrap_or(0)
    }

    /// Whether some row has an enchant filter (CR 702.5a).
    pub fn enchant_filters(&self) -> bool {
        self.enchant_filters
    }

    /// Whether some row has rebound or gives it (CR 702.88a).
    pub fn rebound(&self) -> bool {
        self.rebound
    }
}

/// Row `r`'s layer-0 face under name id `name`: its characteristics and its keyword mechanics'
/// bytes. Every field is written here, with no `..` and no default behind it: a field added to
/// [`Face`] that a card's row does not fill stops the build (CR 702.19c was lost that way).
fn face(r: &Row, name: u32) -> Face {
    Face {
        types: r.types,
        supertypes: r.supertypes,
        colours: r.colours,
        keywords: r.keywords,
        power: r.power,
        toughness: r.toughness,
        name,
        mana_value: r.mana_value,
        attach: r.mech.attach,
        enchant: r.mech.enchant,
        protection: r.mech.protection,
        landwalk: r.mech.landwalk,
        toxic: r.mech.toxic,
        no_cost: r.no_cost,
        trample_over_planeswalkers: r.mech.trample_over_planeswalkers,
        sorcery_timed: sorcery_timed(r),
    }
}

/// Whether row `r`'s spell (`Program::spell` reads one for a nonland row) is
/// cast with sorcery timing and its face has no printed flash (CR 307.5,
/// 117.1a, 702.8a): the cast listing's timing test, answered once per row.
fn sorcery_timed(r: &Row) -> bool {
    r.types & gx_compile::layout::types::LAND == 0
        && r.timing == gx_prog::spell::Timing::Sorcery
        && r.keywords & gx_view::chars::kw::FLASH == 0
}

/// Each row's layer-0 face, with its keyword mechanics' bytes
/// ([`face`]). `names` holds the names of the rows ([`super::faces::name_ids`]); a row past them, a
/// token's back face, has its own row id.
pub(super) fn faces(rows: &[Row], names: &[u32]) -> Vec<Face> {
    rows.iter()
        .enumerate()
        .map(|(i, r)| face(r, names.get(i).copied().unwrap_or(i as u32 + 1)))
        .collect()
}
