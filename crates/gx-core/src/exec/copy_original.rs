//! The original of `COPY_STACK_OBJECT` (CR 707.10, 608.2h): a stack object,
//! or a spell that left the stack, as an ability's event group last held it.

use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone;

use super::{Exec, live};
use crate::control::resolve::splice;

/// What a copy is made from.
pub(super) struct CopyOriginal {
    /// The original (a departed spell: the object it was).
    pub(super) obj: ObjRef,
    /// Whether it had targets, so its copy's controller may choose new ones.
    pub(super) targets: bool,
    /// The LKI row that holds the image of a spell that left the stack.
    row: Option<u32>,
}

impl CopyOriginal {
    /// `ev`, a `CopyStack`, naming the row when the original left the stack.
    pub(super) fn held(&self, ev: Event) -> Event {
        match self.row {
            Some(row) => ev
                .with_c(row)
                .with_cause(gx_state::event::emit::copies::copy_cause::HELD),
            None => ev,
        }
    }

    /// Whether it may have cards spliced onto it (CR 702.47a). A spell that
    /// left the stack has no facts word any more: its marks alone say it.
    pub(super) fn spliced<G: EmitStore + ?Sized>(&self, g: &mut G) -> bool {
        self.row.is_some() || splice::count(g, self.obj) != 0
    }
}

impl Exec<'_> {
    /// The original named by `raw`: a spell or ability on the stack, else a
    /// departed spell whose image the resolving ability's event group holds
    /// (CR 608.2h). None: nothing to copy.
    pub(super) fn copy_original<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        raw: Option<u32>,
    ) -> Option<CopyOriginal> {
        let raw = raw?;
        if let Some(i) = live(g, raw) {
            let r = g.regions();
            if let Some(s) = r.slots.get(i).filter(|s| s.zone == zone::stack(r.n)) {
                let obj = ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                };
                return Some(CopyOriginal {
                    obj,
                    targets: s.targets_at != 0,
                    row: None,
                });
            }
        }
        if gx_state::mutant::on("departed-spell-copies-nothing") {
            return None;
        }
        let (row, targets) = crate::act::held_spell_row(g, self.group?, raw)?;
        Some(CopyOriginal {
            obj: ObjRef::from_u32(raw),
            targets,
            row: Some(row as u32),
        })
    }
}
