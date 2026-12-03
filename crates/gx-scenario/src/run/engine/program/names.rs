//! `gx-scenario::run::engine::program::names`: the in-game shortlist
//! (`Program::choosable_names`) and format universe (`Program::name_count`) of
//! card names a player may choose (CR 201.4, 709.4a).
//!
//! The shortlist is built once at scenario setup from the `def` blocks and the
//! cards `[setup]` places into the game (all zones of all seats, plus
//! commanders in the command zone; sideboard entries and setup tokens are
//! excluded). The universe (`name_count`) covers every legal card name defined
//! by the scenario's `def` blocks, excluding synthetic non-card-name rows
//! (combined split/Room parent rows and Prototype inset defs). Each face or
//! split half contributes its own [`Face::name`](gx_view::ce::part::Face::name)
//! id — never a split or Room card's combined row id, and never a Prototype
//! card's synthetic inset def. The shortlist is sorted ascending with each
//! distinct non-zero id appearing once.

use super::ScenarioProgram;
use crate::dsl::{Flag, Lined, Setup};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_layouts::M;
use gx_view::ce::part::layout;

/// Base for synthetic non-nameable rows (combined split/Room parent rows,
/// Prototype inset defs, and dropped back faces under `NameDropsBackFace`):
/// distinct non-zero `Face::name` ids above the legal universe `0..name_count`.
const SYNTHETIC_NAME_BASE: u32 = 0x0001_0000;

impl ScenarioProgram {
    /// Marks non-nameable synthetic rows above [`SYNTHETIC_NAME_BASE`] and sets
    /// `name_universe` (`Program::name_count`) to cover all legal def name ids.
    pub(super) fn init_name_universe(&mut self) {
        let drop_back = self.mutation == Mutation::Cr2Layouts(M::NameDropsBackFace);
        let mut excluded = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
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
                _ => {
                    if drop_back {
                        excluded.extend(row.faces.iter().copied());
                    }
                }
            }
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
        self.name_universe = self
            .rows
            .iter()
            .filter(|r| r.face.name > 0 && r.face.name < SYNTHETIC_NAME_BASE)
            .map(|r| r.face.name + 1)
            .max()
            .unwrap_or(0);
    }

    /// The `Face::name` id of a `def` by its scenario name, if defined.
    pub fn name_id(&self, name: &str) -> Option<u32> {
        self.def_of(name)
            .and_then(|r| self.rows.get(r))
            .map(|r| r.face.name)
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
