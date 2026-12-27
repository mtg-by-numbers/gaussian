//! `gx-scenario::run::engine::program::names`: the in-game shortlist
//! (`Program::choosable_names`) and format universe (`Program::name_count`) of
//! card names a player may choose (CR 201.4, 709.4a).
//!
//! The shortlist is built once at scenario setup from the `def` blocks and the
//! cards `[setup]` places into the game (all zones of all seats, plus
//! commanders in the command zone; sideboard entries and setup tokens are
//! excluded). The universe (`name_count`) covers every legal card name defined
//! by the scenario's `def` blocks, excluding synthetic non-card-name rows
//! (combined split/Room parent rows, Prototype inset defs, and the defs that
//! only serve as a token's or emblem's face: a token is not a card, CR 111.3,
//! and neither is an emblem, CR 114.1). Each face or split half contributes its
//! own [`Face::name`](gx_view::ce::part::Face::name) id — never a split or Room
//! card's combined row id, and never a Prototype card's synthetic inset def.
//! The universe ids are dense (`1..=name_count`, one per nameable row in row
//! order), so core's `CHOOSE | S + id - 1` picks and the delivered `S + id`
//! range agree with no gap; a synthetic row keeps an id above the universe, so
//! it is never listed yet still names itself for name-equality rules when the
//! game does hold a card of that def. The shortlist is sorted ascending with
//! each distinct non-zero id appearing once.

use super::ScenarioProgram;
use crate::dsl::{Flag, Lined, Setup};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr_2_3::M as Cr23;
use crate::run::engine::mutant::cr2_layouts::M;
use gx_view::ce::part::layout;

/// Base for synthetic non-nameable rows (Prototype inset defs, token and emblem faces, and dropped back faces under
/// `NameDropsBackFace`): distinct non-zero `Face::name` ids above the legal
/// universe `1..=name_count`, in the 16 bits one name has.
const SYNTHETIC_NAME_BASE: u32 = 0x8000;

