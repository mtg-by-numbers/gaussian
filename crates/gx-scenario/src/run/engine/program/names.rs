//! `gx-scenario::run::engine::program::names`: the bounded set of card names
//! a player may choose (`Program::choosable_names`, CR 201.4, 709.4a).
//!
//! Built once at scenario setup from the `def` blocks and the cards `[setup]`
//! places into the game (all zones of all seats, plus commanders in the
//! command zone; sideboard entries and setup tokens are excluded). Each face
//! or split half contributes its own [`Face::name`](gx_view::ce::part::Face::name)
//! id — never a split or Room card's combined row id, and never a Prototype
//! card's synthetic inset def. The resulting slice is sorted ascending with
//! each distinct non-zero id appearing once.

use super::ScenarioProgram;
use crate::dsl::{Flag, Lined, Setup};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_layouts::M;
use gx_view::ce::part::layout;

impl ScenarioProgram {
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