impl ScenarioProgram {
    /// Marks non-nameable synthetic rows above [`SYNTHETIC_NAME_BASE`], then
    /// numbers the nameable rows densely and sets `name_universe`
    /// (`Program::name_count`) to the last of them.
    pub(super) fn init_name_universe(&mut self) {
        // One name has 16 bits: the rows' names below the base, the synthetic ones from it.
        assert!(
            self.rows.len() < SYNTHETIC_NAME_BASE as usize,
            "names: {} defs reach the ids of synthetic rows",
            self.rows.len()
        );
        let drop_back = self.mutation == Mutation::Cr2Layouts(M::NameDropsBackFace)
            // `BackFacesUnnamed`: only a card's front face is a nameable name
            // (CR 201.4c, 201.4d, 201.4f).
            || self.mutation == Mutation::Cr23(Cr23::BackFacesUnnamed);
        // `AnyNameAccepted`: every def row is a card name, so a row that is
        // only a token's face or a split card's combined parent is nameable
        // (CR 201.4, 201.4b).
        let every_row = self.mutation == Mutation::Cr23(Cr23::AnyNameAccepted);
        let mut excluded = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if every_row {
                break;
            }
            match row.layout {
                layout::SPLIT | layout::ROOM => {
                    excluded.push(i);
                    if drop_back {
                        excluded.extend(row.faces.iter().skip(1).copied());
                    }
                }
                layout::PROTOTYPE => {
                    excluded.extend(row.faces.iter().copied());
                }
                lay => {
                    if crate::run::engine::mutant::cr_2xx_3xx_a::drops_back_name(
                        lay,
                        drop_back,
                        self.mutation,
                    ) {
                        excluded.extend(row.faces.iter().copied());
                    }
                }
            }
        }
        // A def a `token`, `amass`, `incubate` or `emblem` word names is that
        // object's face and no card of its own (CR 111.3, 114.1): its name is
        // not a card name the universe offers (CR 201.4).
        if self.mutation != Mutation::Cr2Layouts(M::NameListsTokenFaces) && !every_row {
            excluded.extend(self.bound.values().copied());
        }
        for idx in excluded {
            if let Some(row) = self.rows.get_mut(idx) {
                row.face.name = SYNTHETIC_NAME_BASE + idx as u32;
            }
        }
        if self.mutation == Mutation::Cr2Layouts(M::NameUniverseCapped) {
            self.name_universe = 0;
            return;
        }
        let mut next = 0;
        for row in &mut self.rows {
            if row.face.name == 0 || row.face.name >= SYNTHETIC_NAME_BASE {
                continue;
            }
            next += 1;
            // `SelfNameMeansAll`: every face reads one name, so text that
            // names itself matches every object (CR 201.5).
            row.face.name = if self.mutation == Mutation::Cr23(Cr23::SelfNameMeansAll) {
                1
            } else {
                next
            };
        }
        self.name_universe = next;
        self.name_split_rows();
    }

    /// Gives each split card and Room the names of both its halves (CR 709.4a, 709.5).
    fn name_split_rows(&mut self) {
        for i in 0..self.rows.len() {
            let row = &self.rows[i];
            if !matches!(row.layout, layout::SPLIT | layout::ROOM) {
                continue;
            }
            let half = |k: usize| {
                let r = row.faces.get(k).and_then(|&f| self.rows.get(f));
                r.map_or(0, |r| r.face.name as u16)
            };
            let names = gx_prog::table::name::both(half(0), half(1));
            self.rows[i].face.name = names;
        }
    }

    /// The `Face::name` id of a `def` by its scenario name, if defined.
    pub fn name_id(&self, name: &str) -> Option<u32> {
        self.def_of(name)
            .and_then(|r| self.rows.get(r))
            .map(|r| r.face.name)
    }

    /// The scenario name of `Face::name` id `id`, if any `def` holds it.
    pub fn name_of(&self, id: u32) -> Option<&str> {
        if id == 0 {
            return None;
        }
        self.names
            .iter()
            .find(|&(_, &r)| self.rows.get(r).is_some_and(|row| row.face.name == id))
            .map(|(n, _)| n.as_str())
    }

    /// Populates `choosable_names` from the cards `[setup]` places in the game.
    pub(in crate::run::engine) fn collect_choosable_names(&mut self, setup: &[Lined<Setup>]) {
        let mut out = Vec::new();
        for st in setup {
            let name = match &st.item {
                Setup::Card { name, flags, .. }
                    if !flags.iter().any(|f| matches!(f, Flag::Token)) =>
                {
                    name.as_str()
                }
                Setup::Commander { name, .. } => name.as_str(),
                _ => continue,
            };
            self.push_card_face_names(name, &mut out);
        }
        out.sort_unstable();
        out.dedup();
        self.choosable = out;
    }

    /// Appends the choosable face name ids for the card named `name`.
    fn push_card_face_names(&self, name: &str, out: &mut Vec<u32>) {
        let Some(row) = self.def_of(name).and_then(|i| self.rows.get(i)) else {
            return;
        };
        let combined = self.mutation == Mutation::Cr2Layouts(M::NameListsCombinedFaces);
        let drop_back = self.mutation == Mutation::Cr2Layouts(M::NameDropsBackFace);
        match row.layout {
            layout::SPLIT | layout::ROOM => {
                if combined && row.face.name != 0 {
                    out.push(row.face.name);
                }
                let faces = if drop_back {
                    row.faces.get(..1).unwrap_or(&[])
                } else {
                    row.faces.as_slice()
                };
                for &f in faces {
                    if let Some(id) = self.rows.get(f).map(|r| r.face.name).filter(|&id| id != 0) {
                        out.push(id);
                    }
                }
            }
            layout::PROTOTYPE => {
                if row.face.name != 0 {
                    out.push(row.face.name);
                }
            }
            _ => {
                if row.face.name != 0 {
                    out.push(row.face.name);
                }
                if !drop_back {
                    for &f in &row.faces {
                        if let Some(id) =
                            self.rows.get(f).map(|r| r.face.name).filter(|&id| id != 0)
                        {
                            out.push(id);
                            if combined && row.face.name != 0 {
                                // Synthetic combined two-face entry distinct from any real def id.
                                out.push((row.face.name << 16) | (id & 0xffff));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Lookups by name, for the scenario's `[expect]` and `[setup]` words.
impl super::ScenarioProgram {
    /// The id of a subtype the scenario names, if any `def` names it.
    pub fn subtype_id(&self, name: &str) -> Option<u16> {
        self.ids.get(name)
    }

    /// The name of subtype `id`, if the scenario numbered one (`[expect]
    /// subtype`, `[expect] chosen-type`).
    pub fn subtype_name(&self, id: u16) -> Option<&str> {
        self.ids.name_of(id)
    }

    /// The row a card name names, if the table defines it.
    pub fn def_of(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }
}
